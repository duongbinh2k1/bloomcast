//! Block structure of a part: every `#each`/`#if`/`#unless` closed by the
//! matching tag, `else` only where it belongs, nesting within the safety limit.

use super::ParsedTag;
use super::ast::{BlockKind, Tag};
use crate::{Diagnostic, Location};

/// Maximum block nesting depth (`docs/03-architecture.md` §Safety limits).
pub const MAX_BLOCK_DEPTH: usize = 32;

struct Open<'a> {
    kind: BlockKind,
    tag: &'a ParsedTag,
    seen_else: bool,
}

pub(super) fn check(tags: &[ParsedTag], open: &str, close: &str) -> Vec<Diagnostic> {
    let mut stack: Vec<Open> = Vec::new();
    let mut overflow = 0usize;
    let mut out = Vec::new();
    let diag = |code, message: String, location: &Location| Diagnostic {
        code,
        message,
        location: location.clone(),
    };
    for parsed in tags {
        let location = &parsed.location;
        match &parsed.tag {
            Tag::Each { .. } | Tag::If { .. } | Tag::Unless { .. } => {
                let kind = match parsed.tag {
                    Tag::Each { .. } => BlockKind::Each,
                    Tag::If { .. } => BlockKind::If,
                    _ => BlockKind::Unless,
                };
                if stack.len() >= MAX_BLOCK_DEPTH {
                    if overflow == 0 {
                        out.push(diag(
                            "E007",
                            format!(
                                "Blocks are nested deeper than {MAX_BLOCK_DEPTH} levels at {}",
                                parsed.text
                            ),
                            location,
                        ));
                    }
                    overflow += 1;
                } else {
                    stack.push(Open {
                        kind,
                        tag: parsed,
                        seen_else: false,
                    });
                }
            }
            Tag::Close(kind) => {
                if overflow > 0 {
                    overflow -= 1;
                    continue;
                }
                match stack.last() {
                    Some(top) if top.kind == *kind => {
                        stack.pop();
                    }
                    Some(top) => out.push(diag(
                        "E003",
                        format!(
                            "{} closes {}; expected {open}/{}{close}",
                            parsed.text,
                            top.tag.text,
                            top.kind.name()
                        ),
                        location,
                    )),
                    None => out.push(diag(
                        "E003",
                        format!(
                            "{} has no matching {open}#{}{close}",
                            parsed.text,
                            kind.name()
                        ),
                        location,
                    )),
                }
            }
            Tag::Else | Tag::ElseIf(_) => {
                let is_else_if = matches!(parsed.tag, Tag::ElseIf(_));
                let message = match stack.last_mut() {
                    None if overflow == 0 => Some(format!("{} is outside any block", parsed.text)),
                    None => None,
                    Some(top) if top.seen_else => Some(format!(
                        "{} comes after {open}else{close} in {}",
                        parsed.text, top.tag.text
                    )),
                    Some(top) if is_else_if && top.kind == BlockKind::Each => Some(format!(
                        "{} is not allowed in {}; only {open}else{close} is (shown for an empty list)",
                        parsed.text, top.tag.text
                    )),
                    Some(top) => {
                        top.seen_else = !is_else_if;
                        None
                    }
                };
                out.extend(message.map(|m| diag("E001", m, location)));
            }
            Tag::Output { .. }
            | Tag::Image { .. }
            | Tag::RichText(_)
            | Tag::PageBreak
            | Tag::Partial(_)
            | Tag::Comment => {}
        }
    }
    for unclosed in stack {
        out.push(diag(
            "E002",
            format!(
                "Block {} is not closed (expected {open}/{}{close})",
                unclosed.tag.text,
                unclosed.kind.name()
            ),
            &unclosed.tag.location,
        ));
    }
    out
}
