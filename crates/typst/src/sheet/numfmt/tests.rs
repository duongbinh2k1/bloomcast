use super::*;
use crate::drawingml::Rgb;

fn show(value: f64, code: &str) -> String {
    number(value, code, false).unwrap().text
}

#[test]
fn digits_grouping_and_decimals() {
    assert_eq!(show(1234567.891, "#,##0"), "1,234,568");
    assert_eq!(show(1234567.891, "#,##0.00"), "1,234,567.89");
    assert_eq!(show(0.5, "0.00"), "0.50");
    assert_eq!(show(0.5, "#.##"), ".5");
    assert_eq!(show(1.005, "0.00"), "1.01");
    assert_eq!(show(-1234.5, "#,##0"), "-1,235");
    assert_eq!(show(7.0, "000"), "007");
    assert_eq!(show(0.0, "#,##0"), "0");
    assert_eq!(show(1250000.0, "#,##0\" ₫\""), "1,250,000 ₫");
    assert_eq!(show(1250000.0, "#,##0,\"k\""), "1,250k");
    assert_eq!(show(1.5, "0.0??"), "1.5  ");
    assert_eq!(show(-2.0, "0.00"), "-2.00");
    assert_eq!(show(-0.001, "0.00"), "0.00");
}

#[test]
fn sections_colours_and_conditions() {
    let code = "#,##0_);[Red](#,##0);\"-\"";
    assert_eq!(show(1000.0, code), "1,000 ");
    let negative = number(-1000.0, code, false).unwrap();
    assert_eq!(negative.text, "(1,000)");
    assert_eq!(negative.colour, Some(Rgb(255, 0, 0)));
    assert_eq!(show(0.0, code), "-");
    assert_eq!(show(150.0, "[>=100]\"big\";\"small\""), "big");
    assert_eq!(show(5.0, "[>=100]\"big\";\"small\""), "small");
    assert_eq!(show(1234.5, "[$₫-42A] #,##0"), "₫ 1,235");
    assert_eq!(show(1234.5, "[$-409]#,##0.0"), "1,234.5");
}

#[test]
fn percent_scientific_and_general() {
    assert_eq!(show(0.08, "0%"), "8%");
    assert_eq!(show(0.0825, "0.00%"), "8.25%");
    assert_eq!(show(12345.0, "0.00E+00"), "1.23E+04");
    assert_eq!(show(0.00012, "0.00E+00"), "1.20E-04");
    assert_eq!(show(12345.0, "##0.0E+0"), "12.3E+3");
    assert_eq!(show(1.0 / 3.0, "General"), "0.333333333");
    assert_eq!(show(1234567.0, "General"), "1234567");
    assert_eq!(show(123456789012.0, "General"), "1.23457E+11");
    assert_eq!(show(0.1 + 0.2, "General"), "0.3");
    assert!(number(0.5, "# ?/?", false).is_err());
}

#[test]
fn dates_and_times() {
    // 2026-12-31 is serial 46387.
    assert_eq!(show(46387.0, "dd/mm/yyyy"), "31/12/2026");
    assert_eq!(show(46387.0, "d-mmm-yy"), "31-Dec-26");
    assert_eq!(show(46387.0, "dddd, mmmm d"), "Thursday, December 31");
    assert_eq!(show(46387.75, "h:mm AM/PM"), "6:00 PM");
    assert_eq!(show(46387.5 + 61.0 / 86400.0, "hh:mm:ss"), "12:01:01");
    assert_eq!(show(1.5, "[h]:mm"), "36:00");
    assert_eq!(show(46387.25, "yyyy-mm-dd hh:mm"), "2026-12-31 06:00");
    assert_eq!(show(60.0, "yyyy-mm-dd"), "1900-02-29");
    assert_eq!(show(61.0, "yyyy-mm-dd"), "1900-03-01");
    assert_eq!(show(1.0, "yyyy-mm-dd"), "1900-01-01");
    assert_eq!(number(0.0, "yyyy-mm-dd", true).unwrap().text, "1904-01-01");
}

#[test]
fn text_sections() {
    assert_eq!(text("abc", "0;0;0;\"[\"@\"]\"").text, "[abc]");
    assert_eq!(text("abc", "@\" kg\"").text, "abc kg");
    assert_eq!(text("abc", "#,##0").text, "abc");
}

#[test]
fn elapsed_times() {
    // 3 days, 3:23:53.376.
    #[allow(clippy::approx_constant)]
    let pi = 3.141_59;
    assert_eq!(show(pi, "[h]:m:s.000"), "75:23:53.376");
    assert_eq!(show(pi, "[m]:s.000"), "4523:53.376");
    assert_eq!(show(pi, "[s].000"), "271433.376");
    // Minutes after seconds, and plain runs of an elapsed unit.
    assert_eq!(show(pi, "s:m\" @ hour \"[hh]"), "53:23 @ hour 75");
    assert_eq!(show(pi, "[h]\" or \"h"), "75 or 75");
    // Negative elapsed times keep their sign; negative dates do not show.
    assert_eq!(show(-pi, "[h]:mm:ss"), "-75:23:53");
    assert_eq!(show(-1.0, "yyyy-mm-dd"), "########");
}

#[test]
fn conditions_keep_the_sign_unless_they_take_negatives_only() {
    assert_eq!(show(-9.0, "[>-10]#\" Big\""), "-9 Big");
    assert_eq!(show(-11.0, "[<>-10]#\" Wow\""), "-11 Wow");
    assert_eq!(show(-11.0, "[=-10]#\" Wow\""), "-11");
    assert_eq!(show(-5.0, "[<0]\"minus \"#;0"), "minus 5");
    assert_eq!(show(10.0, "[< 10]#\" Wow\""), "10");
}

#[test]
fn am_pm_case_commas_and_padding() {
    assert_eq!(show(0.75, "h a/p"), "6 p");
    assert_eq!(show(0.25, "h A/P"), "6 A");
    assert_eq!(show(1234567.0, ",0"), ",1234567");
    assert_eq!(show(1234567.0, "0.#,"), "1234.6");
    assert_eq!(show(1234567.0, "#,.#,"), "1.2");
    assert_eq!(show(-1234567.0, "?,?????????"), "-    1,234,567");
    assert_eq!(show(5.0, "\"none\""), "none");
}

#[test]
fn scientific_layouts() {
    let v = 123456.789;
    assert_eq!(show(v, "|#,e-#|"), "|1e5|");
    assert_eq!(show(v, "|#,######.####|e-|#|"), "|123,456.789|e|0|");
    assert_eq!(show(v, "|????.????|e-|?|"), "|  12.3457|e|4|");
    assert_eq!(show(v, "|#.#|e+|#|"), "|1.2|e|+5|");
    assert_eq!(
        show(1.23456789e-5, "|0,000000.0000|e+|0|"),
        "|0,000,123.4568|e|-7|"
    );
    assert_eq!(show(1.2345678e142, "|#.#|e+|????|"), "|1.2|e|+ 142|");
    assert_eq!(show(0.0, "|????.????|e-|?|"), "|0000.    |e|0|");
    assert_eq!(show(-v, "#%e-#"), "-1%e5");
}

#[test]
fn iso_dates_become_serials() {
    assert_eq!(serial("1990-01-01", false), Some(32874.0));
    assert_eq!(serial("1900-01-01", false), Some(1.0));
    assert_eq!(serial("1900-03-01", false), Some(61.0));
    assert_eq!(serial("1904-01-02", true), Some(1.0));
    assert_eq!(serial("2026-12-31T18:00:00Z", false), Some(46387.75));
    assert_eq!(serial("T12:00:00", false), Some(0.5));
    assert_eq!(serial("2026-13-01", false), None);
    assert_eq!(serial("yesterday", false), None);
    for n in [1, 59, 61, 46387] {
        let (y, m, d) = civil(n, false);
        assert_eq!(
            serial(&format!("{y:04}-{m:02}-{d:02}"), false),
            Some(n as f64)
        );
    }
}

#[test]
fn long_second_fractions_are_refused() {
    assert_eq!(show(0.5, "hh:mm:ss.000"), "12:00:00.000");
    let code = format!("hh:mm:ss.{}", "0".repeat(64));
    assert!(number(0.5, &code, false).is_err());
}
