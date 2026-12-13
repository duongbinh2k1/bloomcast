//! EMF/WMF pictures come from untrusted templates: conversion must never
//! panic, and what it returns must be SVG. Same call and limits as
//! `metafile_svg` in `crates/typst/src/parse/media.rs`.
//! Run: `cargo +nightly fuzz run metafile_svg` in `crates/typst`.
#![no_main]

use libfuzzer_sys::fuzz_target;

const MAX_BYTES: usize = 16 * 1024 * 1024;

fuzz_target!(|bytes: &[u8]| {
    let mut options = metafile::RenderOptions::default();
    options.limits.max_input_bytes = MAX_BYTES;
    options.limits.max_svg_bytes = MAX_BYTES;
    if let Ok(rendered) = metafile::to_svg(bytes, options) {
        assert!(rendered.svg.contains("<svg"), "{}", rendered.svg);
    }
});
