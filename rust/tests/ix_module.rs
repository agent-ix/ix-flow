//! The `ix flow` module: its manifest, its packaging and its release.

mod common;

use std::process::{Command, Output};

use common::repo;
use ix_module::manifest::{DispatchMode, ModuleManifest};
use ix_trace_rs::trace;

const MANIFEST: &str = include_str!("../../module/ix-module.toml");
const WORKFLOW: &str = include_str!("../../.github/workflows/release.yml");

#[trace("FR-024-AC-1")]
#[test]
fn the_manifest_claims_flow_and_passes_everything_through() {
    let manifest = ModuleManifest::parse(MANIFEST).expect("module manifest");
    assert_eq!(manifest.id.to_string(), "agent-ix/flow");
    let [command] = manifest.commands.as_slice() else {
        panic!("one command");
    };
    let [route] = command.routes.as_slice() else {
        panic!("one route");
    };
    assert_eq!(command.root, "flow");
    assert!(route.path.is_empty());
    assert_eq!(route.executable.entrypoint, "bin/ix-flow");
    assert_eq!(route.executable.mode, DispatchMode::Passthrough);
    let platforms: Vec<_> = manifest
        .compatibility
        .platforms
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        platforms,
        ["linux/x86_64", "linux/aarch64", "macos/aarch64"]
    );
}

/// `make module-package` with `arguments`.
fn module_package(arguments: &[&str]) -> Output {
    Command::new("make")
        .current_dir(repo())
        .env_remove("MAKEFLAGS")
        .args(["--no-print-directory", "module-package"])
        .args(["CARGO=cargo", "MODULE_TOOLS=tools", "MODULE_OUT=out"])
        .args(arguments)
        .output()
        .expect("make")
}

#[trace("FR-024-AC-2")]
#[test]
fn module_package_packages_each_platform_with_the_pinned_tool() {
    let printed = module_package(&["--dry-run", "VERSION=1.2.3"]);
    assert!(printed.status.success());
    let printed = String::from_utf8(printed.stdout).expect("utf-8");
    let revision = printed
        .split_once(" --rev ")
        .and_then(|(_, rest)| rest.split(' ').next())
        .expect("a pinned tool");
    assert!(
        revision.len() == 40 && revision.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "{revision} is not a full commit"
    );
    let (_, package) = printed
        .split_once("tools/bin/ix-module-release package ")
        .expect("the package command");
    let arguments: Vec<_> = package
        .split_whitespace()
        .filter(|word| *word != "\\")
        .collect();
    let expected = [
        "--version",
        "\"1.2.3\"",
        "--module",
        "module",
        "--out",
        "out",
        "linux/x86_64=native/linux-x64/ix-flow",
        "linux/aarch64=native/linux-arm64/ix-flow",
        "macos/aarch64=native/darwin-arm64/ix-flow",
    ];
    assert_eq!(arguments, expected);
}

#[trace("FR-024-AC-2")]
#[test]
fn module_package_stops_without_a_version() {
    let refused = module_package(&["VERSION="]);
    assert!(!refused.status.success());
    let said = String::from_utf8_lossy(&refused.stdout);
    assert!(said.contains("name the version"), "{said}");
    assert!(!said.contains("ix-module-release"), "{said}");
}

/// The text of one job of the release workflow.
fn job(name: &str) -> &'static str {
    let (_, job) = WORKFLOW
        .split_once(&format!("\n  {name}:\n"))
        .expect("the job");
    // A job ends at the first empty line that no deeper line follows.
    let end = job
        .match_indices("\n\n  ")
        .find(|(at, found)| !job[at + found.len()..].starts_with(' '))
        .map_or(job.len(), |(at, _)| at);
    &job[..end]
}

#[trace("FR-024-AC-3")]
#[test]
fn one_release_ships_npm_the_programs_and_the_module() {
    let (_, rest) = WORKFLOW.split_once("\non:\n").expect("triggers");
    let (triggers, _) = rest.split_once("\npermissions:\n").expect("permissions");
    let started_by: Vec<_> = triggers
        .lines()
        .filter(|line| line.starts_with("  ") && !line[2..].starts_with(' '))
        .collect();
    assert_eq!(started_by, ["  workflow_dispatch:"]);
    assert!(triggers.contains("\n        default: internal\n"));

    let mut native = job("native");
    for step in [
        "test \"$REF\" = \"refs/tags/v$version\" ||",
        "cargo run --release --locked --example platforms",
        "make module-package VERSION=\"$VERSION\" MODULE_OUT=release",
        "sha256sum -- *.tar.gz *.tar *.md ix-index.json ix-flow-selftest-record-*.json > SHA256SUMS.txt",
        "actions/upload-artifact@",
    ] {
        let (_, after) = native
            .split_once(step)
            .unwrap_or_else(|| panic!("`{step}` is missing or out of order"));
        native = after;
    }
    assert!(job("ci").contains("needs: native\n"));
    let github = job("github-release");
    assert!(github.contains("needs: [native, ci]\n"));
    assert!(github.contains("if: inputs.registry == 'npmjs'\n"));
}

#[trace("FR-025-AC-6")]
#[test]
fn a_release_ships_and_tries_the_self_test_runners() {
    let native = job("native");
    let (_, archives) = native
        .split_once("for target in x86_64-unknown-linux-musl aarch64-unknown-linux-musl; do")
        .expect("both Linux targets");
    for step in [
        "\"release/ix-flow-selftest-runner-v$VERSION-$target.tar.gz\" -C \"selftest-runner/$target\" selftest",
        "native/linux-x64/ix-flow selftest --run",
        "--kit \"release/ix-flow-evidence-kit-v$VERSION-$target.md\"",
    ] {
        assert!(archives.contains(step), "`{step}` is missing");
    }
    let url = ix_flow::selftest::SELF_TEST.runner_url;
    let version = ix_flow::selftest::SELF_TEST.version;
    let file = format!("/v{version}/ix-flow-selftest-runner-v{version}-");
    assert!(url.contains(&file) && url.ends_with(".tar.gz"), "{url}");
}
