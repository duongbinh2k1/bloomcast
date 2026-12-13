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

/// Fraction digits kept by a division (before trailing zeros are dropped).
const DIVISION_PLACES: u32 = 10;
/// Most fraction digits a result keeps (a product of long fractions is rounded).
const MAX_PLACES: u32 = 20;

/// Arithmetic on exact decimals as a scaled integer (`value = mantissa / 10^scale`).
/// `None` when a result does not fit (about 38 significant digits).
impl Decimal {
    fn scaled(&self) -> Option<(i128, u32)> {
        let scale = u32::try_from(self.frac.len()).ok()?;
        let digits: i128 = format!("{}{}", self.int, self.frac).parse().ok()?;
        Some((if self.negative { -digits } else { digits }, scale))
    }

    fn from_scaled(mantissa: i128, scale: u32) -> Self {
        let digits = mantissa.unsigned_abs().to_string();
        let scale = scale as usize;
        let padded = format!("{digits:0>width$}", width = scale + 1);
        let (int, frac) = padded.split_at(padded.len() - scale);
        Self::new(mantissa < 0, int, frac.to_string()).trimmed()
    }

    /// Both operands at the larger scale.
    fn aligned(&self, other: &Self) -> Option<(i128, i128, u32)> {
        let ((a, sa), (b, sb)) = (self.scaled()?, other.scaled()?);
        let scale = sa.max(sb);
        let up = |m: i128, s: u32| m.checked_mul(10i128.checked_pow(scale - s)?);
        Some((up(a, sa)?, up(b, sb)?, scale))
    }

    pub fn add(&self, other: &Self) -> Option<Self> {
        let (a, b, scale) = self.aligned(other)?;
        Some(Self::from_scaled(a.checked_add(b)?, scale))
    }

    pub fn sub(&self, other: &Self) -> Option<Self> {
        let (a, b, scale) = self.aligned(other)?;
        Some(Self::from_scaled(a.checked_sub(b)?, scale))
    }

    pub fn mul(&self, other: &Self) -> Option<Self> {
        let ((a, sa), (b, sb)) = (self.scaled()?, other.scaled()?);
        let product = Self::from_scaled(a.checked_mul(b)?, sa + sb);
        Some(if sa + sb > MAX_PLACES {
            product.round(MAX_PLACES as usize).trimmed()
        } else {
            product
        })
    }

    /// Rounded half away from zero to [`DIVISION_PLACES`]; `None` for a zero divisor.
    pub fn div(&self, other: &Self) -> Option<Self> {
        let ((a, sa), (b, sb)) = (self.scaled()?, other.scaled()?);
        if b == 0 {
            return None;
        }
        // a/b = (A·10^(sb+p+1)) / (B·10^sa), one extra digit to round on.
        let numerator = a.checked_mul(10i128.checked_pow(sb + DIVISION_PLACES + 1)?)?;
        let denominator = b.checked_mul(10i128.checked_pow(sa)?)?;
        let quotient = numerator / denominator;
        let rounded = (quotient + quotient.signum() * 5) / 10;
        Some(Self::from_scaled(rounded, DIVISION_PLACES))
    }

    /// The remainder with the sign of the dividend; `None` for a zero divisor.
    pub fn rem(&self, other: &Self) -> Option<Self> {
        let (a, b, scale) = self.aligned(other)?;
        (b != 0).then(|| Self::from_scaled(a % b, scale))
    }

    pub fn cmp_value(&self, other: &Self) -> Option<std::cmp::Ordering> {
        let (a, b, _) = self.aligned(other)?;
        Some(a.cmp(&b))
    }

    /// Plain text: `-12.5`, `3`.
    pub fn text(&self) -> String {
        let sign = if self.negative { "-" } else { "" };
        if self.frac.is_empty() {
            format!("{sign}{}", self.int)
        } else {
            format!("{sign}{}.{}", self.int, self.frac)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Decimal {
        Decimal::parse(text).unwrap()
    }

    #[test]
    fn arithmetic_is_exact() {
        assert_eq!(d("0.1").add(&d("0.2")).unwrap().text(), "0.3");
        assert_eq!(d("1.10").sub(&d("2.5")).unwrap().text(), "-1.4");
        assert_eq!(d("19.99").mul(&d("3")).unwrap().text(), "59.97");
        assert_eq!(d("51500000").mul(&d("0.08")).unwrap().text(), "4120000");
        assert_eq!(d("10").div(&d("4")).unwrap().text(), "2.5");
        assert_eq!(d("2").div(&d("3")).unwrap().text(), "0.6666666667");
        assert_eq!(d("-2").div(&d("3")).unwrap().text(), "-0.6666666667");
        assert_eq!(d("7.5").rem(&d("2")).unwrap().text(), "1.5");
        assert_eq!(d("-7").rem(&d("3")).unwrap().text(), "-1");
        assert!(d("1").div(&d("0")).is_none());
        assert!(d("1").rem(&d("0.00")).is_none());
        assert!(d("1e30").mul(&d("1e30")).is_none());
        assert_eq!(
            d("0.0000000001").mul(&d("0.00000000001")).unwrap().text(),
            "0"
        );
    }
}
