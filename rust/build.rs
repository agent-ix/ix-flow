//! Bakes the source revision into the program.

fn main() {
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default();
    let _ = ix_cli_kit::version::build::emit_source_provenance(
        "IX_FLOW",
        std::path::Path::new(&manifest),
    );
}
