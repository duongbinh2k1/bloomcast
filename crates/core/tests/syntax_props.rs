//! The tag parser never panics, and canonical forms re-parse to themselves.

use bloomcast_core::syntax::parse_tag;
use proptest::prelude::*;

proptest! {
    #[test]
    fn never_panics(source in "\\PC{0,40}") {
        let _ = parse_tag(&source);
    }

    #[test]
    fn never_panics_on_tag_like_input(source in "[#/%~!@. a-z0-9|:?=<>()\\[\\]\"“”-]{0,30}") {
        let _ = parse_tag(&source);
    }

    #[test]
    fn canonical_form_is_stable(source in "[#/%~@. a-z0-9|:?=<>()\\[\\]\"-]{0,30}") {
        if let Ok(tag) = parse_tag(&source) {
            let canonical = tag.to_string();
            let again = parse_tag(&canonical).map(|t| t.to_string());
            prop_assert_eq!(again, Ok(canonical));
        }
    }
}
