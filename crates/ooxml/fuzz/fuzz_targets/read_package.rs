//! Any input must either be rejected with an error or read and written back
//! without panicking. Run: `cargo +nightly fuzz run read_package` in `crates/ooxml`.
#![no_main]

use bloomcast_ooxml::{Limits, Package};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(package) = Package::read(data, &Limits::default()) {
        let _ = package.content_types();
        let _ = package.main_document();
        let _ = package.write();
    }
});
