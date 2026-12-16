//! `numbering.xml` → list labels ("1.", "a)", "•"), counted in document
//! order the way Word does.
//!
//! A paragraph refers to a `w:num` (numId) and a level (ilvl); the `w:num`
//! points at a `w:abstractNum` holding each level's format, text, indents
//! and label font. Lists sharing an abstract definition share counters,
//! unless the `w:num` restarts them with a `w:startOverride`.

use std::collections::HashMap;

use crate::model::{Label, LabelSuffix, ParagraphProps, RunProps};
use crate::styles::{StyleSheet, paragraph_props};
use crate::xml::Element;

/// Word allows levels 0–8.
const LEVELS: usize = 9;

/// A paragraph's `w:numPr`: (numId, ilvl).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberRef {
    pub num_id: String,
    pub level: usize,
}

impl NumberRef {
    /// `w:numPr`; numId 0 explicitly removes numbering (→ `Some` with "0").
    pub fn read(num_pr: &Element) -> Option<Self> {
        let num_id = num_pr.child_val("numId")?.to_string();
        let level = num_pr
            .child_val("ilvl")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0)
            .min(LEVELS - 1);
        Some(Self { num_id, level })
    }

    pub fn is_none(&self) -> bool {
        self.num_id == "0"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Decimal,
    DecimalZero,
    LowerLetter,
    UpperLetter,
    LowerRoman,
    UpperRoman,
    Bullet,
    None,
}

impl Format {
    fn read(value: Option<&str>) -> Self {
        match value {
            Some("decimalZero") => Self::DecimalZero,
            Some("lowerLetter") => Self::LowerLetter,
            Some("upperLetter") => Self::UpperLetter,
            Some("lowerRoman") => Self::LowerRoman,
            Some("upperRoman") => Self::UpperRoman,
            Some("bullet") => Self::Bullet,
            Some("none") => Self::None,
            // decimal, ordinal, cardinal… and anything unknown read as numbers.
            _ => Self::Decimal,
        }
    }

    fn render(self, value: i64) -> String {
        match self {
            Self::Decimal => value.to_string(),
            Self::DecimalZero if (0..10).contains(&value) => format!("0{value}"),
            Self::DecimalZero => value.to_string(),
            Self::LowerLetter => letters(value),
            Self::UpperLetter => letters(value).to_uppercase(),
            Self::LowerRoman => roman(value).to_lowercase(),
            Self::UpperRoman => roman(value),
            Self::Bullet | Self::None => String::new(),
        }
    }
}

/// A note number in a `w:numFmt` format (`default` when none is given).
pub fn note_number(format: Option<&str>, default: &str, value: i64) -> String {
    Format::read(Some(format.unwrap_or(default))).render(value)
}

#[derive(Debug, Clone)]
struct Level {
    start: i64,
    format: Format,
    text: String,
    suffix: LabelSuffix,
    /// Legal numbering: every level in the label shows as a decimal.
    legal: bool,
    /// `w:lvlRestart`: 0 never restarts; `n` restarts after level n-1 (1-based).
    restart: Option<usize>,
    paragraph: ParagraphProps,
    run: RunProps,
}

#[derive(Debug, Clone)]
struct Num {
    abstract_id: String,
    /// Levels whose start is overridden: this list counts on its own.
    starts: HashMap<usize, i64>,
}

#[derive(Debug, Default)]
pub struct Numbering {
    abstracts: HashMap<String, Vec<Option<Level>>>,
    nums: HashMap<String, Num>,
    /// Current value per counter set and level (`None`: not started).
    counters: HashMap<String, [Option<i64>; LEVELS]>,
}

impl Numbering {
    pub fn read(numbering: Option<&Element>, sheet: &StyleSheet) -> Self {
        let mut this = Self::default();
        let Some(numbering) = numbering else {
            return this;
        };
        for element in numbering.elements() {
            match element.name.as_str() {
                "abstractNum" => {
                    let Some(id) = element.attr("abstractNumId") else {
                        continue;
                    };
                    let mut levels = vec![None; LEVELS];
                    for lvl in element.elements().filter(|e| e.name == "lvl") {
                        let index = lvl
                            .attr("ilvl")
                            .and_then(|v| v.parse::<usize>().ok())
                            .unwrap_or(0);
                        if index < LEVELS {
                            levels[index] = Some(read_level(lvl, sheet));
                        }
                    }
                    this.abstracts.insert(id.to_string(), levels);
                }
                "num" => {
                    let (Some(id), Some(abstract_id)) =
                        (element.attr("numId"), element.child_val("abstractNumId"))
                    else {
                        continue;
                    };
                    let starts = element
                        .elements()
                        .filter(|e| e.name == "lvlOverride")
                        .filter_map(|o| {
                            let level = o.attr("ilvl")?.parse::<usize>().ok()?;
                            let start = o.child_val("startOverride")?.parse::<i64>().ok()?;
                            Some((level, start))
                        })
                        .collect();
                    this.nums.insert(
                        id.to_string(),
                        Num {
                            abstract_id: abstract_id.to_string(),
                            starts,
                        },
                    );
                }
                _ => {}
            }
        }
        this
    }

    fn level(&self, num: &Num, index: usize) -> Option<&Level> {
        self.abstracts.get(&num.abstract_id)?.get(index)?.as_ref()
    }

    /// Indents and spacing the level gives its paragraphs.
    pub fn paragraph_props(&self, reference: &NumberRef) -> Option<ParagraphProps> {
        let num = self.nums.get(&reference.num_id)?;
        Some(self.level(num, reference.level)?.paragraph.clone())
    }

    /// Counts one more paragraph of this list and returns its label; the
    /// label's run properties sit on top of the paragraph mark's.
    pub fn next(&mut self, reference: &NumberRef, mark: &RunProps) -> Option<Label> {
        let num = self.nums.get(&reference.num_id)?.clone();
        let level = self.level(&num, reference.level)?.clone();
        let start_of = |index: usize| {
            num.starts
                .get(&index)
                .copied()
                .or_else(|| self.level(&num, index).map(|l| l.start))
                .unwrap_or(1)
        };
        let starts: Vec<i64> = (0..LEVELS).map(start_of).collect();
        let key = if num.starts.is_empty() {
            format!("a{}", num.abstract_id)
        } else {
            format!("n{}", reference.num_id)
        };
        let restarts: Vec<Option<usize>> = (0..LEVELS)
            .map(|i| self.level(&num, i).and_then(|l| l.restart))
            .collect();
        let formats: Vec<Format> = (0..LEVELS)
            .map(|i| self.level(&num, i).map_or(Format::Decimal, |l| l.format))
            .collect();

        let counters = self.counters.entry(key).or_insert([None; LEVELS]);
        let index = reference.level;
        counters[index] = Some(counters[index].map_or(starts[index], |v| v + 1));
        for (deeper, counter) in counters.iter_mut().enumerate().skip(index + 1) {
            // Deeper levels restart unless they restart only after a level
            // deeper than this one (`lvlRestart` is 1-based; 0 = never).
            let restarts_here = match restarts[deeper] {
                Some(0) => false,
                Some(after) => index < after,
                None => true,
            };
            if restarts_here {
                *counter = None;
            }
        }

        let text = if level.format == Format::Bullet {
            bullet(&level.text, level.run.font.as_deref())
        } else {
            let mut text = level.text.clone();
            for shown in (0..LEVELS).rev() {
                let placeholder = format!("%{}", shown + 1);
                if text.contains(&placeholder) {
                    let value = counters[shown].unwrap_or(starts[shown]);
                    let format = if level.legal {
                        Format::Decimal
                    } else {
                        formats[shown]
                    };
                    text = text.replace(&placeholder, &format.render(value));
                }
            }
            text
        };
        let mut props = mark.overlay(&level.run);
        if level.format == Format::Bullet && is_symbol_font(level.run.font.as_deref()) {
            // The symbol was mapped to Unicode: draw it in the text font.
            props.font = mark.font.clone();
        }
        // Word does not underline or highlight a label with its paragraph mark.
        props.underline = level.run.underline;
        props.highlight = None;
        Some(Label {
            text,
            props,
            suffix: level.suffix,
        })
    }
}

fn read_level(lvl: &Element, sheet: &StyleSheet) -> Level {
    Level {
        start: lvl
            .child_val("start")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
        format: Format::read(lvl.child_val("numFmt")),
        text: lvl.child_val("lvlText").unwrap_or_default().to_string(),
        suffix: match lvl.child_val("suff") {
            Some("space") => LabelSuffix::Space,
            Some("nothing") => LabelSuffix::Nothing,
            _ => LabelSuffix::Tab,
        },
        legal: lvl.child("isLgl").is_some(),
        restart: lvl.child_val("lvlRestart").and_then(|v| v.parse().ok()),
        paragraph: lvl.child("pPr").map(paragraph_props).unwrap_or_default(),
        run: lvl
            .child("rPr")
            .map(|rpr| sheet.run_props(rpr))
            .unwrap_or_default(),
    }
}

pub(crate) fn is_symbol_font(font: Option<&str>) -> bool {
    font.is_some_and(|f| {
        let f = f.to_ascii_lowercase();
        f == "symbol" || f.starts_with("wingdings") || f == "webdings"
    })
}

/// Bullet text, with symbol-font characters mapped to Unicode: Word stores
/// them in the private use area (U+F0xx) or as plain Latin letters that only
/// look like bullets in Symbol/Wingdings.
pub(crate) fn bullet(text: &str, font: Option<&str>) -> String {
    let wingdings = font.is_some_and(|f| f.to_ascii_lowercase().starts_with("wingdings"));
    let symbolic = is_symbol_font(font);
    text.chars()
        .map(|c| {
            let code = u32::from(c);
            let low = if (0xF000..=0xF0FF).contains(&code) {
                Some(code - 0xF000)
            } else if symbolic && code < 0x100 {
                Some(code)
            } else {
                None
            };
            match (low, wingdings) {
                (None, _) => c,
                (Some(0xA7), true) => '▪',
                (Some(0xA8), true) => '◻',
                (Some(0x6E), true) => '■',
                (Some(0x6C), true) => '●',
                (Some(0x71), true) => '❑',
                (Some(0x76), true) => '❖',
                (Some(0xD8), true) => '➢',
                (Some(0xE0), true) => '➔',
                (Some(0xFC), true) => '✓',
                (Some(0xFB), true) => '✗',
                (Some(_), _) => '•',
            }
        })
        .collect()
}

/// 1 → a, 26 → z, 27 → aa (Word repeats the letter).
pub(crate) fn letters(value: i64) -> String {
    if value < 1 {
        return value.to_string();
    }
    let index = (value - 1) % 26;
    let repeat = (value - 1) / 26 + 1;
    let letter = char::from(b'a' + u8::try_from(index).unwrap_or(0));
    std::iter::repeat_n(letter, usize::try_from(repeat).unwrap_or(1).min(50)).collect()
}

pub(crate) fn roman(value: i64) -> String {
    if !(1..4000).contains(&value) {
        return value.to_string();
    }
    const TABLE: [(i64, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut rest = value;
    let mut out = String::new();
    for (amount, numeral) in TABLE {
        while rest >= amount {
            out.push_str(numeral);
            rest -= amount;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xml;

    fn numbering(levels: &str, nums: &str) -> Numbering {
        let source = format!(
            r#"<w:numbering xmlns:w="w"><w:abstractNum w:abstractNumId="1">{levels}</w:abstractNum>{nums}</w:numbering>"#
        );
        let root = xml::parse("numbering.xml", source.as_bytes()).unwrap();
        Numbering::read(Some(&root), &StyleSheet::default())
    }

    const TWO_LEVELS: &str = r#"<w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl><w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%1.%2)"/></w:lvl>"#;

    fn labels(numbering: &mut Numbering, refs: &[(&str, usize)]) -> Vec<String> {
        refs.iter()
            .map(|(num, level)| {
                let reference = NumberRef {
                    num_id: (*num).to_string(),
                    level: *level,
                };
                numbering
                    .next(&reference, &RunProps::default())
                    .map(|l| l.text)
                    .unwrap_or_default()
            })
            .collect()
    }

    #[test]
    fn levels_count_and_deeper_levels_restart() {
        let mut n = numbering(
            TWO_LEVELS,
            r#"<w:num w:numId="5"><w:abstractNumId w:val="1"/></w:num>"#,
        );
        assert_eq!(
            labels(&mut n, &[("5", 0), ("5", 1), ("5", 1), ("5", 0), ("5", 1)]),
            ["1.", "1.a)", "1.b)", "2.", "2.a)"]
        );
    }

    #[test]
    fn lists_sharing_a_definition_continue_unless_restarted() {
        let nums = r#"<w:num w:numId="5"><w:abstractNumId w:val="1"/></w:num><w:num w:numId="6"><w:abstractNumId w:val="1"/></w:num><w:num w:numId="7"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="1"/></w:lvlOverride></w:num>"#;
        let mut n = numbering(TWO_LEVELS, nums);
        assert_eq!(
            labels(&mut n, &[("5", 0), ("6", 0), ("7", 0), ("7", 0), ("9", 0)]),
            ["1.", "2.", "1.", "2.", ""]
        );
    }

    #[test]
    fn formats_render_like_word() {
        assert_eq!(letters(1), "a");
        assert_eq!(letters(28), "bb");
        assert_eq!(roman(1994), "MCMXCIV");
        assert_eq!(Format::DecimalZero.render(7), "07");
    }

    #[test]
    fn symbol_font_bullets_become_unicode() {
        assert_eq!(bullet("\u{F0B7}", Some("Symbol")), "•");
        assert_eq!(bullet("\u{F0A7}", Some("Wingdings")), "▪");
        assert_eq!(bullet("§", Some("Wingdings")), "▪");
        assert_eq!(bullet("o", Some("Courier New")), "o");
        assert_eq!(bullet("-", None), "-");
    }
}
