//! A small, forgiving HTML reader for rich-text values
//! (`docs/en/guide/templates.md` §7). It understands a fixed subset (`p`,
//! `br`, `b`/`strong`, `i`/`em`, `u`, `s`, `a`, `ul`/`ol`/`li`, `h1`–`h3`,
//! basic `table`); any other tag is dropped and its text kept. It never
//! fails: broken markup yields the best reading it can.

use super::model::{Block, Inline, Para, ParaKind, Style, Table};

/// Deepest list nesting kept; deeper items stay at this level.
const MAX_LIST_LEVEL: usize = 8;

/// Elements whose content is not text to show.
const SKIPPED: &[&str] = &["script", "style", "head", "title", "template"];

/// Reads `html` into paragraphs and tables.
pub(crate) fn parse(html: &str) -> Vec<Block> {
    let mut reader = Reader::default();
    for token in Tokens::new(html) {
        match token {
            Token::Text(text) => reader.text(&text),
            Token::Start { name, href } => reader.start(&name, href),
            Token::End(name) => reader.end(&name),
        }
    }
    reader.finish()
}

#[derive(Debug, PartialEq)]
enum Token {
    Text(String),
    Start { name: String, href: Option<String> },
    End(String),
}

struct Tokens<'a> {
    rest: &'a str,
    /// Inside `<script>` and the like: skip to this end tag.
    skip_to: Option<String>,
}

impl<'a> Tokens<'a> {
    fn new(html: &'a str) -> Self {
        Self {
            rest: html,
            skip_to: None,
        }
    }

    /// `<…>` at the start of `rest`, if it is markup (not a lone `<`).
    fn markup(&mut self) -> Option<Option<Token>> {
        let rest = self.rest;
        if let Some(after) = rest.strip_prefix("<!--") {
            let end = after.find("-->").map_or(after.len(), |i| i + 3);
            self.rest = &after[end..];
            return Some(None);
        }
        let second = rest[1..].chars().next()?;
        if !(second.is_ascii_alphabetic() || second == '/' || second == '!' || second == '?') {
            return None;
        }
        let end = tag_end(rest)?;
        let inner = &rest[1..end];
        self.rest = &rest[end + 1..];
        if second == '!' || second == '?' {
            return Some(None); // doctype, processing instruction
        }
        if let Some(name) = inner.strip_prefix('/') {
            return Some(Some(Token::End(tag_name(name))));
        }
        let name = tag_name(inner);
        if SKIPPED.contains(&name.as_str()) && !inner.trim_end().ends_with('/') {
            self.skip_to = Some(name);
            return Some(None);
        }
        let href = (name == "a").then(|| attribute(inner, "href")).flatten();
        Some(Some(Token::Start { name, href }))
    }
}

impl Iterator for Tokens<'_> {
    type Item = Token;

    fn next(&mut self) -> Option<Token> {
        loop {
            if let Some(name) = self.skip_to.take() {
                let closing = format!("</{name}");
                let at = find_ignore_case(self.rest, &closing).unwrap_or(self.rest.len());
                self.rest = &self.rest[at..];
                let end = self.rest.find('>').map_or(self.rest.len(), |i| i + 1);
                self.rest = &self.rest[end..];
                continue;
            }
            if self.rest.is_empty() {
                return None;
            }
            if self.rest.starts_with('<') {
                match self.markup() {
                    Some(Some(token)) => return Some(token),
                    Some(None) => continue,
                    None => {}
                }
            }
            // Text up to the next `<` that starts markup (a lone `<` is text).
            let mut end = self.rest.len();
            let mut from = usize::from(self.rest.starts_with('<'));
            while let Some(i) = self.rest[from..].find('<') {
                let at = from + i;
                let next = self.rest[at + 1..].chars().next();
                if next.is_some_and(|c| c.is_ascii_alphabetic() || "/!?".contains(c)) {
                    end = at;
                    break;
                }
                from = at + 1;
            }
            let text = &self.rest[..end];
            self.rest = &self.rest[end..];
            return Some(Token::Text(decode_entities(text)));
        }
    }
}

/// Index of the `>` ending the tag at the start of `s`, skipping quoted values.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in s.char_indices().skip(1) {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some(i),
            (None, _) => {}
        }
    }
    None
}

fn tag_name(inner: &str) -> String {
    inner
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

/// The decoded value of attribute `wanted` in a start tag's inside.
fn attribute(inner: &str, wanted: &str) -> Option<String> {
    let mut rest = inner.trim_start_matches(|c: char| c.is_ascii_alphanumeric());
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() {
            return None;
        }
        let name_len = rest
            .find(|c: char| c.is_whitespace() || c == '=' || c == '/')
            .unwrap_or(rest.len());
        let name = rest[..name_len].to_ascii_lowercase();
        rest = rest[name_len..].trim_start();
        let value = match rest.strip_prefix('=') {
            Some(after) => {
                let after = after.trim_start();
                let (value, remaining) = match after.chars().next() {
                    Some(q @ ('"' | '\'')) => {
                        let body = &after[1..];
                        let end = body.find(q).unwrap_or(body.len());
                        (&body[..end], body.get(end + 1..).unwrap_or(""))
                    }
                    _ => {
                        let end = after.find(char::is_whitespace).unwrap_or(after.len());
                        (&after[..end], &after[end..])
                    }
                };
                rest = remaining;
                value
            }
            None => "",
        };
        if name == wanted {
            return Some(decode_entities(value));
        }
    }
}

fn find_ignore_case(haystack: &str, needle: &str) -> Option<usize> {
    let lower = haystack.to_ascii_lowercase();
    lower.find(&needle.to_ascii_lowercase())
}

/// Named entities beyond these are left as written.
fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest[1..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '#'))
            .map_or(rest.len(), |i| i + 1);
        let name = &rest[1..end];
        let decoded = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            _ => name.strip_prefix('#').and_then(|n| {
                let code = match n.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => n.parse().ok(),
                };
                code.and_then(char::from_u32)
            }),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                let consumed = if rest[end..].starts_with(';') {
                    end + 1
                } else {
                    end
                };
                rest = &rest[consumed..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Where finished paragraphs go: the document, or a table cell.
#[derive(Default)]
struct Reader {
    blocks: Vec<Block>,
    para: Option<Para>,
    /// Open inline formatting elements, innermost last.
    styles: Vec<(String, Style)>,
    /// Open lists: ordered?, items so far.
    lists: Vec<(bool, usize)>,
    table: Option<Table>,
    /// Tables opened inside a table cell: read as paragraphs of that cell.
    nested_tables: usize,
}

impl Reader {
    fn style(&self) -> Style {
        self.styles
            .last()
            .map(|(_, s)| s.clone())
            .unwrap_or_default()
    }

    fn text(&mut self, text: &str) {
        let style = self.style();
        let para = self.para.get_or_insert_with(Para::default);
        let mut collapsed = String::with_capacity(text.len());
        let mut space = ends_with_space(para);
        for c in text.chars() {
            if c.is_whitespace() && c != '\u{a0}' {
                if !space {
                    collapsed.push(' ');
                    space = true;
                }
            } else {
                collapsed.push(c);
                space = false;
            }
        }
        if collapsed.is_empty() {
            return;
        }
        match para.inlines.last_mut() {
            Some(Inline::Text(last, s)) if *s == style => last.push_str(&collapsed),
            _ => para.inlines.push(Inline::Text(collapsed, style)),
        }
    }

    fn start(&mut self, name: &str, href: Option<String>) {
        let mut style = self.style();
        match name {
            "b" | "strong" => style.bold = true,
            "i" | "em" => style.italic = true,
            "u" | "ins" => style.underline = true,
            "s" | "strike" | "del" => style.strike = true,
            "a" => style.link = href.and_then(|h| safe_link(&h)),
            "br" => {
                self.para
                    .get_or_insert_with(Para::default)
                    .inlines
                    .push(Inline::Break);
                return;
            }
            "p" | "div" | "blockquote" | "hr" | "h4" | "h5" | "h6" | "pre" | "section"
            | "article" | "header" | "footer" => {
                self.end_paragraph();
                return;
            }
            "h1" | "h2" | "h3" => {
                self.end_paragraph();
                let level = name.as_bytes()[1] - b'0';
                self.para = Some(Para {
                    kind: ParaKind::Heading(level),
                    inlines: Vec::new(),
                });
                return;
            }
            "ul" | "ol" => {
                self.end_paragraph();
                self.lists.push((name == "ol", 0));
                return;
            }
            "li" => {
                self.end_paragraph();
                if self.lists.is_empty() {
                    self.lists.push((false, 0)); // a stray item: a bullet
                }
                let level = (self.lists.len() - 1).min(MAX_LIST_LEVEL);
                let Some((ordered, count)) = self.lists.last_mut() else {
                    return;
                };
                *count += 1;
                self.para = Some(Para {
                    kind: ParaKind::Item {
                        ordered: *ordered,
                        number: *count,
                        level,
                    },
                    inlines: Vec::new(),
                });
                return;
            }
            "table" => {
                self.end_paragraph();
                if self.table.is_some() {
                    self.nested_tables += 1;
                } else {
                    self.table = Some(Table::default());
                }
                return;
            }
            "tr" => {
                self.end_paragraph();
                if self.nested_tables == 0
                    && let Some(table) = &mut self.table
                {
                    table.rows.push(Vec::new());
                }
                return;
            }
            "td" | "th" => {
                self.end_paragraph();
                if self.nested_tables == 0
                    && let Some(table) = &mut self.table
                {
                    if table.rows.is_empty() {
                        table.rows.push(Vec::new());
                    }
                    if let Some(row) = table.rows.last_mut() {
                        row.push(Vec::new());
                    }
                }
                if name == "th" {
                    style.bold = true;
                } else {
                    return;
                }
            }
            _ => return, // unknown: dropped, its text kept
        }
        self.styles.push((name.to_string(), style));
    }

    fn end(&mut self, name: &str) {
        match name {
            "p" | "div" | "blockquote" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "pre" | "li"
            | "td" | "section" | "article" | "header" | "footer" => self.end_paragraph(),
            "th" => {
                self.end_paragraph();
                self.pop_style(name);
            }
            "ul" | "ol" => {
                self.end_paragraph();
                self.lists.pop();
            }
            "tr" => self.end_paragraph(),
            "table" => {
                self.end_paragraph();
                if self.nested_tables > 0 {
                    self.nested_tables -= 1;
                } else if let Some(table) = self.table.take()
                    && table.rows.iter().any(|r| !r.is_empty())
                {
                    self.blocks.push(Block::Table(table));
                }
            }
            _ => self.pop_style(name),
        }
    }

    /// Closes the innermost open `name` and anything opened inside it.
    fn pop_style(&mut self, name: &str) {
        if let Some(at) = self.styles.iter().rposition(|(n, _)| n == name) {
            self.styles.truncate(at);
        }
    }

    fn end_paragraph(&mut self) {
        let Some(mut para) = self.para.take() else {
            return;
        };
        trim(&mut para);
        let is_item = matches!(para.kind, ParaKind::Item { .. });
        if para.inlines.is_empty() && !is_item {
            return;
        }
        match &mut self.table {
            Some(table) => {
                if table.rows.is_empty() {
                    table.rows.push(Vec::new());
                }
                let Some(row) = table.rows.last_mut() else {
                    return;
                };
                if row.is_empty() {
                    row.push(Vec::new());
                }
                if let Some(cell) = row.last_mut() {
                    cell.push(para);
                }
            }
            None => self.blocks.push(Block::Para(para)),
        }
    }

    fn finish(mut self) -> Vec<Block> {
        self.end_paragraph();
        if let Some(table) = self.table.take()
            && table.rows.iter().any(|r| !r.is_empty())
        {
            self.blocks.push(Block::Table(table));
        }
        self.blocks
    }
}

fn ends_with_space(para: &Para) -> bool {
    match para.inlines.last() {
        None | Some(Inline::Break) => true,
        Some(Inline::Text(text, _)) => text.ends_with(' '),
    }
}

/// Drops spaces at the start and end of a paragraph and around breaks.
fn trim(para: &mut Para) {
    let inlines = std::mem::take(&mut para.inlines);
    let count = inlines.len();
    let mut kept = Vec::with_capacity(count);
    for (i, inline) in inlines.into_iter().enumerate() {
        match inline {
            Inline::Text(text, style) => {
                let before_break = i + 1 == count;
                let text = if before_break {
                    text.trim_end_matches(' ').to_string()
                } else {
                    text
                };
                if !text.is_empty() {
                    kept.push(Inline::Text(text, style));
                }
            }
            Inline::Break => {
                if let Some(Inline::Text(text, _)) = kept.last_mut() {
                    let trimmed = text.trim_end_matches(' ').len();
                    text.truncate(trimmed);
                }
                kept.push(Inline::Break);
            }
        }
    }
    kept.retain(|i| !matches!(i, Inline::Text(t, _) if t.is_empty()));
    para.inlines = kept;
}

/// A link target kept only for web and mail addresses: no `javascript:`,
/// `file:` or relative paths in a generated document.
fn safe_link(href: &str) -> Option<String> {
    let href: String = href.chars().filter(|c| !c.is_control()).collect();
    let href = href.trim();
    let lower = href.to_ascii_lowercase();
    let allowed = ["http://", "https://", "mailto:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme) && lower.len() > scheme.len());
    (allowed && href.len() <= 2048).then(|| href.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str, style: Style) -> Inline {
        Inline::Text(t.into(), style)
    }

    fn plain(t: &str) -> Inline {
        text(t, Style::default())
    }

    fn bold() -> Style {
        Style {
            bold: true,
            ..Style::default()
        }
    }

    fn para(inlines: Vec<Inline>) -> Block {
        Block::Para(Para {
            kind: ParaKind::Body,
            inlines,
        })
    }

    #[test]
    fn text_without_markup_is_one_paragraph_with_spaces_collapsed() {
        assert_eq!(
            parse("  Hello \n   world  "),
            vec![para(vec![plain("Hello world")])]
        );
    }

    #[test]
    fn inline_formatting_nests_and_closes() {
        let blocks = parse("a <b>b <i>c</i></b> d");
        let italic_bold = Style {
            bold: true,
            italic: true,
            ..Style::default()
        };
        assert_eq!(
            blocks,
            vec![para(vec![
                plain("a "),
                text("b ", bold()),
                text("c", italic_bold),
                plain(" d"),
            ])]
        );
    }

    #[test]
    fn paragraphs_breaks_and_headings() {
        let blocks = parse("<h2>Title</h2><p>one<br>two</p><p></p><div>three</div>");
        assert_eq!(
            blocks,
            vec![
                Block::Para(Para {
                    kind: ParaKind::Heading(2),
                    inlines: vec![plain("Title")],
                }),
                para(vec![plain("one"), Inline::Break, plain("two")]),
                para(vec![plain("three")]),
            ]
        );
    }

    #[test]
    fn nested_lists_number_their_items() {
        let blocks = parse("<ol><li>a</li><li>b<ul><li>c</li></ul></li></ol>");
        let kinds: Vec<ParaKind> = blocks
            .iter()
            .map(|b| match b {
                Block::Para(p) => p.kind,
                Block::Table(_) => panic!("no table here"),
            })
            .collect();
        assert_eq!(
            kinds,
            vec![
                ParaKind::Item {
                    ordered: true,
                    number: 1,
                    level: 0
                },
                ParaKind::Item {
                    ordered: true,
                    number: 2,
                    level: 0
                },
                ParaKind::Item {
                    ordered: false,
                    number: 1,
                    level: 1
                },
            ]
        );
    }

    #[test]
    fn tables_keep_rows_and_cells_and_header_cells_are_bold() {
        let blocks = parse("<table><tr><th>A</th><th>B</th></tr><tr><td>1</td></tr></table>");
        let Block::Table(table) = &blocks[0] else {
            panic!("expected a table: {blocks:?}");
        };
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0].len(), 2);
        assert_eq!(table.rows[0][0][0].inlines, vec![text("A", bold())]);
        assert_eq!(table.rows[1][0][0].inlines, vec![plain("1")]);
    }

    #[test]
    fn unknown_tags_scripts_and_comments_are_dropped() {
        assert_eq!(
            parse(r#"<span class="x">a</span><script>alert(1)</script><!-- c -->b<img src=x>"#),
            vec![para(vec![plain("ab")])]
        );
    }

    #[test]
    fn entities_and_lone_angle_brackets_are_text() {
        assert_eq!(
            parse("1 < 2 &amp;&amp; 3 &gt; 2 &#8364;&#x20AC; &copy;"),
            vec![para(vec![plain("1 < 2 && 3 > 2 €€ &copy;")])]
        );
    }

    #[test]
    fn only_web_and_mail_links_are_kept() {
        let link = |html: &str| match &parse(html)[0] {
            Block::Para(p) => match &p.inlines[0] {
                Inline::Text(_, style) => style.link.clone(),
                Inline::Break => None,
            },
            Block::Table(_) => None,
        };
        assert_eq!(
            link(r#"<a href="https://example.com/?a=1&amp;b=2">x</a>"#),
            Some("https://example.com/?a=1&b=2".into())
        );
        assert_eq!(
            link("<a href='mailto:a@example.com'>x</a>"),
            Some("mailto:a@example.com".into())
        );
        assert_eq!(link(r#"<a href="javascript:alert(1)">x</a>"#), None);
        assert_eq!(link(r#"<a href="file:///etc/passwd">x</a>"#), None);
        assert_eq!(link(r#"<a href="/relative">x</a>"#), None);
    }

    #[test]
    fn broken_markup_still_reads() {
        assert_eq!(
            parse("<b>open <i>never closed</p>tail"),
            vec![
                para(vec![
                    text("open ", bold()),
                    text(
                        "never closed",
                        Style {
                            bold: true,
                            italic: true,
                            ..Style::default()
                        }
                    ),
                ]),
                para(vec![text(
                    "tail",
                    Style {
                        bold: true,
                        italic: true,
                        ..Style::default()
                    }
                )]),
            ]
        );
        assert!(parse("<").iter().all(|b| matches!(b, Block::Para(_))));
        assert_eq!(parse(""), vec![]);
    }
}
