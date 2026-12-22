//! A series' data: texts and numbers from the host's cells or the part's
//! caches.

use super::Reading;
use crate::xml::Element;

/// Texts of a `c:tx`/`c:cat` reference or literal: the host's cells when
/// it has them, else the cache.
pub(super) fn strings(container: &Element, host: &Reading<'_>) -> Vec<String> {
    let Some(source) = container.elements().find(|e| {
        matches!(
            e.name.as_str(),
            "strRef" | "numRef" | "strLit" | "numLit" | "multiLvlStrRef"
        )
    }) else {
        return Vec::new();
    };
    if let (Some(formula), Some(cells)) = (source.child("f"), host.cells)
        && let Some(found) = cells(&formula.text())
    {
        return found.into_iter().map(|c| c.text).collect();
    }
    let cache = source
        .elements()
        .find(|e| {
            matches!(
                e.name.as_str(),
                "strCache" | "numCache" | "multiLvlStrCache"
            )
        })
        .unwrap_or(source);
    // Multi-level categories: the innermost level.
    let cache = cache.child("lvl").unwrap_or(cache);
    let format = cache.child("formatCode").map(|f| f.text());
    points(cache)
        .into_iter()
        .map(|p| p.map_or_else(String::new, |v| show_category(&v, format.as_deref())))
        .collect()
}

/// A date or number category in its format; text as it is.
fn show_category(value: &str, format: Option<&str>) -> String {
    match (value.parse::<f64>(), format) {
        (Ok(n), Some(code)) if code != "General" => crate::sheet::numfmt::number(n, code, false)
            .map(|s| s.text)
            .unwrap_or_else(|_| value.to_string()),
        _ => value.to_string(),
    }
}

/// Values of a `c:val` and their format code.
pub(super) fn numbers(container: &Element, host: &Reading<'_>) -> (Vec<Option<f64>>, String) {
    let Some(source) = container
        .elements()
        .find(|e| matches!(e.name.as_str(), "numRef" | "numLit"))
    else {
        return (Vec::new(), "General".to_string());
    };
    let cache = source.child("numCache").unwrap_or(source);
    let format = cache
        .child("formatCode")
        .map(|f| f.text())
        .filter(|f| !f.is_empty())
        .unwrap_or_else(|| "General".to_string());
    if let (Some(formula), Some(cells)) = (source.child("f"), host.cells)
        && let Some(found) = cells(&formula.text())
    {
        let values = found.into_iter().map(|c| c.number).collect();
        return (values, format);
    }
    let values = points(cache)
        .into_iter()
        .map(|p| {
            p.and_then(|v| v.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite())
        })
        .collect();
    (values, format)
}

/// A cache's points by index (`c:ptCount` long), gaps as `None`.
fn points(cache: &Element) -> Vec<Option<String>> {
    let declared = cache
        .child_val("ptCount")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let found: Vec<(usize, String)> = cache
        .elements()
        .filter(|e| e.name == "pt")
        .filter_map(|p| Some((p.attr("idx")?.parse().ok()?, p.child("v")?.text())))
        .collect();
    let count = found
        .iter()
        .map(|(i, _)| i + 1)
        .max()
        .unwrap_or(0)
        .max(declared)
        .min(MAX_POINTS);
    let mut out = vec![None; count];
    for (i, v) in found {
        if i < count {
            out[i] = Some(v);
        }
    }
    out
}

/// Points kept per series: more is not a chart a page can show.
const MAX_POINTS: usize = 10_000;
