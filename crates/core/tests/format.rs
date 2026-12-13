//! Formatters (S6): `money`, `number`, `date`, `words`, text helpers, locales.

use bloomcast_core::format::{FormatError, Locale, builtin, vi_words};
use serde_json::{Value, json};

fn vi() -> Locale {
    Locale::from_tag("vi-VN").unwrap()
}

fn en() -> Locale {
    Locale::from_tag("en-US").unwrap()
}

fn fmt(locale: &Locale, name: &str, value: Value, args: &[Value]) -> String {
    match builtin(name, Some(&value), args, locale) {
        Ok(Some(Value::String(s))) => s,
        other => panic!("{name}({value}, {args:?}) gave {other:?}"),
    }
}

fn input_error(name: &str, value: Value, args: &[Value]) -> String {
    match builtin(name, Some(&value), args, &vi()) {
        Err(FormatError::Input(message)) => message,
        other => panic!("{name}({value}) should be an input error, gave {other:?}"),
    }
}

// ---------- Vietnamese number to words ----------

#[test]
fn vietnamese_number_words() {
    let table = [
        ("0", "không"),
        ("5", "năm"),
        ("10", "mười"),
        ("11", "mười một"),
        ("14", "mười bốn"),
        ("15", "mười lăm"),
        ("20", "hai mươi"),
        ("21", "hai mươi mốt"),
        ("24", "hai mươi bốn"),
        ("25", "hai mươi lăm"),
        ("55", "năm mươi lăm"),
        ("100", "một trăm"),
        ("101", "một trăm linh một"),
        ("105", "một trăm linh năm"),
        ("110", "một trăm mười"),
        ("115", "một trăm mười lăm"),
        ("121", "một trăm hai mươi mốt"),
        ("1000", "một nghìn"),
        ("1005", "một nghìn không trăm linh năm"),
        ("1010", "một nghìn không trăm mười"),
        ("1100", "một nghìn một trăm"),
        ("10000", "mười nghìn"),
        ("21000", "hai mươi mốt nghìn"),
        ("1000000", "một triệu"),
        ("1000005", "một triệu không trăm linh năm"),
        ("1020000", "một triệu không trăm hai mươi nghìn"),
        ("51500000", "năm mươi mốt triệu năm trăm nghìn"),
        ("1000000000", "một tỷ"),
        ("2050000000", "hai tỷ không trăm năm mươi triệu"),
        ("1000000000000", "một nghìn tỷ"),
        (
            "1234567891234",
            "một nghìn hai trăm ba mươi bốn tỷ năm trăm sáu mươi bảy triệu tám trăm chín mươi mốt nghìn hai trăm ba mươi bốn",
        ),
        ("1000000000000000000", "một tỷ tỷ"),
        ("-15", "âm mười lăm"),
        ("1.5", "một phẩy năm"),
        ("2.05", "hai phẩy không năm"),
        ("3.25", "ba phẩy hai mươi lăm"),
        ("7.50", "bảy phẩy năm"),
    ];
    for (number, words) in table {
        assert_eq!(vi_words(number).unwrap(), words, "{number}");
    }
    assert!(vi_words("12a").is_err());
}

#[test]
fn words_formatter_capitalizes_and_adds_a_unit() {
    let locale = vi();
    assert_eq!(
        fmt(&locale, "words", json!(51500000), &[]),
        "Năm mươi mốt triệu năm trăm nghìn"
    );
    assert_eq!(
        fmt(
            &locale,
            "words",
            json!(51500000),
            &[json!("vi"), json!("đồng")]
        ),
        "Năm mươi mốt triệu năm trăm nghìn đồng"
    );
    assert_eq!(
        fmt(&locale, "words", json!("1005"), &[json!("vi")]),
        "Một nghìn không trăm linh năm"
    );
    assert!(input_error("words", json!(5), &[json!("fr")]).contains("vi"));
}

// ---------- number ----------

#[test]
fn number_rounds_exact_decimals_and_groups_digits() {
    let (v, e) = (vi(), en());
    assert_eq!(fmt(&v, "number", json!(1234.567), &[json!(2)]), "1.234,57");
    assert_eq!(fmt(&v, "number", json!(1234.5), &[]), "1.234,5");
    assert_eq!(fmt(&v, "number", json!(1.005), &[json!(2)]), "1,01");
    assert_eq!(fmt(&v, "number", json!(0.5), &[json!(0)]), "1");
    assert_eq!(fmt(&v, "number", json!(-2.5), &[json!(0)]), "-3");
    assert_eq!(fmt(&v, "number", json!(999.995), &[json!(2)]), "1.000,00");
    assert_eq!(fmt(&v, "number", json!(7), &[json!(2)]), "7,00");
    assert_eq!(fmt(&v, "number", json!("1234567"), &[]), "1.234.567");
    assert_eq!(
        fmt(&v, "number", json!(1e21), &[]),
        "1.000.000.000.000.000.000.000"
    );
    assert_eq!(fmt(&v, "number", json!(-0.001), &[json!(2)]), "0,00");
    assert_eq!(
        fmt(&e, "number", json!(1234567.891), &[json!(1)]),
        "1,234,567.9"
    );
    assert!(input_error("number", json!("abc"), &[]).contains("number"));
}

// ---------- money ----------

#[test]
fn money_in_vietnamese_and_english_locales() {
    let (v, e) = (vi(), en());
    assert_eq!(fmt(&v, "money", json!(51500000), &[]), "51.500.000 ₫");
    assert_eq!(
        fmt(&v, "money", json!(51500000), &[json!("VND"), json!("code")]),
        "51.500.000 VND"
    );
    assert_eq!(fmt(&v, "money", json!(1234.5), &[]), "1.235 ₫");
    assert_eq!(fmt(&v, "money", json!(-1234), &[]), "-1.234 ₫");
    assert_eq!(fmt(&v, "money", json!("51500000"), &[]), "51.500.000 ₫");
    assert_eq!(
        fmt(&v, "money", json!(1234.5), &[json!("USD")]),
        "1.234,50 $"
    );
    assert_eq!(
        fmt(&v, "money", json!(10), &[json!("EUR"), json!("none")]),
        "10,00"
    );
    assert_eq!(fmt(&e, "money", json!(1234.5), &[]), "$1,234.50");
    assert_eq!(fmt(&e, "money", json!(-3), &[json!("EUR")]), "-€3.00");
    assert_eq!(
        fmt(&e, "money", json!(1234.5), &[json!("USD"), json!("code")]),
        "1,234.50 USD"
    );
    assert_eq!(
        fmt(&e, "money", json!(51500000), &[json!("VND")]),
        "₫51,500,000"
    );
    assert!(input_error("money", json!(5), &[json!("VND"), json!("big")]).contains("symbol"));
    assert!(input_error("money", json!(true), &[]).contains("number"));
}

// ---------- date ----------

#[test]
fn dates_with_tokens_and_literals() {
    let v = vi();
    assert_eq!(
        fmt(&v, "date", json!("2026-12-12"), &[json!("DD/MM/YYYY")]),
        "12/12/2026"
    );
    assert_eq!(fmt(&v, "date", json!("2026-03-05"), &[]), "05/03/2026");
    assert_eq!(fmt(&en(), "date", json!("2026-03-05"), &[]), "03/05/2026");
    assert_eq!(
        fmt(
            &v,
            "date",
            json!("2026-12-12"),
            &[json!("[ngày] D [tháng] M [năm] YYYY")]
        ),
        "ngày 12 tháng 12 năm 2026"
    );
    assert_eq!(
        fmt(
            &v,
            "date",
            json!("2026-03-05T08:07:09"),
            &[json!("HH:mm:ss D/M/YY")]
        ),
        "08:07:09 5/3/26"
    );
    assert_eq!(
        fmt(
            &v,
            "date",
            json!("2026-12-12T23:30:00+07:00"),
            &[json!("H:mm DD-MM")]
        ),
        "23:30 12-12"
    );
    assert_eq!(
        fmt(
            &v,
            "date",
            json!("2026-12-12T01:02:03.456Z"),
            &[json!("HH[h]mm")]
        ),
        "01h02"
    );
    assert!(input_error("date", json!("2026-02-30"), &[]).contains("date"));
    assert!(input_error("date", json!("12/12/2026"), &[]).contains("YYYY-MM-DD"));
    assert!(input_error("date", json!(20261212), &[]).contains("YYYY-MM-DD"));
}

// ---------- text helpers and missing values ----------

#[test]
fn text_formatters_and_missing_values() {
    let v = vi();
    assert_eq!(fmt(&v, "upper", json!("đà nẵng"), &[]), "ĐÀ NẴNG");
    assert_eq!(fmt(&v, "title", json!("nguyễn văn a"), &[]), "Nguyễn Văn A");
    assert_eq!(fmt(&v, "truncate", json!("abcdef"), &[json!(3)]), "abc…");
    assert_eq!(fmt(&v, "checkbox", json!(0), &[]), "☐");
    for name in ["money", "number", "date", "words"] {
        assert_eq!(
            builtin(name, None, &[], &v),
            Ok(None),
            "{name} keeps missing values missing"
        );
        assert_eq!(
            builtin(name, Some(&Value::Null), &[], &v),
            Ok(None),
            "{name} of null"
        );
    }
    assert_eq!(
        builtin("nope", None, &[], &v),
        Err(FormatError::Unknown("nope".into()))
    );
}

#[test]
fn unknown_locales_are_rejected() {
    assert!(Locale::from_tag("xx-YY").is_none());
    assert_eq!(vi().tag(), "vi-VN");
}

// ---------- properties ----------

mod properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn number_grouping_keeps_the_digits(n in any::<i64>()) {
            let text = fmt(&vi(), "number", json!(n), &[]);
            prop_assert_eq!(text.replace('.', ""), n.to_string());
        }

        #[test]
        fn words_are_well_formed(n in any::<u64>()) {
            let words = vi_words(&n.to_string()).unwrap();
            prop_assert!(!words.contains("  ") && !words.starts_with(' ') && !words.ends_with(' '));
            prop_assert!(!words.contains("mười một mươi"));
            // A group of zeros is never read ("không nghìn", "không triệu").
            prop_assert!(!words.contains("không nghìn") && !words.contains("không triệu"));
            if n > 0 {
                prop_assert!(!words.starts_with("không"), "{}", words);
            }
        }

        #[test]
        fn rounding_matches_integer_arithmetic(cents in -1_000_000_000i64..1_000_000_000, extra in 0u8..10) {
            // value = cents/100 + extra/1000, rounded half away from zero to 2 places
            let negative = cents < 0;
            let abs = cents.unsigned_abs();
            let text = format!("{}{}.{:02}{}", if negative { "-" } else { "" }, abs / 100, abs % 100, extra);
            let rounded = abs + u64::from(extra >= 5);
            let expected = if rounded == 0 { "0,00".to_string() } else {
                let body = format!("{},{:02}", grouped(rounded / 100), rounded % 100);
                if negative { format!("-{body}") } else { body }
            };
            prop_assert_eq!(fmt(&vi(), "number", json!(text), &[json!(2)]), expected);
        }
    }

    fn grouped(n: u64) -> String {
        let digits = n.to_string();
        let mut out = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push('.');
            }
            out.push(c);
        }
        out
    }
}
