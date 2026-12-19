//! Tag syntax (S3): every tag parses into an AST, shown here in its canonical
//! form (`Display`), or fails with a precise E001 message.

use bloomcast_core::syntax::{Expr, Literal, PathRoot, Segment, Tag, parse_tag};

fn canonical(source: &str) -> String {
    match parse_tag(source) {
        Ok(tag) => tag.to_string(),
        Err(err) => panic!("{source:?} should parse: {err}"),
    }
}

fn error(source: &str) -> String {
    match parse_tag(source) {
        Ok(tag) => panic!("{source:?} should fail, got {tag}"),
        Err(err) => err.to_string(),
    }
}

#[test]
fn valid_tags_and_their_canonical_form() {
    let cases = [
        ("name", "name"),
        ("  name  ", "name"),
        ("customer.address.province", "customer.address.province"),
        ("items[0].name", "items[0].name"),
        ("tên_khách", "tên_khách"),
        (r#"note ?? "None""#, r#"(note ?? "None")"#),
        ("total | money", "total | money"),
        (
            r#"total | money:"VND":"code""#,
            r#"total | money:"VND":"code""#,
        ),
        ("n | number:2", "n | number:2"),
        ("description | truncate:100", "description | truncate:100"),
        ("name | trim | upper", "name | trim | upper"),
        (
            r#"date | date:"[ngày] D [tháng] M [năm] YYYY""#,
            r#"date | date:"[ngày] D [tháng] M [năm] YYYY""#,
        ),
        ("x | default:“—”", r#"x | default:"—""#),
        (r#"x ?? "a" | upper"#, r#"(x ?? "a") | upper"#),
        ("agreed | checkbox", "agreed | checkbox"),
        ("../company", "../company"),
        ("../../a.b", "../../a.b"),
        ("@root.company", "@root.company"),
        ("@index", "@index"),
        ("@number", "@number"),
        ("this", "this"),
        ("#each items", "#each items"),
        ("#each items as |item i|", "#each items as |item i|"),
        ("#each items as |item|", "#each items as |item|"),
        (r#"#each items scope="row""#, r#"#each items scope="row""#),
        (
            r#"#if a > 1 scope="paragraph""#,
            r#"#if (a > 1) scope="paragraph""#,
        ),
        (r#"#unless a scope="row""#, r#"#unless a scope="row""#),
        (
            "#each order.lines scope=“table”",
            r#"#each order.lines scope="table""#,
        ),
        ("/each", "/each"),
        ("/if", "/if"),
        ("/unless", "/unless"),
        ("else", "else"),
        (r#"else if tier == "VIP""#, r#"else if (tier == "VIP")"#),
        ("#if has_discount", "#if has_discount"),
        ("#if a and not b or c", "#if ((a and (not b)) or c)"),
        ("#if (a or b) and c", "#if ((a or b) and c)"),
        ("#if total >= 1000000", "#if (total >= 1000000)"),
        ("#if n > -1.5", "#if (n > -1.5)"),
        ("#if x != null", "#if (x != null)"),
        ("#if ok == true", "#if (ok == true)"),
        (
            r#"#if decision == “approve”"#,
            r#"#if (decision == "approve")"#,
        ),
        ("#if a ?? b", "#if (a ?? b)"),
        ("#unless paid", "#unless paid"),
        ("%logo", "%logo"),
        (
            r#"%signature width="4cm" height="auto""#,
            r#"%signature width="4cm" height="auto""#,
        ),
        ("~content", "~content"),
        ("! note for the template author", "!"),
        (r#"x ?? "say \"hi\"""#, r#"(x ?? "say \"hi\"")"#),
    ];
    for (source, expected) in cases {
        assert_eq!(canonical(source), expected, "{source:?}");
    }
}

#[test]
fn closer_inside_string_is_part_of_the_string() {
    assert_eq!(canonical(r#"x ?? "}}""#), r#"(x ?? "}}")"#);
}

#[test]
fn ast_shape_for_paths_and_literals() {
    let Tag::Output { expr, filters } = parse_tag("../items[2].name ?? 0").unwrap() else {
        panic!()
    };
    assert!(filters.is_empty());
    let Expr::Coalesce(left, right) = expr else {
        panic!("{expr:?}")
    };
    let Expr::Path(path) = *left else { panic!() };
    assert_eq!(path.root, PathRoot::Parent(1));
    assert_eq!(
        path.segments,
        [
            Segment::Field("items".into()),
            Segment::Index(2),
            Segment::Field("name".into())
        ]
    );
    assert_eq!(*right, Expr::Literal(Literal::Number(0.0)));
}

#[test]
fn invalid_tags_give_e001_messages() {
    let cases = [
        ("", "empty tag"),
        ("   ", "empty tag"),
        ("a |", "expected a formatter name"),
        ("a b", "unexpected \"b\""),
        (r#"x ?? "open"#, "unterminated string"),
        ("items[x]", "expected an array index"),
        ("a..b", "expected a field name"),
        ("#each", "expected an expression"),
        ("#each items as |item", "expected \"|\""),
        ("#each items as item", "expected \"|\""),
        ("#foo x", "unknown block \"#foo\""),
        ("/foo", "unknown block \"/foo\""),
        (r#"#each items scope="diagonal""#, "scope must be one of"),
        (r#"#each items color="red""#, "unknown option \"color\""),
        (r#"#if a merge="x""#, "unknown option \"merge\""),
        (r#"#if a scope="diagonal""#, "scope must be one of"),
        ("#if", "expected an expression"),
        ("#if (a", "expected \")\""),
        ("#if a ==", "expected an expression"),
        ("else when x", "unexpected \"when\""),
        ("> ../terms", "a sub-template name has only letters"),
        (">", "expected a sub-template name"),
        ("@foo", "unknown special variable \"@foo\""),
        ("@index.x", "unexpected \".\""),
        ("%", "expected a field name"),
        ("%logo width=4", "expected a string"),
        ("a | money:", "expected an argument"),
        ("a $ b", "unexpected character \"$\""),
    ];
    for (source, expected) in cases {
        let message = error(source);
        assert!(
            message.contains(expected),
            "{source:?}: {message:?} should contain {expected:?}"
        );
        assert!(
            message.contains("column"),
            "{source:?}: {message:?} should give a column"
        );
    }
}

#[test]
fn error_column_points_at_the_problem() {
    assert!(error("a | 5").contains("column 5"), "{}", error("a | 5"));
}

#[test]
fn pagebreak_is_a_tag_of_its_own() {
    assert_eq!(parse_tag(" pagebreak ").unwrap(), Tag::PageBreak);
    assert_eq!(canonical("pagebreak"), "pagebreak");
    // With more after it, it is a field.
    assert!(matches!(
        parse_tag("pagebreak | upper").unwrap(),
        Tag::Output { .. }
    ));
    assert!(matches!(
        parse_tag("pagebreak.x").unwrap(),
        Tag::Output { .. }
    ));
}

#[test]
fn sub_template_names() {
    assert_eq!(
        parse_tag(">  general-terms_v2.1 ").unwrap(),
        Tag::Partial("general-terms_v2.1".into())
    );
    assert_eq!(canonical(">terms"), "> terms");
    assert!(parse_tag(&format!("> {}", "a".repeat(65))).is_err());
}

#[test]
fn qr_and_barcode_tags() {
    assert_eq!(
        canonical(r#"%qr order.id level="H" width="3cm""#),
        r#"%qr order.id level="H" width="3cm""#
    );
    assert_eq!(canonical("%barcode code"), "%barcode code");
    // A picture named `qr` keeps working, with or without sizes.
    assert_eq!(canonical("%qr"), "%qr");
    assert_eq!(canonical(r#"%qr width="2cm""#), r#"%qr width="2cm""#);
    assert!(error(r#"%barcode code level="H""#).contains("unknown option"));
    assert!(error(r#"%qr code level="X""#).contains("invalid level"));
}

#[test]
fn expressions_too_deep_to_walk_safely_are_refused() {
    // Each would recurse once a level when evaluated, printed or dropped.
    let n = 100_000;
    for (source, message) in [
        (
            format!("{}x{}", "(".repeat(n), ")".repeat(n)),
            "parentheses",
        ),
        (format!("#if {}x", "not ".repeat(n)), "operators"),
        (format!("x{}", " or x".repeat(n)), "operators"),
        (format!("x{}", " + x".repeat(n)), "operators"),
        (format!("{}x", "sum ".repeat(n)), "operators"),
    ] {
        let err = error(&source);
        assert!(err.contains(message), "{err}");
    }
    // Long real expressions stay well within the limits.
    canonical(&format!("x{}", " + x".repeat(200)));
    canonical(&format!("{}x{}", "(".repeat(30), ")".repeat(30)));
}
