//! The text a chart shows besides its axes' numbers: titles and data
//! labels.

use super::data::strings;
use super::style::{run_style, text_style};
use super::value::truthy;
use super::{Labels, Reading, Title};
use crate::xml::Element;

/// A title's text (empty when automatic) and style.
pub(super) fn title(element: &Element, host: &Reading<'_>) -> Title {
    let mut style = text_style(element.child("txPr"), host);
    let Some(tx) = element.child("tx") else {
        return Title {
            text: String::new(),
            style,
        };
    };
    let Some(rich) = tx.child("rich") else {
        // A title read from a cell.
        return Title {
            text: strings(tx, host).join(" "),
            style,
        };
    };
    let paragraph = rich.elements().find(|e| e.name == "p");
    let defaults = paragraph
        .and_then(|p| p.child("pPr"))
        .and_then(|p| p.child("defRPr"));
    style = style.with(&run_style(defaults, host));
    if let Some(first) = paragraph
        .and_then(|p| p.elements().find(|e| e.name == "r"))
        .and_then(|r| r.child("rPr"))
    {
        style = style.with(&run_style(Some(first), host));
    }
    let text = rich
        .elements()
        .filter(|e| e.name == "p")
        .map(|p| {
            p.elements()
                .filter(|e| matches!(e.name.as_str(), "r" | "fld"))
                .filter_map(|r| r.child("t"))
                .map(Element::text)
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    Title { text, style }
}

pub(super) fn labels(element: &Element, host: &Reading<'_>) -> Labels {
    let flag = |name: &str| element.child_val(name).is_some_and(truthy);
    if element.child_val("delete").is_some_and(truthy) {
        return Labels::default();
    }
    Labels {
        value: flag("showVal"),
        percent: flag("showPercent"),
        category: flag("showCatName"),
        series: flag("showSerName"),
        position: element.child_val("dLblPos").map(str::to_string),
        format: element
            .child("numFmt")
            .and_then(|f| f.attr("formatCode"))
            .map(str::to_string),
        text: text_style(element.child("txPr"), host),
    }
}
