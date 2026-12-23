//! The preset shapes of ECMA-376 Part 1 (`presetShapeDefinitions.xml`,
//! © Ecma International), kept compact and deflated in
//! `data/preset-shapes.bin` (made by `data/compact_presets.py`) and read
//! once, on first use.

use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

use super::{Definition, PathDef, compact_guides};

static DATA: &[u8] = include_bytes!("../../../data/preset-shapes.bin");

fn all() -> &'static HashMap<String, Definition> {
    static PRESETS: OnceLock<HashMap<String, Definition>> = OnceLock::new();
    PRESETS.get_or_init(|| {
        let mut text = String::new();
        // Built into the binary: it reads, or the build is broken.
        if flate2::read::DeflateDecoder::new(DATA)
            .read_to_string(&mut text)
            .is_err()
        {
            return HashMap::new();
        }
        text.lines().filter_map(definition).collect()
    })
}

/// `name, av, gd, rect, paths…` (see `data/compact_presets.py`).
fn definition(line: &str) -> Option<(String, Definition)> {
    let mut fields = line.split('\t');
    let name = fields.next()?.to_string();
    let av = compact_guides(fields.next()?);
    let gd = compact_guides(fields.next()?);
    let text = fields
        .next()?
        .split(',')
        .map(str::to_string)
        .collect::<Vec<_>>();
    let text = <[String; 4]>::try_from(text).ok();
    let paths = fields.map(PathDef::compact).collect::<Option<Vec<_>>>()?;
    Some((
        name,
        Definition {
            av,
            gd,
            text,
            paths,
        },
    ))
}

pub(super) fn get(name: &str) -> Option<&'static Definition> {
    all().get(name)
}

#[cfg(test)]
pub(super) fn names() -> Vec<&'static str> {
    all().keys().map(String::as_str).collect()
}
