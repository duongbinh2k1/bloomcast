//! Shape guides (ECMA-376 §20.1.9.11): named values a geometry computes
//! from the shape's size and adjust values with a small formula language,
//! in order, each formula reading the guides before it.

use std::collections::HashMap;

/// 60,000ths of a degree in a radian.
const ANGLE_UNITS: f64 = 60_000.0 * 180.0 / std::f64::consts::PI;

/// Guide values by name, with the built-in ones for a `w` × `h` shape.
pub(crate) struct Guides {
    values: HashMap<String, f64>,
}

impl Guides {
    pub(crate) fn new(w: f64, h: f64) -> Self {
        let (ss, ls) = (w.min(h), w.max(h));
        let mut values = HashMap::new();
        let mut set = |name: &str, value: f64| {
            values.insert(name.to_string(), value);
        };
        for (name, value) in [
            ("w", w),
            ("h", h),
            ("l", 0.0),
            ("t", 0.0),
            ("r", w),
            ("b", h),
            ("hc", w / 2.0),
            ("vc", h / 2.0),
            ("ss", ss),
            ("ls", ls),
            ("cd2", 10_800_000.0),
            ("cd4", 5_400_000.0),
            ("cd8", 2_700_000.0),
            ("3cd4", 16_200_000.0),
            ("3cd8", 8_100_000.0),
            ("5cd8", 13_500_000.0),
            ("7cd8", 18_900_000.0),
        ] {
            set(name, value);
        }
        for n in [2, 3, 4, 5, 6, 8, 10, 12, 16, 32] {
            let d = f64::from(n);
            set(&format!("wd{n}"), w / d);
            set(&format!("hd{n}"), h / d);
            set(&format!("ssd{n}"), ss / d);
        }
        Self { values }
    }

    /// A formula's argument: a guide's value, or a number; 0 when it is
    /// neither, as a broken file may name a guide it does not define.
    pub(crate) fn arg(&self, token: &str) -> f64 {
        self.values
            .get(token)
            .copied()
            .or_else(|| token.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
    }

    /// Sets guide `name` to `formula`'s value.
    pub(crate) fn define(&mut self, name: &str, formula: &str) {
        let value = self.eval(formula);
        self.values.insert(name.to_string(), value);
    }

    /// Whether guide `name` is defined (an adjust value already given).
    pub(crate) fn has(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }

    /// A formula's value; 0 for a formula it cannot read, and for any
    /// result that is not a finite number.
    pub(crate) fn eval(&self, formula: &str) -> f64 {
        let mut tokens = formula.split_ascii_whitespace();
        let op = tokens.next().unwrap_or_default();
        let args: Vec<f64> = tokens.map(|t| self.arg(t)).collect();
        let a = |i: usize| args.get(i).copied().unwrap_or(0.0);
        let (x, y, z) = (a(0), a(1), a(2));
        let value = match op {
            "val" => x,
            "*/" => {
                if z == 0.0 {
                    0.0
                } else {
                    x * y / z
                }
            }
            "+-" => x + y - z,
            "+/" => {
                if z == 0.0 {
                    0.0
                } else {
                    (x + y) / z
                }
            }
            "?:" => {
                if x > 0.0 {
                    y
                } else {
                    z
                }
            }
            "abs" => x.abs(),
            "at2" => y.atan2(x) * ANGLE_UNITS,
            "cat2" => x * z.atan2(y).cos(),
            "sat2" => x * z.atan2(y).sin(),
            "cos" => x * (y / ANGLE_UNITS).cos(),
            "sin" => x * (y / ANGLE_UNITS).sin(),
            "tan" => x * (y / ANGLE_UNITS).tan(),
            "max" => x.max(y),
            "min" => x.min(y),
            "mod" => (x * x + y * y + z * z).sqrt(),
            "pin" => {
                if y < x {
                    x
                } else if y > z {
                    z
                } else {
                    y
                }
            }
            "sqrt" => x.max(0.0).sqrt(),
            _ => 0.0,
        };
        if value.is_finite() { value } else { 0.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_follow_the_standard() {
        let g = Guides::new(200.0, 100.0);
        assert_eq!(g.eval("val 18750"), 18750.0);
        assert_eq!(g.eval("*/ w 1 4"), 50.0);
        assert_eq!(g.eval("*/ w 1 0"), 0.0);
        assert_eq!(g.eval("+- hc 10 vc"), 60.0);
        assert_eq!(g.eval("+/ w h 3"), 100.0);
        assert_eq!(g.eval("?: -1 5 7"), 7.0);
        assert_eq!(g.eval("pin 0 150 100"), 100.0);
        assert_eq!(g.eval("max ss ls"), 200.0);
        assert_eq!(g.eval("mod 3 4 0"), 5.0);
        assert_eq!(g.eval("at2 0 1").round(), 5_400_000.0);
        assert!((g.eval("cos 100 cd2") + 100.0).abs() < 1e-9);
        assert!((g.eval("sin 100 cd4") - 100.0).abs() < 1e-9);
        assert!((g.eval("cat2 10 1 0") - 10.0).abs() < 1e-9);
        assert_eq!(g.eval("sqrt -4"), 0.0);
        assert_eq!(g.eval("bogus 1 2 3"), 0.0);
        assert_eq!(g.eval("*/ nothing 1 1"), 0.0);
        assert!(g.eval("tan 1 cd4").is_finite());
    }
}
