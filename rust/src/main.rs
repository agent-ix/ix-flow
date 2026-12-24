//! The `ix-flow` executable.
#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(ix_flow::cli::main_from_env())
}
