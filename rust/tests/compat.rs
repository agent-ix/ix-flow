//! Against runs and envelopes recorded from the TypeScript runner 0.3.5.

mod common;

use std::fs;
use std::path::PathBuf;

use common::{cli, copy_tree, repo, Project};
use ix_flow::instance::Instance;
use ix_trace_rs::trace;
use serde_json::{json, Value};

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
        let events = instance
            .get("events")
            .and_then(|e| e.as_array())
            .expect("events");
        let chain = ix_flow::event::verify_chain(events).expect("chain");
        assert!(chain.ok, "{id}");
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

#[test]
fn the_crate_and_package_versions_agree() {
    let package = fs::read_to_string(repo().join("package.json")).expect("package.json");
    let package: serde_json::Value = serde_json::from_str(&package).expect("JSON");
    assert_eq!(package["version"], ix_flow::runner::VERSION);
}

/// A writable copy of one recording, and a command line rooted at it.
fn copy_of(name: &str) -> Project {
    let project = Project::new();
    copy_tree(&fixtures().join(name), &project.root());
    project
}

fn flow(project: &Project, args: &[&str]) -> Value {
    let mut all = args.to_vec();
    all.extend(["--state-dir", "state", "--json"]);
    cli(&project.root(), &all).json()
}

fn stored(project: &Project, id: &str) -> Value {
    serde_json::from_str(&project.read(&format!("state/instances/{id}.json"))).expect("run file")
}

#[trace("FR-023-AC-1")]
#[test]
fn yaml_scalars_load_as_typescript_loads_them() {
    let project = copy_of("scalars");
    let recorded = stored(&project, "ts-scalars");
    let created = flow(&project, &["run", "--path", "skill", "--id", "n"]);
    assert_eq!(created["ok"], true, "{created}");
    assert_eq!(stored(&project, "n")["defHash"], recorded["defHash"]);
    assert_eq!(flow(&project, &["recipe", "n", "seed"])["ok"], true);
    assert_eq!(stored(&project, "n")["items"], recorded["items"]);
    let advanced = flow(&project, &["advance", "ts-scalars", "closed"]);
    assert_eq!(advanced["ok"], true, "{advanced}");
}

#[trace("FR-012-AC-1")]
#[test]
fn a_deeply_nested_or_surrogate_run_is_read_and_listed() {
    let project = copy_of("unreadable");
    project.write(
        "skill/SKILL.md",
        "---\nmetadata:\n  ix-flow-workflows: ./workflows\n---\n",
    );
    project.write(
        "skill/workflows/w/def.yaml",
        "name: w\nversion: \"1\"\ninitialPhase: a\nphases: [{ name: a }]\n",
    );
    for id in ["deep", "surrogate"] {
        let path = format!("state/instances/{id}.json");
        let before = project.read(&path);
        let status = cli(
            &project.root(),
            &["status", id, "--state-dir", "state", "--json"],
        );
        assert_eq!(status.code, 0, "{id}: {}", status.out);
        assert_eq!(project.read(&path), before, "{id}");
    }
    let created = flow(&project, &["run", "--path", "skill", "--id", "new"]);
    assert_eq!(created["ok"], true, "{created}");
    let index: Value = serde_json::from_str(&project.read("state/index.json")).expect("index");
    let listed: Vec<&str> = index["instances"]
        .as_array()
        .expect("instances")
        .iter()
        .filter_map(|entry| entry["id"].as_str())
        .collect();
    assert_eq!(listed, ["deep", "new", "surrogate"]);
}

#[trace("FR-012-AC-1")]
#[test]
fn a_change_to_a_run_file_goes_to_the_id_it_holds() {
    let project = copy_of("");
    let held = project.read("state/instances/ts-run.json");
    project.write("state/instances/other.json", &held);
    let linked = flow(&project, &["link-items", "other", "--link", "{}"]);
    assert_eq!(linked["instance_id"], "ts-run", "{linked}");
    assert_eq!(project.read("state/instances/other.json"), held);
    assert_ne!(project.read("state/instances/ts-run.json"), held);
}

#[trace("FR-023-AC-5")]
#[test]
fn a_stored_id_that_is_no_file_name_writes_nothing() {
    let project = copy_of("");
    let mut run = stored(&project, "ts-run");
    run["id"] = json!("../escaped");
    let held = run.to_string();
    project.write("state/instances/ts-run.json", &held);
    // The file the stored id would name, at the version a write would expect.
    project.write("state/escaped.json", &held);
    let token = run["openGates"][0]["token"].as_str().expect("a gate");
    for args in [
        &["link-items", "ts-run", "--link", "{}"][..],
        &["ack", "ts-run", token, "--reviewer", "r"],
    ] {
        let result = flow(&project, args);
        assert_eq!(result["error"]["code"], "instance_id_invalid", "{result}");
    }
    assert_eq!(project.read("state/escaped.json"), held);
    assert_eq!(project.read("state/instances/ts-run.json"), held);
}

#[trace("FR-012-AC-1")]
#[test]
fn an_array_where_a_run_file_holds_an_object_is_written_back() {
    let project = copy_of("");
    let mut run = stored(&project, "ts-run");
    run["targets"] = json!([["file", "x"]]);
    run["openGates"] = json!([["a gate"]]);
    project.write("state/instances/ts-run.json", &run.to_string());
    let status = flow(&project, &["status", "ts-run"]);
    assert_eq!(
        status["nextActions"][0], "ix-flow ack ts-run undefined --reviewer <user>",
        "{status}"
    );
    let refused = flow(&project, &["ack", "ts-run", "undefined", "--reviewer", "r"]);
    assert_eq!(refused["error"]["code"], "gate_token_invalid", "{refused}");
    let linked = flow(&project, &["link-items", "ts-run", "--link", "{}"]);
    assert_eq!(linked["ok"], true, "{linked}");
    let after = stored(&project, "ts-run");
    assert_eq!(after["targets"], run["targets"]);
    assert_eq!(after["openGates"], run["openGates"]);
}

#[trace("FR-012-AC-1")]
#[test]
fn a_run_file_that_is_an_array_is_shown_and_never_written() {
    let project = copy_of("");
    let held = r#"["ts-run","review"]"#;
    project.write("state/instances/ts-run.json", held);
    let status = flow(&project, &["status", "ts-run"]);
    assert_eq!(status["data"], json!(["ts-run", "review"]), "{status}");
    assert_eq!(status["summary"], json!({}));
    let linked = flow(&project, &["link-items", "ts-run", "--link", "{}"]);
    assert_eq!(linked["ok"], false, "{linked}");
    assert_eq!(project.read("state/instances/ts-run.json"), held);
}

#[trace("FR-013-AC-2", "FR-013-AC-3")]
#[test]
fn a_tampered_log_reports_where_it_breaks() {
    for (index, field, value) in [
        (0, "payload", json!({ "altered": true })),
        (1, "prevHash", json!("0".repeat(64))),
    ] {
        let project = copy_of("");
        let mut run = stored(&project, "ts-run");
        run["events"][index][field] = value;
        project.write("state/instances/ts-run.json", &run.to_string());
        let verified = flow(&project, &["verify", "ts-run"]);
        assert_eq!(verified["data"]["ok"], false, "{field}: {verified}");
        assert_eq!(verified["data"]["firstBreakIndex"], index, "{field}");
        let human = cli(
            &project.root(),
            &["verify", "ts-run", "--state-dir", "state"],
        );
        let line = format!("chain: BROKEN at event {index}");
        assert!(human.out.contains(&line), "{}", human.out);
    }
}

/// Needs the TypeScript runner: set `IX_FLOW_TS` to its `ix-flow` launcher.
#[trace("FR-012-AC-1", "FR-013-AC-2")]
#[test]
#[ignore = "needs the TypeScript runner named by IX_FLOW_TS"]
fn typescript_reads_what_the_native_runner_writes() {
    let runner = std::env::var_os("IX_FLOW_TS").expect("IX_FLOW_TS");
    let project = copy_of("scalars");
    assert_eq!(
        flow(&project, &["run", "--path", "skill", "--id", "n"])["ok"],
        true
    );
    assert_eq!(flow(&project, &["recipe", "n", "seed"])["ok"], true);
    let typescript = |args: &[&str]| {
        let output = std::process::Command::new(&runner)
            .args(args)
            .args(["--state-dir", "state", "--json"])
            .current_dir(project.root())
            .output()
            .expect("the TypeScript runner starts");
        serde_json::from_slice::<Value>(&output.stdout).expect("one envelope")
    };
    assert_eq!(typescript(&["status", "n"])["ok"], true);
    assert_eq!(typescript(&["verify", "n"])["data"]["ok"], true);
    let advanced = typescript(&["advance", "n", "closed"]);
    assert_eq!(advanced["current_phase"], "closed", "{advanced}");
    assert_eq!(flow(&project, &["verify", "n"])["data"]["ok"], true);
}

#[trace("FR-001-AC-2")]
#[test]
fn the_plugin_files_are_present_and_each_host_gets_its_hooks() {
    let read = |path: &str| -> Value {
        let text = fs::read_to_string(repo().join(path)).expect("hook configuration");
        serde_json::from_str(&text).expect("JSON")
    };
    assert_eq!(
        read("hooks/hooks.json")["modules"],
        json!(["./register.ts"])
    );
    assert!(repo().join("hooks/register.ts").exists());
    assert_eq!(
        read(".codex-plugin/plugin.json")["hooks"],
        "./hooks/codex-hooks.json"
    );
    let codex = read("hooks/codex-hooks.json");
    let mut keys = codex.as_object().expect("object").keys();
    assert!(keys.all(|key| key == "description" || key == "hooks"));
    assert_eq!(codex["hooks"], json!({}));
    for manifest in ["plugin.json", "marketplace.json"] {
        assert!(read(&format!(".claude-plugin/{manifest}")).is_object());
    }
    for definition in [
        "commands/ix-flow.md",
        "commands/ix-flow-create.md",
        "skills/ix-flow/SKILL.md",
        "skills/ix-flow-create/SKILL.md",
    ] {
        assert!(repo().join(definition).is_file(), "{definition}");
    }
}

#[trace("FR-023-AC-13")]
#[test]
fn publishing_builds_every_platform_it_then_requires() {
    let package = fs::read_to_string(repo().join("package.json")).expect("package.json");
    let package: Value = serde_json::from_str(&package).expect("JSON");
    let publish = package["scripts"]["prepublishOnly"]
        .as_str()
        .unwrap_or_default();
    let at = |script: &str| publish.find(script);
    assert!(at("build:platforms") < at("check:binaries"), "{publish}");
    assert!(at("build:platforms").is_some(), "{publish}");

    // A link against the macOS SDK would stop a Linux host building darwin.
    let lock = fs::read_to_string(repo().join("rust/Cargo.lock")).expect("Cargo.lock");
    assert!(!lock.contains("core-foundation-sys"));
}

#[trace("FR-023-AC-1")]
#[test]
fn an_interview_item_type_every_object_inherits_is_accepted() {
    for name in [
        "__defineGetter__",
        "__defineSetter__",
        "__lookupGetter__",
        "__lookupSetter__",
    ] {
        let project = Project::new();
        project.skill(&format!(
            "name: w\nversion: \"1\"\ninitialPhase: a\nphases: [{{ name: a }}]\ninterviews:\n  i:\n    itemType: {name}\n    questions: [{{ key: k, prompt: p, type: text, required: false }}]\n"
        ));
        let created = project.flow_json(&["run", "--path", "skill", "--id", "r"]);
        assert_eq!(created["ok"], true, "{name}: {created}");
    }
}

#[trace("FR-023-AC-1")]
#[test]
fn an_emoji_in_a_string_of_items_keeps_both_surrogates() {
    let project = copy_of("");
    let mut run = stored(&project, "ts-run");
    run["items"] = json!("\u{1F600}");
    project.write("state/instances/ts-run.json", &run.to_string());
    let added = cli(
        &project.root(),
        &[
            "add-item",
            "ts-run",
            "note",
            "--item",
            r#"{"id":"n"}"#,
            "--state-dir",
            "state",
            "--json",
        ],
    );
    assert_eq!(added.code, 0, "{}", added.out);
    let after = project.read("state/instances/ts-run.json");
    for half in [r#""0": "\ud83d""#, r#""1": "\ude00""#] {
        assert!(after.contains(half), "{half}: {after}");
    }
}
