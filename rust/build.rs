//! Bakes the source revision, the target and the shipped self-tests into the
//! program.

use std::path::Path;

use ix_cli_kit::selftest::source::{embed, Layout};

fn main() -> Result<(), String> {
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default();
    let manifest = Path::new(&manifest);
    let _ = ix_cli_kit::version::build::emit_source_provenance("IX_FLOW", manifest);
    let target = std::env::var("TARGET").map_err(|error| format!("TARGET: {error}"))?;
    println!("cargo:rustc-env=IX_FLOW_TARGET={target}");
    let out = std::env::var_os("OUT_DIR").unwrap_or_default();
    embed(
        &Layout {
            list: &manifest.join("selftest-tests.txt"),
            tests: &manifest.join("tests"),
            spec: &manifest.join("../spec"),
            validation: "validation",
            anomalies: "anomalies",
        },
        Path::new(&out),
    )
}
