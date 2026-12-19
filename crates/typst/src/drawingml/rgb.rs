//! sRGB colours, as DrawingML and SpreadsheetML write them (`RRGGBB`), and
//! the HSL conversions their colour modifiers work in.

/// An sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const BLACK: Rgb = Rgb(0, 0, 0);

    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

/// `RRGGBB` or `AARRGGBB`.
pub(crate) fn hex_rgb(value: &str) -> Option<Rgb> {
    let value = value.trim();
    let hex = match value.len() {
        8 => &value[2..],
        6 => value,
        _ => return None,
    };
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some(Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

/// Hue (0–1), saturation and lightness of a colour.
pub(crate) fn hsl(Rgb(r, g, b): Rgb) -> (f64, f64, f64) {
    let (r, g, b) = (
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f64::EPSILON {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

/// The colour of a hue (0–1), saturation and lightness.
pub(crate) fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
    let channel = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    if s == 0.0 {
        let v = channel(l);
        return Rgb(v, v, v);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hue = |mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    Rgb(
        channel(hue(h + 1.0 / 3.0)),
        channel(hue(h)),
        channel(hue(h - 1.0 / 3.0)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_reads_rgb_and_argb() {
        assert_eq!(hex_rgb("FF8000"), Some(Rgb(0xFF, 0x80, 0x00)));
        assert_eq!(hex_rgb(" 80FF8000 "), Some(Rgb(0xFF, 0x80, 0x00)));
        assert_eq!(hex_rgb("F80"), None);
        assert_eq!(Rgb(0xFF, 0x80, 0x00).hex(), "#ff8000");
    }

    #[test]
    fn hsl_round_trips() {
        for rgb in [Rgb(0x44, 0x72, 0xC4), Rgb(0, 0, 0), Rgb(0xED, 0x7D, 0x31)] {
            let (h, s, l) = hsl(rgb);
            assert_eq!(from_hsl(h, s, l), rgb);
        }
    }
}
