//! The self-tests that a release ships, and its tool evidence kit.

use ix_cli_kit::evidence_kit::Tool;
use ix_cli_kit::selftest::SelfTest;

include!(concat!(env!("OUT_DIR"), "/selftest.rs"));

const PROGRAM_VARIABLE: &str = "IX_FLOW_SELFTEST_BINARY";

/// What this release ships for its self-test.
pub const SELF_TEST: SelfTest<'static> = SelfTest {
    tool: Tool {
        name: "ix-flow",
        program: "ix-flow",
        program_variable: PROGRAM_VARIABLE,
        guide_url: concat!(
            "https://github.com/agent-ix/ix-flow/blob/v",
            env!("CARGO_PKG_VERSION"),
            "/docs/how-to-run-ix-flow-self-tests.md"
        ),
        defect_note: "The records below are the known defects that ix-flow keeps in its \
                      specification. They are not a list of every open defect.",
        limits: &[
            "The tests run on Linux x86_64 and aarch64 only.",
            "The fault checks need `/bin/sh`, `cat`, `chmod`, `head` and `rm` on the machine.",
            "Nothing here runs a rule that a workflow brings along as its own script, or an \
             outside program that decides about a step.",
            "The event log and its digests carry no signature. Whoever changes a run and works \
             out every hash again is not found.",
        ],
    },
    version: env!("CARGO_PKG_VERSION"),
    target: env!("IX_FLOW_TARGET"),
    runner_url: concat!(
        "https://github.com/agent-ix/ix-flow/releases/download/v",
        env!("CARGO_PKG_VERSION"),
        "/ix-flow-selftest-runner-v",
        env!("CARGO_PKG_VERSION"),
        "-",
        env!("IX_FLOW_TARGET"),
        ".tar.gz"
    ),
    cases: SELFTEST_CASES,
    functions: include_str!("../selftest-kit.json"),
    statements: SELFTEST_STATEMENTS,
    validation: SELFTEST_VALIDATION,
    anomalies: SELFTEST_ANOMALIES,
};
