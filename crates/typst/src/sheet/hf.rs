//! Page headers and footers: Excel's `&L`/`&C`/`&R` sections with page
//! numbers, the sheet name, file name, date and time, and font codes,
//! written as Typst content.

use super::style::Font;
use crate::markup::{pt, text_with_line_breaks};

/// The file name `&F` prints. A document converted to PDF has none of its
/// own; this is the name the LibreOffice path gives it, so both print the
/// same.
pub const FILE_NAME: &str = "document.xlsx";

/// One run of a section.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Text(String),
    Page,
    Pages,
    /// A value known when printing (see [`Fields`]).
    Field(Field),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Field {
    Sheet,
    File,
    /// The file's folder: none, for a document converted in memory.
    Path,
    Date,
    Time,
}

/// What a header's fields print.
pub struct Fields<'a> {
    pub sheet: &'a str,
    pub file: &'a str,
    /// The date and time of printing, as Excel shows them.
    pub date: &'a str,
    pub time: &'a str,
}

#[derive(Debug, Clone, PartialEq)]
struct Run {
    piece: Piece,
    font: Option<String>,
    size: f64,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
}

/// A parsed header or footer: three sections, and whether it holds a
/// picture (`&G`), which this backend cannot print.
#[derive(Debug, Clone, Default)]
pub struct HeaderFooter {
    sections: [Vec<Run>; 3],
    pub unsupported: bool,
}

impl HeaderFooter {
    pub fn parse(text: &str, base: &Font) -> Self {
        let mut out = Self::default();
        let mut section = 1; // centre when no code is given
        let mut run = Run {
            piece: Piece::Text(String::new()),
            font: base.name.clone(),
            size: base.size,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
        };
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        let flush = |out: &mut Self, run: &mut Run, section: usize| {
            if let Piece::Text(t) = &run.piece
                && !t.is_empty()
            {
                out.sections[section].push(run.clone());
            }
            run.piece = Piece::Text(String::new());
        };
        let push_char = |run: &mut Run, c: char| {
            if let Piece::Text(t) = &mut run.piece {
                t.push(c);
            }
        };
        while i < chars.len() {
            let c = chars[i];
            if c != '&' {
                push_char(&mut run, c);
                i += 1;
                continue;
            }
            let Some(&code) = chars.get(i + 1) else {
                break;
            };
            i += 2;
            match code {
                '&' => push_char(&mut run, '&'),
                'L' | 'C' | 'R' => {
                    flush(&mut out, &mut run, section);
                    section = match code {
                        'L' => 0,
                        'C' => 1,
                        _ => 2,
                    };
                }
                'P' | 'N' | 'A' | 'F' | 'Z' | 'D' | 'T' => {
                    flush(&mut out, &mut run, section);
                    let mut field = run.clone();
                    field.piece = match code {
                        'P' => Piece::Page,
                        'N' => Piece::Pages,
                        'A' => Piece::Field(Field::Sheet),
                        'F' => Piece::Field(Field::File),
                        'Z' => Piece::Field(Field::Path),
                        'D' => Piece::Field(Field::Date),
                        _ => Piece::Field(Field::Time),
                    };
                    out.sections[section].push(field);
                }
                'G' => out.unsupported = true,
                'B' => {
                    flush(&mut out, &mut run, section);
                    run.bold = !run.bold;
                }
                'I' => {
                    flush(&mut out, &mut run, section);
                    run.italic = !run.italic;
                }
                'U' | 'E' => {
                    flush(&mut out, &mut run, section);
                    run.underline = !run.underline;
                }
                'S' => {
                    flush(&mut out, &mut run, section);
                    run.strike = !run.strike;
                }
                'X' | 'Y' => {}
                'K' => {
                    // Colour: six hex digits or a theme reference; dropped.
                    i += 6.min(chars.len() - i);
                }
                '"' => {
                    flush(&mut out, &mut run, section);
                    let end = chars[i..]
                        .iter()
                        .position(|&c| c == '"')
                        .map_or(chars.len(), |p| i + p);
                    let spec: String = chars[i..end].iter().collect();
                    let (name, style) = spec.split_once(',').unwrap_or((&spec, ""));
                    if name != "-" && !name.is_empty() {
                        run.font = Some(name.to_string());
                    }
                    let style = style.to_lowercase();
                    run.bold = style.contains("bold");
                    run.italic = style.contains("italic") || style.contains("oblique");
                    i = end + 1;
                }
                d if d.is_ascii_digit() => {
                    flush(&mut out, &mut run, section);
                    let start = i - 1;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                    let digits: String = chars[start..i].iter().collect();
                    if let Ok(size) = digits.parse::<f64>()
                        && size > 0.0
                    {
                        run.size = size;
                    }
                }
                _ => {}
            }
        }
        flush(&mut out, &mut run, section);
        out
    }

    pub fn is_empty(&self) -> bool {
        self.sections.iter().all(Vec::is_empty)
    }

    /// Height of the tallest line, in points (unscaled).
    pub fn line_height(&self, base: f64) -> f64 {
        self.sections
            .iter()
            .flatten()
            .map(|r| r.size)
            .fold(base, f64::max)
            * 1.2
    }

    /// Typst content: a three-column grid aligned at `vertical`.
    pub fn markup(
        &self,
        scale: f64,
        fields: &Fields<'_>,
        font: &dyn Fn(Option<&str>) -> String,
        vertical: &str,
    ) -> String {
        let mut out = String::from("grid(columns: (1fr, auto, 1fr), column-gutter: 6pt, ");
        for (i, align) in ["left", "center", "right"].iter().enumerate() {
            out.push_str(&format!("align({align} + {vertical})["));
            for run in &self.sections[i] {
                let body = match &run.piece {
                    Piece::Text(t) => text_with_line_breaks(t),
                    Piece::Page => "#context counter(page).display()".to_string(),
                    Piece::Pages => super::layout::LAST_PAGE.to_string(),
                    Piece::Field(field) => text_with_line_breaks(match field {
                        Field::Sheet => fields.sheet,
                        Field::File => fields.file,
                        Field::Path => "",
                        Field::Date => fields.date,
                        Field::Time => fields.time,
                    }),
                };
                let mut content = format!(
                    "#text(font: {}, size: {}, weight: \"{}\", style: \"{}\")[{body}]",
                    font(run.font.as_deref()),
                    pt(run.size * scale),
                    if run.bold { "bold" } else { "regular" },
                    if run.italic { "italic" } else { "normal" },
                );
                if run.underline {
                    content = format!("#underline[{content}]");
                }
                if run.strike {
                    content = format!("#strike[{content}]");
                }
                out.push_str(&content);
            }
            out.push_str("], ");
        }
        out.push(')');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Font {
        Font {
            name: Some("Arial".into()),
            size: 10.0,
            ..Font::default()
        }
    }

    #[test]
    fn sections_fields_and_font_codes() {
        let hf = HeaderFooter::parse("&L&\"Arial,Bold\"&12Report &A&RPage &P of &N", &base());
        assert!(!hf.unsupported);
        assert_eq!(hf.sections[0].len(), 2);
        assert!(hf.sections[0][0].bold);
        assert_eq!(hf.sections[0][0].size, 12.0);
        assert_eq!(hf.sections[2].len(), 4);
        assert_eq!(hf.sections[2][1].piece, Piece::Page);
        assert_eq!(hf.sections[2][3].piece, Piece::Pages);
        let plain = HeaderFooter::parse("Confidential && internal", &base());
        assert_eq!(
            plain.sections[1][0].piece,
            Piece::Text("Confidential & internal".into())
        );
        let dated = HeaderFooter::parse("&L&F&C&D &T&R&Z&F", &base());
        assert!(!dated.unsupported);
        assert_eq!(dated.sections[0][0].piece, Piece::Field(Field::File));
        assert_eq!(dated.sections[1][0].piece, Piece::Field(Field::Date));
        assert_eq!(dated.sections[1][2].piece, Piece::Field(Field::Time));
        assert_eq!(dated.sections[2][0].piece, Piece::Field(Field::Path));
        let fields = Fields {
            sheet: "Sales",
            file: FILE_NAME,
            date: "12/22/2026",
            time: "6:00 PM",
        };
        let markup = dated.markup(1.0, &fields, &|_| "\"Arial\"".into(), "top");
        for shown in ["document.xlsx", "12/22/2026", "6:00 PM"] {
            assert!(markup.contains(shown), "{shown} in {markup}");
        }
        assert!(HeaderFooter::parse("&G", &base()).unsupported);
        assert!(HeaderFooter::parse("", &base()).is_empty());
    }
}
