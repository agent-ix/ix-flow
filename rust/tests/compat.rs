//! Against runs and envelopes recorded from the TypeScript runner 0.3.5.

mod common;

use std::fs;
use std::path::PathBuf;

use common::{cli, copy_tree, repo};
use ix_flow::instance::Instance;
use ix_trace_rs::trace;

fn fixtures() -> PathBuf {
    repo().join("rust/tests/fixtures/ts-0.3.5")
}

fn recorded(name: &str) -> String {
    fs::read_to_string(fixtures().join(name)).expect("fixture")
}

#[trace("FR-023-AC-1", "FR-023-AC-2", "FR-018-AC-1", "FR-013-AC-2")]
#[test]
fn read_commands_print_what_the_typescript_runner_printed() {
    let dir = fixtures();
    for command in ["status", "history", "verify", "progress"] {
        let before = recorded("state/instances/ts-run.json");
        let run = cli(&dir, &[command, "ts-run", "--state-dir", "state", "--json"]);
        assert_eq!(run.code, 0, "{command}: {}", run.err);
        // The recorded paths are relative to the directory of the recording.
        assert_eq!(run.out, recorded(&format!("{command}.json")), "{command}");
        assert_eq!(recorded("state/instances/ts-run.json"), before);
    }
}

#[trace("FR-023-AC-1")]
#[test]
fn a_typescript_run_file_round_trips_byte_for_byte() {
    for id in ["ts-run", "ts-auto"] {
        let text = recorded(&format!("state/instances/{id}.json"));
        let instance: Instance = serde_json::from_str(&text).expect("run file");
        let value = serde_json::to_value(&instance).expect("value");
        assert_eq!(format!("{}\n", ix_flow::json::pretty(&value)), text, "{id}");
        assert!(ix_flow::event::verify_chain(&instance.events).ok, "{id}");
    }
}

#[trace("FR-023-AC-1", "FR-006-AC-2", "FR-006-AC-4")]
#[test]
fn a_typescript_run_is_continued() {
    let work = tempfile::tempdir().expect("temporary directory");
    let root = work.path().to_owned();
    copy_tree(&fixtures(), &root);
    let flow = |args: &[&str]| {
        let mut all = args.to_vec();
        all.extend(["--state-dir", "state", "--json"]);
        cli(&root, &all)
    };
    let status = flow(&["status", "ts-run"]).json();
    let token = status["open_gates"][0]["token"]
        .as_str()
        .expect("an open gate");

    let ack = flow(&["ack", "ts-run", token, "--reviewer", "r"]);
    assert_eq!(ack.code, 0, "{}", ack.out);
    let advanced = flow(&["advance", "ts-run", "done"]);
    assert_eq!(advanced.code, 0, "{}", advanced.out);
    assert_eq!(advanced.json()["current_phase"], "done");
    assert_eq!(flow(&["verify", "ts-run"]).json()["data"]["ok"], true);
}

#[trace("FR-023-AC-1")]
#[test]
fn the_crate_and_package_versions_agree() {
    let package = fs::read_to_string(repo().join("package.json")).expect("package.json");
    let package: serde_json::Value = serde_json::from_str(&package).expect("JSON");
    assert_eq!(package["version"], ix_flow::runner::VERSION);
}
