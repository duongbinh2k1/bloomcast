//! Code 128 barcodes (ISO/IEC 15417): printable ASCII with code set B,
//! runs of digits packed two per symbol with code set C.

/// Bar and space widths of symbols 0–105 (6 elements, 11 modules each).
const PATTERNS: [&str; 106] = [
    "212222", "222122", "222221", "121223", "121322", "131222", "122213", "122312", "132212",
    "221213", "221312", "231212", "112232", "122132", "122231", "113222", "123122", "123221",
    "223211", "221132", "221231", "213212", "223112", "312131", "311222", "321122", "321221",
    "312212", "322112", "322211", "212123", "212321", "232121", "111323", "131123", "131321",
    "112313", "132113", "132311", "211313", "231113", "231311", "112133", "112331", "132131",
    "113123", "113321", "133121", "313121", "211331", "231131", "213113", "213311", "213131",
    "311123", "311321", "331121", "312113", "312311", "332111", "314111", "221411", "431111",
    "111224", "111422", "121124", "121421", "141122", "141221", "112214", "112412", "122114",
    "122411", "142112", "142211", "241211", "221114", "413111", "241112", "134111", "111242",
    "121142", "121241", "114212", "124112", "124211", "411212", "421112", "421211", "212141",
    "214121", "412121", "111143", "111341", "131141", "114113", "114311", "411113", "411311",
    "113141", "114131", "311141", "411131", "211412", "211214", "211232",
];
const STOP: &str = "2331112";
const START_B: usize = 104;
const START_C: usize = 105;
const TO_B: usize = 100;
const TO_C: usize = 99;
/// Longest text accepted (a longer barcode does not fit a page anyway).
const MAX_LEN: usize = 200;

/// Module widths, alternating bar and space and starting with a bar,
/// including the check symbol and the stop pattern (no quiet zone).
pub(crate) fn encode(text: &str) -> Result<Vec<u8>, String> {
    if text.is_empty() {
        return Err("a barcode needs text".into());
    }
    if text.len() > MAX_LEN {
        return Err(format!("a barcode holds at most {MAX_LEN} characters"));
    }
    if let Some(bad) = text.chars().find(|c| !(' '..='~').contains(c)) {
        return Err(format!(
            "a Code 128 barcode holds printable ASCII only, found {bad:?}"
        ));
    }
    let symbols = symbols(text.as_bytes());
    let check = symbols
        .iter()
        .enumerate()
        .map(|(i, &s)| s * i.max(1))
        .sum::<usize>()
        % 103;
    let mut widths = Vec::new();
    for &symbol in symbols.iter().chain(std::iter::once(&check)) {
        widths.extend(PATTERNS[symbol].bytes().map(|b| b - b'0'));
    }
    widths.extend(STOP.bytes().map(|b| b - b'0'));
    Ok(widths)
}

fn digits_at(bytes: &[u8], at: usize) -> usize {
    bytes[at..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count()
}

/// Start symbol, data symbols and code switches (no check symbol).
fn symbols(bytes: &[u8]) -> Vec<usize> {
    let leading = digits_at(bytes, 0);
    let mut in_c = leading >= 4 && (leading == bytes.len() || leading >= 6)
        || leading == 2 && bytes.len() == 2;
    let mut out = vec![if in_c { START_C } else { START_B }];
    let mut at = 0;
    while at < bytes.len() {
        let run = digits_at(bytes, at);
        if in_c {
            if run >= 2 {
                out.push(usize::from(bytes[at] - b'0') * 10 + usize::from(bytes[at + 1] - b'0'));
                at += 2;
                continue;
            }
            out.push(TO_B);
            in_c = false;
        }
        // Worth switching to C for a run of 6 digits (4 at the end).
        let at_end = at + run == bytes.len();
        if run >= 6 || (run >= 4 && at_end) {
            if run % 2 == 1 {
                out.push(usize::from(bytes[at] - b' '));
                at += 1;
            }
            out.push(TO_C);
            in_c = true;
            continue;
        }
        out.push(usize::from(bytes[at] - b' '));
        at += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pattern_is_eleven_modules() {
        for (i, p) in PATTERNS.iter().enumerate() {
            let sum: u32 = p.bytes().map(|b| u32::from(b - b'0')).sum();
            assert_eq!(sum, 11, "symbol {i}");
        }
        assert_eq!(STOP.bytes().map(|b| u32::from(b - b'0')).sum::<u32>(), 13);
    }

    #[test]
    fn text_uses_code_b_and_digit_runs_code_c() {
        assert_eq!(symbols(b"AB"), [START_B, 33, 34]);
        assert_eq!(symbols(b"1234"), [START_C, 12, 34]);
        assert_eq!(symbols(b"12"), [START_C, 12]);
        assert_eq!(symbols(b"A1234567"), [START_B, 33, 17, TO_C, 23, 45, 67]);
        assert_eq!(symbols(b"123456X"), [START_C, 12, 34, 56, TO_B, 56]);
        assert_eq!(symbols(b"A12"), [START_B, 33, 17, 18]);
    }

    #[test]
    fn check_symbol_and_size() {
        // Start B (104) + 'P'(48)·1 + 'J'(42)·2 + 'J'·3 + '1'(17)·4 + '2'(18)·5
        // + '3'(19)·6 + 'C'(35)·7 = 879 ≡ 55 (mod 103).
        let widths = encode("PJJ123C").unwrap();
        let symbols = 1 + 7 + 1; // start, data, check
        assert_eq!(widths.len(), symbols * 6 + 7);
        let check = &widths[8 * 6..9 * 6];
        let expected: Vec<u8> = PATTERNS[55].bytes().map(|b| b - b'0').collect();
        assert_eq!(check, expected.as_slice());
        assert!(encode("").is_err());
        assert!(encode("Tiếng").is_err());
    }
}
