//! Exact decimal numbers taken from the JSON text, so rounding follows what
//! the data says (`1.005` → `1.01`) instead of binary floating point.

use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Decimal {
    pub negative: bool,
    /// Integer digits (ASCII), no leading zeros; `"0"` for zero.
    pub int: String,
    /// Fraction digits (ASCII), possibly with trailing zeros.
    pub frac: String,
}

impl Decimal {
    /// A JSON number, or text holding one (`"51500000"`, `" -1.5 "`).
    pub fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Number(n) => Self::parse(&n.to_string()),
            Value::String(s) => Self::parse(s.trim()),
            _ => None,
        }
    }

    /// `-12.5`, `+3`, `1e21`, `1.5E-7`.
    pub fn parse(text: &str) -> Option<Self> {
        let (negative, rest) = match text.as_bytes().first()? {
            b'-' => (true, &text[1..]),
            b'+' => (false, &text[1..]),
            _ => (false, text),
        };
        let (mantissa, exponent) = match rest.find(['e', 'E']) {
            Some(at) => (&rest[..at], rest[at + 1..].parse::<i32>().ok()?),
            None => (rest, 0),
        };
        let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let all_digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        if int.is_empty() && frac.is_empty() || !all_digits(int) || !all_digits(frac) {
            return None;
        }
        // Shift the decimal point by the exponent.
        let digits = format!("{int}{frac}");
        let point = i64::try_from(int.len()).ok()? + i64::from(exponent);
        let (int, frac) = if point <= 0 {
            let zeros = usize::try_from(-point).ok()?;
            (String::new(), format!("{}{digits}", "0".repeat(zeros)))
        } else {
            let point = usize::try_from(point).ok()?;
            if point >= digits.len() {
                (
                    format!("{digits}{}", "0".repeat(point - digits.len())),
                    String::new(),
                )
            } else {
                (digits[..point].to_string(), digits[point..].to_string())
            }
        };
        Some(Self::new(negative, &int, frac))
    }

    fn new(negative: bool, int: &str, frac: String) -> Self {
        let int = int.trim_start_matches('0');
        let int = if int.is_empty() { "0" } else { int }.to_string();
        let mut decimal = Self {
            negative,
            int,
            frac,
        };
        if decimal.is_zero() {
            decimal.negative = false;
        }
        decimal
    }

    pub fn is_zero(&self) -> bool {
        self.int == "0" && self.frac.bytes().all(|b| b == b'0')
    }

    /// Rounds half away from zero to `places` fraction digits (padding with zeros).
    pub fn round(&self, places: usize) -> Self {
        if self.frac.len() <= places {
            let frac = format!("{:0<places$}", self.frac);
            return Self::new(self.negative, &self.int, frac);
        }
        let round_up = self.frac.as_bytes()[places] >= b'5';
        let mut digits: Vec<u8> = format!("{}{}", self.int, &self.frac[..places]).into_bytes();
        if round_up {
            let mut i = digits.len();
            loop {
                if i == 0 {
                    digits.insert(0, b'1');
                    break;
                }
                i -= 1;
                if digits[i] == b'9' {
                    digits[i] = b'0';
                } else {
                    digits[i] += 1;
                    break;
                }
            }
        }
        let digits = String::from_utf8(digits).unwrap_or_default();
        let (int, frac) = digits.split_at(digits.len() - places);
        Self::new(self.negative, int, frac.to_string())
    }

    /// Fraction without trailing zeros.
    pub fn trimmed(&self) -> Self {
        Self::new(
            self.negative,
            &self.int,
            self.frac.trim_end_matches('0').to_string(),
        )
    }

    /// Digits grouped by three, e.g. `1.234,5` (unsigned).
    pub fn grouped(&self, group: char, decimal: char) -> String {
        let mut out = String::with_capacity(self.int.len() + self.frac.len() + 8);
        for (i, digit) in self.int.chars().enumerate() {
            if i > 0 && (self.int.len() - i).is_multiple_of(3) {
                out.push(group);
            }
            out.push(digit);
        }
        if !self.frac.is_empty() {
            out.push(decimal);
            out.push_str(&self.frac);
        }
        out
    }
}
