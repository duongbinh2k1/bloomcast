//! Run normalization must never panic on arbitrary XML, and span ranges must stay in bounds.
//! Run: `cargo +nightly fuzz run normalize_part` in `crates/core`.
#![no_main]

use bloomcast_core::normalize::{Delimiters, normalize_part};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|xml: &[u8]| {
    if let Ok(part) = normalize_part("fuzz.xml", xml, &Delimiters::default()) {
        for span in &part.spans {
            assert!(span.range.end <= part.xml.len());
        }
    }
});
