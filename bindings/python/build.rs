fn main() {
    // Lets `cargo build`/`cargo test` link the extension module on macOS,
    // where Python's symbols are only resolved when it is imported.
    pyo3_build_config::add_extension_module_link_args();
}
