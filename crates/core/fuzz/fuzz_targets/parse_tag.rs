//! The tag parser must never panic, and a canonical form must parse back to itself.
//! Run: `cargo +nightly fuzz run parse_tag` in `crates/core`.
#![no_main]

use bloomcast_core::syntax::parse_tag;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|source: &str| {
    if let Ok(tag) = parse_tag(source) {
        let canonical = tag.to_string();
        let again = parse_tag(&canonical).expect("canonical form must parse");
        assert_eq!(again.to_string(), canonical);
    }
});
