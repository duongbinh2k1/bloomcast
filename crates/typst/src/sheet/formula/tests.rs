//! Evaluator tests on a small in-memory workbook.
use super::functions::serial;
use super::*;

/// Sheet "S" of numbers and formulas, and sheets "T2" and "T3" with
/// the same values (for 3-D ranges); a table "Sales" on S at E1:G4.
struct Fake {
    cells: HashMap<(u32, u32), Value>,
    formulas: HashMap<(u32, u32), Expr>,
    tables: Vec<Table>,
    /// Cells of array formulas.
    arrays: HashMap<(u32, u32), ArrayCell>,
}

impl Book for Fake {
    fn sheet(&self, name: &str) -> Option<usize> {
        ["S", "T2", "T3"].iter().position(|s| *s == name)
    }
    fn value(&self, _: usize, row: u32, col: u32) -> Value {
        self.cells.get(&(row, col)).cloned().unwrap_or(Value::Empty)
    }
    fn formula(&self, sheet: usize, row: u32, col: u32) -> Option<&Expr> {
        if sheet != 0 {
            return None;
        }
        self.formulas.get(&(row, col))
    }
    fn content(&self, sheet: usize, row: u32, col: u32) -> Content<'_> {
        match self.arrays.get(&(row, col)) {
            Some(array) if sheet == 0 => Content::Array(*array),
            _ => match self.formula(sheet, row, col) {
                Some(formula) => Content::Formula(formula),
                None => Content::Value(self.value(sheet, row, col)),
            },
        }
    }
    fn name(&self, name: &str, sheet: usize) -> Option<&str> {
        match name {
            "Rate" => Some("S!$B$1"),
            // A name of sheet T2 only.
            "Local" if sheet == 1 => Some("S!$B$1*2"),
            "Loop" => Some("Loop+1"),
            "Again" => Some("Again"),
            _ => None,
        }
    }
    fn extent(&self, _: usize) -> (u32, u32) {
        (9, 7)
    }
    fn date1904(&self) -> bool {
        false
    }
    fn table(&self, name: &str) -> Option<&Table> {
        self.tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(name))
    }
    fn table_at(&self, sheet: usize, row: u32, col: u32) -> Option<&Table> {
        self.tables
            .iter()
            .find(|t| t.sheet == sheet && t.contains(row, col))
    }
    fn now(&self) -> f64 {
        // 2026-12-20 18:00.
        46376.75
    }
    fn row_state(&self, _: usize, row: u32) -> RowState {
        // Row 9 is filtered out, row 10 hidden by hand.
        match row {
            8 => RowState::Filtered,
            9 => RowState::Hidden,
            _ => RowState::Shown,
        }
    }
}

fn book(cells: &[(&str, Value)], formulas: &[(&str, &str)]) -> Fake {
    Fake {
        cells: cells
            .iter()
            .map(|(r, v)| (cell_ref(r).unwrap(), v.clone()))
            .collect(),
        formulas: formulas
            .iter()
            .map(|(r, f)| (cell_ref(r).unwrap(), parse(f, (0, 0)).unwrap()))
            .collect(),
        tables: vec![Table {
            name: "Sales".to_string(),
            sheet: 0,
            rows: (0, 3),
            cols: (4, 6),
            header_rows: 1,
            totals_rows: 1,
            columns: vec!["Item".into(), "Qty".into(), "Unit price".into()],
            filtered: true,
        }],
        arrays: HashMap::new(),
    }
}

/// `book` with the array formula `formula` entered on `range`.
fn with_array(mut b: Fake, range: &str, formula: &str) -> Fake {
    let (first, last) = range.split_once(':').unwrap();
    let (first, last) = (cell_ref(first).unwrap(), cell_ref(last).unwrap());
    b.formulas.insert(first, parse(formula, (0, 0)).unwrap());
    let array = ArrayCell { anchor: first };
    for r in first.0..=last.0 {
        for c in first.1..=last.1 {
            b.arrays.insert((r, c), array);
        }
    }
    b
}

fn eval(book: &Fake, at: &str) -> Value {
    try_eval(book, at).unwrap()
}

fn try_eval(book: &Fake, at: &str) -> Res<Value> {
    let (r, c) = cell_ref(at).unwrap();
    Evaluator::new(book).cell(0, r, c)
}

/// The value of each formula, evaluated in H1 of an empty sheet.
fn values(formulas: &[(&str, Value)]) {
    for (formula, expected) in formulas {
        let b = book(&[], &[("H1", formula)]);
        let got = try_eval(&b, "H1");
        let close = match (&got, expected) {
            (Ok(Value::Number(a)), Value::Number(b)) => (a - b).abs() <= 1e-9 * b.abs().max(1.0),
            (Ok(a), b) => a == b,
            _ => false,
        };
        assert!(close, "{formula}: {got:?}, expected {expected:?}");
    }
}

use Value::Number as N;

#[test]
fn arithmetic_references_and_functions() {
    let b = book(
        &[
            ("A1", N(12.0)),
            ("A2", N(4590000.0)),
            ("A3", N(30.0)),
            ("B1", N(0.08)),
            ("C1", Value::Text("Máy".into())),
        ],
        &[
            ("D1", "A1*A2"),
            ("D2", "SUM(A1:A3)"),
            ("D3", "ROUND(D1*Rate,0)"),
            ("D4", "D1+D3"),
            ("D5", "COUNTA(A1:C1)"),
            ("D6", "IF(D4>=50000000,\"big\",\"small\")"),
            ("D7", "C1&\" x\"&A1"),
            ("D8", "0.1+0.2-0.3"),
            ("D9", "SUMIF(A1:A3,\">20\")"),
            ("D10", "-A1^2+10%"),
            ("B2", "S!A1/0"),
            ("B3", "IFERROR(B2,\"-\")"),
            ("B4", "TEXT(46387,\"dd/mm/yyyy\")"),
            ("B5", "VLOOKUP(4590000,A1:B3,1,FALSE)"),
            ("B6", "ROUND(2.5,0)+ROUND(-2.5,0)+ROUND(1.005,2)"),
        ],
    );
    assert_eq!(eval(&b, "D1"), N(55_080_000.0));
    assert_eq!(eval(&b, "D2"), N(4_590_042.0));
    assert_eq!(eval(&b, "D3"), N(4_406_400.0));
    assert_eq!(eval(&b, "D4"), N(59_486_400.0));
    assert_eq!(eval(&b, "D5"), N(3.0));
    assert_eq!(eval(&b, "D6"), Value::Text("big".into()));
    assert_eq!(eval(&b, "D7"), Value::Text("Máy x12".into()));
    assert_eq!(eval(&b, "D8"), N(0.0));
    assert_eq!(eval(&b, "D9"), N(4_590_030.0));
    // Excel negates before raising to a power: (-12)^2 + 10%.
    assert_eq!(eval(&b, "D10"), N(144.1));
    assert_eq!(eval(&b, "B2"), Value::Error("#DIV/0!"));
    assert_eq!(eval(&b, "B3"), Value::Text("-".into()));
    assert_eq!(eval(&b, "B4"), Value::Text("31/12/2026".into()));
    assert_eq!(eval(&b, "B5"), N(4_590_000.0));
    assert_eq!(eval(&b, "B6"), N(1.01));
}

#[test]
fn shared_formulas_move_relative_references() {
    let e = parse("C5*$D$5+SUM(E$1:E4)", (2, 1)).unwrap();
    let printed = format!("{e:?}");
    // C5 → D7, $D$5 stays, E$1 → F$1, E4 → F6.
    assert!(printed.contains("row: 6, col: 3"), "{printed}");
    assert!(printed.contains("row: 4, col: 3"), "{printed}");
    assert!(printed.contains("row: 0, col: 5"), "{printed}");
    assert!(printed.contains("row: 5, col: 5"), "{printed}");
}

#[test]
fn unknown_functions_and_cycles_are_unsupported() {
    let b = book(
        &[],
        &[
            ("A1", "RAND()"),
            ("B1", "C1+1"),
            ("C1", "B1"),
            ("D1", "Loop"),
            ("D2", "Again"),
            ("D3", "INDIRECT(\"D3\")"),
            ("D4", "A1:A3"),
        ],
    );
    for cell in ["A1", "B1", "D1", "D2", "D3", "D4"] {
        assert!(try_eval(&b, cell).is_err(), "{cell}");
    }
    assert!(parse("[1]Sheet1!A1", (0, 0)).is_err());
    assert!(parse("'[1]Sheet 1'!A1", (0, 0)).is_err());
    assert!(parse("Sales[[#All],[Qty],[Item]]", (0, 0)).is_err());
    assert!(parse("{1,2;3}", (0, 0)).is_err());
    assert_eq!(parse("Old!#REF!+1", (0, 0)), parse("#REF!+1", (0, 0)));
    assert_eq!(
        parse("aaa*2", (0, 0)),
        Ok(Expr::Binary(
            Op::Mul,
            Box::new(Expr::Name {
                name: "aaa".into(),
                sheet: None,
            }),
            Box::new(Expr::Number(2.0))
        ))
    );
}

#[test]
fn table_references_take_rows_and_columns_of_the_table() {
    let cells = [
        ("E1", Value::Text("Item".into())),
        ("F1", Value::Text("Qty".into())),
        ("G1", Value::Text("Unit price".into())),
        ("E2", Value::Text("Pen".into())),
        ("F2", N(3.0)),
        ("G2", N(2.5)),
        ("E3", Value::Text("Ink".into())),
        ("F3", N(4.0)),
        ("G3", N(10.0)),
    ];
    let b = book(
        &cells,
        &[
            ("A1", "SUM(Sales[Qty])"),
            ("A2", "SUMPRODUCT(Sales[Qty],Sales[Unit price])"),
            ("A3", "ROWS(Sales[#All])+COLUMNS(Sales[[Qty]:[Unit price]])"),
            ("A4", "INDEX(Sales[#Headers],1,3)"),
            ("A5", "COUNTA(Sales)"),
            ("H2", "Sales[[#This Row],[Qty]]*Sales[@[Unit price]]"),
            ("H3", "Sales[@Qty]*Sales[Unit price]"),
            ("A6", "SUM(Sales[[#Data],[#Totals],[Qty]])"),
            ("F4", "SUBTOTAL(109,[Qty])"),
            ("A7", "Sales[@Qty]"),
            ("A8", "SUM(Sales[Price])"),
        ],
    );
    assert_eq!(eval(&b, "A1"), N(7.0));
    assert_eq!(eval(&b, "A2"), N(47.5));
    assert_eq!(eval(&b, "A3"), N(6.0));
    assert_eq!(eval(&b, "A4"), Value::Text("Unit price".into()));
    assert_eq!(eval(&b, "A5"), N(6.0));
    assert_eq!(eval(&b, "H2"), N(7.5));
    // A column in the formula's own row (implicit intersection).
    assert_eq!(eval(&b, "H3"), N(40.0));
    assert_eq!(eval(&b, "A6"), N(14.0));
    assert_eq!(eval(&b, "F4"), N(7.0));
    // `@` outside the table's rows.
    assert_eq!(eval(&b, "A7"), Value::Error("#VALUE!"));
    assert_eq!(eval(&b, "A8"), Value::Error("#REF!"));
}

#[test]
fn references_across_sheets_rows_columns_and_unions() {
    let b = book(
        &[
            ("A1", N(1.0)),
            ("A2", N(2.0)),
            ("B2", N(5.0)),
            ("C1", N(7.0)),
        ],
        &[
            ("D5", "SUM(S:T3!A1:A2)"),
            ("D6", "SUM('S:T2'!B2)"),
            ("D7", "SUM(2:2)"),
            ("D8", "SUM($1:$1)+SUM(A:A)"),
            ("D9", "SUM((A1,B2,C1))"),
            ("E5", "LARGE((A1,B2,C1),2)"),
            ("E6", "INDIRECT(\"B\"&A2)+SUM(INDIRECT(\"A1:A2\"))"),
            ("E7", "SUM(OFFSET(A1,1,0,1,2))+ROW(OFFSET(A1,4,0))"),
            ("E8", "Rate+ISREF(A1)+ISREF(1)"),
            ("E9", "ADDRESS(2,28)&ADDRESS(3,1,4,FALSE,\"My sheet\")"),
            ("F5", "INDIRECT(\"Z\")"),
        ],
    );
    assert_eq!(eval(&b, "D5"), N(9.0));
    assert_eq!(eval(&b, "D6"), N(10.0));
    assert_eq!(eval(&b, "D7"), N(7.0));
    assert_eq!(eval(&b, "D8"), N(11.0));
    assert_eq!(eval(&b, "D9"), N(13.0));
    assert_eq!(eval(&b, "E5"), N(5.0));
    assert_eq!(eval(&b, "E6"), N(8.0));
    assert_eq!(eval(&b, "E7"), N(12.0));
    assert_eq!(eval(&b, "E8"), N(1.0));
    assert_eq!(
        eval(&b, "E9"),
        Value::Text("$AB$2'My sheet'!R[3]C[1]".into())
    );
    assert_eq!(eval(&b, "F5"), Value::Error("#REF!"));
}

#[test]
fn subtotals_leave_out_other_subtotals_and_hidden_rows() {
    let b = book(
        &[("A8", N(1.0)), ("A9", N(10.0)), ("A10", N(100.0))],
        &[
            ("A11", "SUBTOTAL(9,A8:A10)"),
            ("A12", "SUBTOTAL(109,A8:A11)"),
            ("A13", "SUM(A8:A11)+SUBTOTAL(9,A11,5)"),
        ],
    );
    assert_eq!(eval(&b, "A11"), N(101.0));
    assert_eq!(eval(&b, "A12"), N(1.0));
    assert_eq!(eval(&b, "A13"), N(212.0 + 5.0));
    // Serial 0 is Excel's 1900-01-00.
    values(&[
        ("YEAR(0)*100+MONTH(0)+DAY(0)", N(190_001.0)),
        ("TEXT(1=1,\"0\")", Value::Text("TRUE".into())),
    ]);
}

#[test]
fn arrays_work_cell_by_cell() {
    let b = book(
        &[
            ("A1", Value::Text("x".into())),
            ("A2", Value::Text("y".into())),
            ("A3", Value::Text("x".into())),
            ("B1", N(2.0)),
            ("B2", N(3.0)),
            ("B3", N(4.0)),
        ],
        &[
            ("C1", "SUMPRODUCT((A1:A3=\"x\")*B1:B3)"),
            ("C2", "SUMPRODUCT(--(B1:B3>2))"),
            ("C3", "SUM({1,2;3,4})+INDEX({10,20;30,40},2,1)"),
            ("C4", "SUM(B1:B3*{1;0;-1})"),
            ("C5", "VLOOKUP(2,{1,\"a\";2,\"b\"},2,FALSE)"),
            ("C6", "MATCH(\"y\",{\"x\",\"y\"},0)+SUM(B1:B3*2)"),
        ],
    );
    assert_eq!(eval(&b, "C1"), N(6.0));
    assert_eq!(eval(&b, "C2"), N(2.0));
    assert_eq!(eval(&b, "C3"), N(40.0));
    assert_eq!(eval(&b, "C4"), N(-2.0));
    assert_eq!(eval(&b, "C5"), Value::Text("b".into()));
    assert_eq!(eval(&b, "C6"), N(20.0));
}

#[test]
fn math_and_statistics() {
    use std::f64::consts::PI;
    values(&[
        ("SIN(PI()/2)+COS(0)+TAN(0)", N(2.0)),
        ("DEGREES(ATAN2(1,1))", N(45.0)),
        ("ASIN(2)", Value::Error("#NUM!")),
        ("DEGREES(ACOS(0))+RADIANS(180)", N(90.0 + PI)),
        ("LN(EXP(2))+LOG10(1000)+LOG(8,2)", N(8.0)),
        ("FACT(5)+COMBIN(5,2)+QUOTIENT(7,2)", N(133.0)),
        (
            "EVEN(1.5)&ODD(2)&EVEN(-1)&ODD(0)",
            Value::Text("23-21".into()),
        ),
        ("ISEVEN(4)+ISODD(4)", N(1.0)),
        ("HEX2DEC(\"FF\")+HEX2DEC(\"FFFFFFFFFF\")", N(254.0)),
        ("ERROR.TYPE(NA())", N(7.0)),
        ("STDEV(2,4,4,4,5,5,7,9)", N(2.138_089_935_299_395)),
        (
            "STDEVP(2,4,4,4,5,5,7,9)+VARP(1,3)+DEVSQ(1,3)+AVEDEV(1,3)",
            N(6.0),
        ),
        ("VAR({1,2,3,4})", N(5.0 / 3.0)),
        ("LARGE({3,9,1},1)+SMALL({3,9,1},2)", N(12.0)),
        ("RANK(9,{3,9,1})+RANK(9,{3,9,1},1)", N(4.0)),
        ("MODE(1,2,2,3,3)", N(2.0)),
        ("MAXA({1,TRUE})+AVERAGEA(1,3)", N(3.0)),
        ("POISSON(2,3,FALSE)", N(0.224_041_807_655_388_5)),
        ("SUBTOTAL(7,{1,3})", N(2f64.sqrt())),
        ("AVERAGEIFS({1,2,3},{\"a\",\"b\",\"a\"},\"a\")", N(2.0)),
        (
            "MAXIFS({1,2,3},{1,1,0},1)+MINIFS({1,2,3},{1,1,0},1)",
            N(3.0),
        ),
    ]);
}

#[test]
fn text_functions() {
    values(&[
        (
            "CHAR(65)&CHAR(128)&CODE(\"€\")&UNICODE(\"ơ\")",
            Value::Text("A€128417".into()),
        ),
        ("FIND(\"b\",\"abcb\",3)+SEARCH(\"B?\",\"abcb\")", N(6.0)),
        ("FIND(\"B\",\"abc\")", Value::Error("#VALUE!")),
        ("REPLACE(\"abcdef\",2,3,\"X\")", Value::Text("aXef".into())),
        (
            "SUBSTITUTE(\"a-b-c\",\"-\",\"+\")&SUBSTITUTE(\"a-b-c\",\"-\",\"+\",2)",
            Value::Text("a+b+ca-b+c".into()),
        ),
        ("EXACT(\"a\",\"A\")", Value::Bool(false)),
        (
            "CLEAN(CHAR(9)&\"x\")&T(1)&HYPERLINK(\"http://a\",\"site\")",
            Value::Text("xsite".into()),
        ),
    ]);
}

#[test]
fn dates_and_money() {
    // 2026-01-31 is 46053; 2026-02-28 is 46081.
    values(&[
        ("TODAY()", N(46376.0)),
        ("HOUR(NOW())", N(18.0)),
        ("EDATE(46053,1)", N(46081.0)),
        ("EOMONTH(46053,1)", N(46081.0)),
        ("EDATE(46053,-13)", N(45657.0)),
        // Friday 2026-12-18 + 1 working day is Monday 2026-12-21.
        ("WORKDAY(46374,1)", N(46377.0)),
        ("WORKDAY(46377,-1)", N(46374.0)),
        ("WORKDAY(46374,1,{46377})", N(46378.0)),
        ("NETWORKDAYS(46374,46381)", N(6.0)),
        ("NETWORKDAYS(46381,46374,46377)", N(-5.0)),
        ("DAYS(46081,46053)", N(28.0)),
        ("DAYS360(DATE(2026,1,31),DATE(2026,3,31))", N(60.0)),
        ("DATEDIF(DATE(1990,5,20),DATE(2026,5,19),\"Y\")", N(35.0)),
        ("DATEDIF(DATE(2026,1,31),DATE(2026,3,1),\"M\")", N(1.0)),
        ("DATEDIF(DATE(2026,1,15),DATE(2026,3,10),\"MD\")", N(23.0)),
        ("DATEDIF(DATE(2025,3,10),DATE(2026,2,1),\"YD\")", N(328.0)),
        ("TIME(25,30,0)", N(1.5 / 24.0)),
        ("MINUTE(TIME(1,2,3))+SECOND(TIME(1,2,3))", N(5.0)),
        ("WEEKNUM(DATE(2026,1,4))+WEEKNUM(DATE(2026,1,4),2)", N(3.0)),
        ("PMT(0.01,12,1000)", N(-88.848_788_609_017_74)),
        ("PV(0.01,12,-88.84878860901774)", N(1000.0)),
        ("FV(0,12,-100)+FV(0.1,2,0,-100)", N(1321.0)),
        ("NPER(0.01,-88.84878860901774,1000)", N(12.0)),
        ("NPV(0.1,110,121)", N(200.0)),
        ("IRR({-100,110})", N(0.1)),
        ("RATE(12,-88.84878860901774,1000)", N(0.01)),
        ("XLOOKUP(2,{1;2;3},{10;20;30})+XMATCH(3,{1,2,3})", N(23.0)),
        (
            "XLOOKUP(2.5,{1;2;3},{10;20;30},0,-1)+XLOOKUP(9,{1},{1},5)",
            N(25.0),
        ),
        (
            "LOOKUP(2.5,{1,2,3},{\"a\",\"b\",\"c\"})",
            Value::Text("b".into()),
        ),
    ]);
}

#[test]
fn dates_round_trip() {
    assert_eq!(serial(2026, 12, 31, false), 46387.0);
    assert_eq!(serial(1900, 1, 1, false), 1.0);
    assert_eq!(serial(1900, 3, 1, false), 61.0);
    assert_eq!(serial(2027, 0, 1, false), serial(2026, 12, 1, false));
}

#[test]
fn hostile_arguments_give_errors_not_panics() {
    let e = |code: &'static str| Value::Error(code);
    values(&[
        ("DATE(10000,1,1)", e("#NUM!")),
        ("DATE(-5,1,1)", e("#NUM!")),
        ("DATE(1E+18,1,1)", e("#NUM!")),
        ("DATE(2026,1E+300,1)", e("#NUM!")),
        ("DATE(2026,1,1)", N(46023.0)),
        ("EDATE(DATE(2026,1,31),1E+300)", e("#NUM!")),
        ("EDATE(DATE(2026,1,31),1)", N(46081.0)),
        ("MID(\"abc\",\"nan\",1)", e("#VALUE!")),
        ("\"inf\"+1", e("#VALUE!")),
        ("INDEX({1,2;3,4},-1,1)", e("#VALUE!")),
        (
            "NETWORKDAYS(DATE(2026,1,1),DATE(2026,1,31),{46023,46024})",
            N(20.0),
        ),
        (
            "COUNTIF(\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\",\"*a*a*a*a*a*a*a*a*a*a*b\")",
            N(0.0),
        ),
        ("COUNTIF(\"a*c\",\"a~*?\")", N(1.0)),
    ]);
    // A whole row or column of a 2-D range is an array: refused.
    let b = book(&[], &[("H1", "INDEX({1,2;3,4},0,2)")]);
    assert!(try_eval(&b, "H1").is_err());
}

#[test]
fn array_formulas_fill_their_cells() {
    let numbers = [("A1", N(1.0)), ("A2", N(2.0)), ("A3", N(3.0))];
    let b = with_array(book(&numbers, &[]), "C1:C3", "A1:A3*10");
    for (at, n) in [("C1", 10.0), ("C2", 20.0), ("C3", 30.0)] {
        assert_eq!(eval(&b, at), N(n), "{at}");
    }
    // A range larger than the result: a single row repeats, more is #N/A.
    let b = with_array(book(&numbers, &[]), "D1:E4", "TRANSPOSE(A1:A3)");
    assert_eq!(eval(&b, "D1"), N(1.0));
    assert_eq!(eval(&b, "E3"), N(2.0));
    let b = with_array(book(&numbers, &[]), "D1:D4", "A1:A3");
    assert_eq!(eval(&b, "D4"), Value::Error("#N/A"));
    // One cell: every reference taken whole, functions lifted over it.
    let b = with_array(book(&numbers, &[]), "C5:C5", "SUM(IF(A1:A3>1,A1:A3))");
    assert_eq!(eval(&b, "C5"), N(5.0));
    let b = with_array(book(&numbers, &[]), "C5:C5", "SUM(ROW(A1:A3))");
    assert_eq!(eval(&b, "C5"), N(6.0));
    // In an ordinary formula, `A1:A3>1` takes the cell in the row.
    let b = book(&numbers, &[("B2", "IF(A1:A3>1,\"big\",\"small\")")]);
    assert_eq!(eval(&b, "B2"), Value::Text("big".into()));
    // A function given a range where it takes a value, in array mode, is
    // lifted rather than given one cell.
    let b = with_array(book(&numbers, &[]), "C1:C1", "LEN(A1:A3)");
    assert_eq!(eval(&b, "C1"), N(1.0));
    let b = with_array(book(&numbers, &[]), "C1:C1", "LEFT(A1:A3,1)&\"\"");
    assert_eq!(eval(&b, "C1"), Value::Text("1".into()));
}

#[test]
fn arrays_lift_functions_taking_values() {
    let words = [
        ("A1", Value::Text("bar".into())),
        ("B1", Value::Text("foo".into())),
        ("C1", Value::Text("baz".into())),
        ("D1", Value::Text("bar".into())),
    ];
    let b = book(
        &words,
        &[
            ("A3", "SUM(COUNTIFS(A1:F1,{\"bar\",\"baz\"}))"),
            ("A4", "SUM(COUNTIF(A1:F1,{\"foo\";\"bar\"}))"),
            ("A5", "SUMPRODUCT(--(LEFT(A1:D1,1)=\"b\"))"),
            ("A6", "SUMPRODUCT(LEN(A1:D1))"),
        ],
    );
    assert_eq!(eval(&b, "A3"), N(3.0));
    assert_eq!(eval(&b, "A4"), N(3.0));
    assert_eq!(eval(&b, "A5"), N(3.0));
    assert_eq!(eval(&b, "A6"), N(12.0));
    // An array where one value is expected is still refused.
    let b = book(&words, &[("A7", "COUNTIF(A1:F1,{\"bar\",\"baz\"})")]);
    assert!(try_eval(&b, "A7").is_err());
}

#[test]
fn matrices() {
    values(&[
        ("MDETERM({1,2;3,4})", N(-2.0)),
        ("INDEX(MINVERSE({4,7;2,6}),1,1)", N(0.6)),
        ("INDEX(MINVERSE({4,7;2,6}),2,1)", N(-0.2)),
        ("MINVERSE({1,2;2,4})", Value::Error("#NUM!")),
        ("SUMPRODUCT(MMULT({1,2;3,4},{1;1}))", N(10.0)),
        ("INDEX(MMULT({1,2;3,4},{5;6}),2,1)", N(39.0)),
        ("MMULT({1,2},{1,2})", Value::Error("#VALUE!")),
        ("SUM(TRANSPOSE({1,2,3}))", N(6.0)),
        ("SUMSQ(3,{4,5})", N(50.0)),
        ("SUMX2MY2({2,3},{1,1})", N(11.0)),
        ("SUMX2PY2({2,3},{1,1})", N(15.0)),
        ("SUMXMY2({2,3},{1,1})", N(5.0)),
        ("DELTA(2,2)", N(1.0)),
        ("DELTA(2)", N(0.0)),
    ]);
}

#[test]
fn xlookup_returns_a_row_of_results() {
    let b = book(
        &[
            ("A1", Value::Text("a".into())),
            ("A2", Value::Text("b".into())),
            ("B1", N(1.0)),
            ("C1", N(2.0)),
            ("B2", N(3.0)),
            ("C2", N(4.0)),
        ],
        &[],
    );
    // Halving keys out of order finds what Excel finds: 9700, text, 160726
    // for the next larger than 46523 gives the text's row.
    values(&[
        (
            "XLOOKUP(46523,{9700;\"84200\";160726},{1;2;3},0,1,2)",
            N(2.0),
        ),
        (
            "XLOOKUP(46523,{9700;\"84200\";160726},{1;2;3},0,1,1)",
            N(3.0),
        ),
        ("XLOOKUP(5,{9;7;5;3},{1;2;3;4},0,0,-2)", N(3.0)),
        ("XLOOKUP(6,{9;7;5;3},{1;2;3;4},0,-1,-2)", N(3.0)),
        ("XMATCH(4,{1,3,5,7},1,2)", N(3.0)),
    ]);
    let b = with_array(b, "E1:F1", "XLOOKUP(\"b\",A1:A2,B1:C2)");
    assert_eq!(eval(&b, "E1"), N(3.0));
    assert_eq!(eval(&b, "F1"), N(4.0));
}

#[test]
fn intersections_and_names() {
    let b = book(
        &[("B1", N(0.5)), ("C2", N(7.0)), ("D3", N(9.0))],
        &[
            ("A1", "SUM(B2:D3 C1:C9)"),
            ("A2", "B2:C2 D1:D3"),
            ("A3", "SUM((B1:D3 C2:D3))"),
            ("A4", "T2!Local"),
            ("A5", "Missing*2"),
            ("A6", "IFERROR(Missing,1)"),
        ],
    );
    assert_eq!(eval(&b, "A1"), N(7.0));
    assert_eq!(eval(&b, "A2"), Value::Error("#NULL!"));
    assert_eq!(eval(&b, "A3"), N(16.0));
    assert_eq!(eval(&b, "A4"), N(1.0));
    assert_eq!(eval(&b, "A5"), Value::Error("#NAME?"));
    assert_eq!(eval(&b, "A6"), N(1.0));
    // A cell moved above the sheet is no name.
    assert!(parse("B2+1", (-5, 0)).is_err());
    // A space beside an operator or a comma is no intersection.
    assert!(parse("SUM( A1 , B1 ) + C1", (0, 0)).is_ok());
    assert!(matches!(parse("A1:B2 B2", (0, 0)), Ok(Expr::Intersect(..))));
}
