//! `A1`-style addresses: column letters to numbers and back, and cells.

/// `A` → 0, `AB` → 27.
pub fn column_number(letters: &str) -> Option<u32> {
    let mut n: u32 = 0;
    for c in letters.chars() {
        let d = u32::from(c.to_ascii_uppercase()) - u32::from('A') + 1;
        if !(1..=26).contains(&d) {
            return None;
        }
        n = n.checked_mul(26)?.checked_add(d)?;
    }
    n.checked_sub(1)
}

/// `B3` → (row 2, column 1).
pub fn cell_ref(text: &str) -> Option<(u32, u32)> {
    let text = text.replace('$', "");
    let split = text.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = text.split_at(split);
    Some((
        digits.parse::<u32>().ok()?.checked_sub(1)?,
        column_number(letters)?,
    ))
}

/// `A1`-style column letters of a 0-based column: 0 → `A`, 27 → `AB`.
pub fn column_letters(mut col: u32) -> String {
    let mut out = Vec::new();
    loop {
        out.push(char::from(b'A' + (col % 26) as u8));
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    out.iter().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_numbers_round_trip() {
        for (col, letters) in [(0, "A"), (25, "Z"), (26, "AA"), (27, "AB"), (16_383, "XFD")] {
            assert_eq!(column_letters(col), letters);
            assert_eq!(column_number(letters), Some(col));
        }
        assert_eq!(cell_ref("$B$3"), Some((2, 1)));
    }
}
