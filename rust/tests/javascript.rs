//! JavaScript invariant modules, and the hidden commands the npm package
//! calls. These run the built program, which those start again themselves.

mod common;

use std::io::Write as _;
use std::process::{Command, Output, Stdio};

use common::{package_version, Project};
use ix_trace_rs::trace;
use serde_json::{json, Value};

fn program(project: &Project, args: &[&str], stdin: Option<&str>) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ix-flow"))
        .args(args)
        .current_dir(project.root())
        .env("LC_ALL", "en_US.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the program starts");
    let mut pipe = child.stdin.take().expect("stdin");
    pipe.write_all(stdin.unwrap_or_default().as_bytes())
        .expect("request");
    drop(pipe);
    child.wait_with_output().expect("the program ends")
}

fn flow(project: &Project, args: &[&str]) -> (Value, String) {
    let mut all = args.to_vec();
    all.extend(["--state-dir", "flows", "--json"]);
    let output = program(project, &all, None);
    let out = String::from_utf8(output.stdout).expect("utf-8");
    let at = out.find("\n{").map_or(0, |i| i + 1);
    let envelope = serde_json::from_str(out.get(at..).unwrap_or_default())
        .unwrap_or_else(|_| panic!("no envelope in {out}"));
    (envelope, out)
}

/// Runs a command whose envelope this test's JSON reader cannot hold (very
/// deep nesting) and returns its text.
fn succeeds(project: &Project, args: &[&str]) -> String {
    let mut all = args.to_vec();
    all.extend(["--state-dir", "flows", "--json"]);
    let output = program(project, &all, None);
    let out = String::from_utf8(output.stdout).expect("utf-8");
    assert_eq!(output.status.code(), Some(0), "{out}");
    out
}

fn scripted(invariant: &str, module: &str) -> Project {
    let project = Project::new();
    project.skill(&format!(
        r#"
name: w
version: "1"
initialPhase: open
phases: [{{ name: open }}, {{ name: closed, terminal: true }}]
transitions: [{{ from: open, to: closed, invariants: ["{invariant}"] }}]
"#
    ));
    project.write("skill/scripts/invariants.js", module);
    project.write("skill/scripts/package.json", r#"{"type":"module"}"#);
    project
}

#[trace("FR-015-AC-2", "FR-015-AC-3", "FR-023-AC-6")]
#[test]
fn a_skill_module_decides_its_invariants() {
    let module = r#"
console.log("loading");
export const invariants = {
  named: ({ arg }) => arg === "yes" || false,
  acyclic: () => "the skill must not replace a built-in",
};
"#;
    for (invariant, phase) in [
        ("named:yes", "closed"),
        ("named:no", "open"),
        ("acyclic", "closed"),
    ] {
        let project = scripted(invariant, module);
        let (created, out) = flow(&project, &["run", "--path", "skill", "--id", "r"]);
        assert_eq!(created["ok"], true, "{created}");
        assert!(out.starts_with("loading\n"), "{out}");
        flow(&project, &["advance", "r", "closed"]);
        assert_eq!(project.run_file("r")["phase"], phase, "{invariant}");
    }
}

#[trace("FR-023-AC-6")]
#[test]
fn a_module_that_cannot_answer_holds_the_gate() {
    for body in [
        "() => { throw new Error('no'); }",
        "async () => true",
        "() => process.exit(0)",
        "() => ({ ok: false, code: 'custom_code' })",
    ] {
        let project = scripted("g", &format!("export const invariants = {{ g: {body} }};"));
        flow(&project, &["run", "--path", "skill", "--id", "r"]);
        let (advanced, _) = flow(&project, &["advance", "r", "closed"]);
        assert_eq!(advanced["ok"], false, "{body}: {advanced}");
        assert_eq!(project.run_file("r")["phase"], "open", "{body}");
    }
}

#[trace("FR-023-AC-6")]
#[test]
fn a_module_that_cannot_be_loaded_is_named() {
    for (module, code) in [
        ("export const invariants = {", "skill_script_load_failed"),
        ("export const other = 1;", "skill_script_invalid_shape"),
        (
            "export const invariants = { g: 1 };",
            "skill_script_invalid_shape",
        ),
    ] {
        let project = scripted("g", module);
        let (created, _) = flow(&project, &["run", "--path", "skill", "--id", "r"]);
        assert_eq!(created["error"]["code"], code, "{module}: {created}");
    }
}

fn commit(project: &Project, request: &Value) -> Value {
    let output = program(project, &["__commit"], Some(&request.to_string()));
    serde_json::from_slice(&output.stdout).expect("one reply")
}

#[trace("FR-023-AC-12", "FR-023-AC-8")]
#[test]
fn the_typescript_store_writes_under_the_native_lock() {
    let project = Project::new();
    project.skill(
        r#"
name: w
version: "1"
initialPhase: open
phases: [{ name: open }]
transitions: []
"#,
    );
    flow(&project, &["run", "--path", "skill", "--id", "r"]);
    let state = project.run_file("r");
    let append = json!({
        "operation": "append", "stateDir": "flows", "id": "r",
        "events": [], "state": state, "expectedVersion": state["stateVersion"],
    });
    assert_eq!(commit(&project, &append), json!({ "ok": null }));
    assert_eq!(
        commit(&project, &append)["error"]["code"],
        "state_version_mismatch"
    );
    let create = json!({ "operation": "create", "stateDir": "flows", "instance": state });
    assert_eq!(
        commit(&project, &create)["error"]["code"],
        "state_version_mismatch"
    );
}

#[trace("FR-023-AC-8")]
#[test]
fn a_version_that_cannot_advance_still_refuses_a_stale_writer() {
    let project = Project::new();
    project.skill(
        r#"
name: w
version: "1"
initialPhase: open
phases: [{ name: open }]
transitions: []
"#,
    );
    flow(&project, &["run", "--path", "skill", "--id", "r"]);
    let mut state = project.run_file("r");
    state["stateVersion"] = json!(9_007_199_254_740_992_u64);
    project.write("flows/instances/r.json", &state.to_string());
    let last = state["events"][0]["hash"].clone();
    let append = |hash: &str| {
        json!({
            "operation": "append", "stateDir": "flows", "id": "r",
            "events": [{ "prevHash": last, "hash": hash }],
            "state": state, "expectedVersion": state["stateVersion"],
        })
    };
    assert_eq!(commit(&project, &append("first")), json!({ "ok": null }));
    assert_eq!(
        commit(&project, &append("second"))["error"]["code"],
        "state_version_mismatch"
    );
    let run = project.run_file("r");
    assert_eq!(run["events"].as_array().map(Vec::len), Some(2));
    assert_eq!(run["stateVersion"], state["stateVersion"]);
}

#[trace("FR-023-AC-1", "FR-023-AC-7")]
#[test]
fn documents_the_typescript_runner_reads_are_read() {
    let nested = format!("{}1{}", "[".repeat(200), "]".repeat(200));
    let project = Project::new();
    project.skill(&format!(
        "name: w\nversion:\t\"1\"\ninitialPhase: open\nphases: [{{ name: open }}, {{ name: closed }}]\ntransitions: [{{ from: open, to: closed }}, {{ from: open, to: closed }}]\nitemSchemas:\n  t: {{ smile: \"\\uD83D\\uDE00\", deep: {nested} }}\n  ? [a, b]\n  : {{}}\n"
    ));
    let (created, _) = flow(&project, &["run", "--path", "skill", "--id", "r"]);
    assert_eq!(created["ok"], true, "{created}");

    let item = format!(r#"{{"id":"n","smile":"\ud83d\ude00","deep":{nested}}}"#);
    succeeds(&project, &["add-item", "r", "t", "--item", &item]);
    // Close to the bound the program reads and hashes on its own large stack.
    let item = format!(
        r#"{{"id":"m","deep":{}1{}}}"#,
        "[".repeat(1990),
        "]".repeat(1990)
    );
    succeeds(&project, &["add-item", "r", "t", "--item", &item]);
    succeeds(&project, &["status", "r"]);

    let path = "flows/instances/r.json";
    assert!(project.read(path).contains('\u{1F600}'));
    // A field this runner does not know survives a rewrite.
    project.write(path, &project.read(path).replacen('{', "{\"later\": 1,", 1));
    let advanced = succeeds(&project, &["advance", "r", "closed"]);
    assert!(
        advanced.contains(r#""current_phase": "closed""#),
        "{advanced}"
    );
    assert!(project.read(path).contains("\"later\": 1"));
    // The chain is whole, and the field added by hand after event 2 is named.
    let (verified, _) = flow(&project, &["verify", "r"]);
    let expected = json!({ "ok": false, "state": "changed", "changedAfterIndex": 2 });
    assert_eq!(verified["data"], expected);
}

#[trace("FR-023-AC-1")]
#[test]
fn the_run_index_is_ordered_by_locale() {
    let project = Project::new();
    project.skill(
        "name: w\nversion: \"1\"\ninitialPhase: a\nphases: [{ name: a }]\ntransitions: []\n",
    );
    for id in ["b", "C", "a", "_z"] {
        flow(&project, &["run", "--path", "skill", "--id", id]);
    }
    let index: Value = serde_json::from_str(&project.read("flows/index.json")).expect("index");
    let ids: Vec<_> = index["instances"]
        .as_array()
        .expect("instances")
        .iter()
        .map(|run| run["id"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(ids, ["_z", "a", "b", "C"]);
}

/// An executable header of the kind each platform directory must hold.
fn header(platform: &str) -> Vec<u8> {
    let arm = platform.ends_with("arm64");
    let mut bytes = vec![0_u8; 128];
    let mut put = |at: usize, value: &[u8]| bytes[at..at + value.len()].copy_from_slice(value);
    if platform.starts_with("linux") {
        put(0, b"\x7fELF");
        put(18, &(if arm { 0xB7_u16 } else { 0x3E }).to_le_bytes());
    } else if platform.starts_with("darwin") {
        put(0, &[0xCF, 0xFA, 0xED, 0xFE]);
        put(
            4,
            &(if arm { 0x0100_000C_u32 } else { 0x0100_0007 }).to_le_bytes(),
        );
    } else {
        put(0, b"MZ");
        put(0x3C, &64_u32.to_le_bytes());
        put(64, b"PE\0\0");
        put(68, &(if arm { 0xAA64_u16 } else { 0x8664 }).to_le_bytes());
    }
    bytes
}

#[trace("FR-023-AC-13")]
#[test]
fn publishing_needs_a_binary_for_every_platform() {
    let project = Project::new();
    let platforms = ["linux-x64", "linux-arm64", "darwin-arm64"];
    let place = |directory: &str, platform: &str| {
        let path = project.root().join("native").join(directory);
        std::fs::create_dir_all(&path).expect("directory");
        std::fs::write(path.join("ix-flow"), header(platform)).expect("binary");
    };
    for platform in platforms {
        place(platform, platform);
    }
    let check = || program(&project, &["__package-check", "native"], None);
    assert_eq!(check().status.code(), Some(0));

    // A binary of another architecture does not count, nor does an absent one.
    place("linux-arm64", "linux-x64");
    std::fs::remove_file(project.root().join("native/darwin-arm64/ix-flow")).expect("removed");
    let refused = check();
    assert_eq!(refused.status.code(), Some(1));
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(said.contains("linux-arm64, darwin-arm64;"), "{said}");
}

#[trace("FR-002-AC-4")]
#[test]
fn the_launcher_names_the_released_version() {
    let project = Project::new();
    let output = Command::new(env!("CARGO_BIN_EXE_ix-flow"))
        .arg("--version")
        .current_dir(project.root())
        .env("IX_FLOW_VERSION", "9.8.7")
        .output()
        .expect("the program starts");
    assert_eq!(output.stdout, b"9.8.7\n");
}

#[trace("FR-013-AC-2", "FR-023-AC-1")]
#[test]
fn a_field_added_to_an_event_leaves_the_chain_intact() {
    let project = Project::new();
    project.skill("name: w\nversion: \"1\"\ninitialPhase: a\nphases: [{ name: a }]\n");
    flow(&project, &["run", "--path", "skill", "--id", "r"]);
    let path = "flows/instances/r.json";
    project.write(
        path,
        &project
            .read(path)
            .replacen("\"prevHash\":", "\"later\": 1, \"prevHash\":", 1),
    );
    let text = project.read(path);
    assert!(text.contains("\"later\": 1"), "{text}");
    let (verified, _) = flow(&project, &["verify", "r"]);
    assert_eq!(verified["data"]["ok"], true, "{verified}");
}

#[trace("FR-023-AC-1", "FR-023-AC-4")]
#[test]
fn a_lone_surrogate_is_refused_and_an_unquoted_escape_is_text() {
    let project = Project::new();
    project.skill(
        "name: w\nversion: \"1\"\ninitialPhase: a\nphases: [{ name: a }]\nitemSchemas:\n  t: { literal: '\\uD83D\\uDE00' }\n",
    );
    let (created, _) = flow(&project, &["run", "--path", "skill", "--id", "r"]);
    assert_eq!(created["ok"], true, "{created}");
    let item = r#"{"id":"n","x":"\ud800"}"#;
    let args = ["add-item", "r", "t", "--item", item, "--state-dir", "flows"];
    let added = program(&project, &args, None);
    assert_ne!(added.status.code(), Some(0));
    let said = String::from_utf8_lossy(&added.stderr);
    assert!(said.contains("is not valid JSON"), "{said}");

    let project = Project::new();
    project.skill("name: w\nversion: \"\\uD800\"\ninitialPhase: a\nphases: [{ name: a }]\n");
    let (refused, _) = flow(&project, &["run", "--path", "skill", "--id", "r"]);
    assert_eq!(
        refused["error"]["code"], "definition_yaml_parse_failed",
        "{refused}"
    );
}

#[trace("FR-023-AC-1")]
#[test]
fn an_escaped_pair_after_a_non_ascii_literal_block_is_read() {
    let project = Project::new();
    let euros = "\u{20ac}".repeat(200);
    project.skill(&format!(
        "name: w\nversion: \"1\"\ndescription: |\n  {euros}\ninitialPhase: a\nphases: [{{ name: a }}]\nitemSchemas:\n  t: {{ properties: {{ x: {{ const: \"\\uD83D\\uDE00\" }} }} }}\n"
    ));
    let (created, _) = flow(&project, &["run", "--path", "skill", "--id", "r"]);
    assert_eq!(created["ok"], true, "{created}");
    let item = "{\"id\":\"n\",\"x\":\"\u{1f600}\"}";
    let (added, _) = flow(&project, &["add-item", "r", "t", "--item", item]);
    assert_eq!(added["ok"], true, "{added}");
}

#[trace("FR-023-AC-4")]
#[test]
fn the_date_and_binary_marker_keys_are_refused() {
    for key in ['\u{10e001}', '\u{10e002}'] {
        let project = Project::new();
        project.skill("name: w\nversion: \"1\"\ninitialPhase: a\nphases: [{ name: a }]\n");
        let (created, _) = flow(&project, &["run", "--path", "skill", "--id", "r"]);
        assert_eq!(created["ok"], true, "{created}");
        let item = format!("{{\"x\":{{\"{key}\":[1]}}}}");
        let args = [
            "add-item",
            "r",
            "t",
            "--item",
            &item,
            "--state-dir",
            "flows",
        ];
        let added = program(&project, &args, None);
        assert_ne!(added.status.code(), Some(0));
        let said = String::from_utf8_lossy(&added.stderr);
        assert!(said.contains("is not allowed"), "{said}");

        let project = Project::new();
        project.skill(&format!(
            "name: w\nversion: \"1\"\ninitialPhase: a\nphases: [{{ name: a }}]\nitemSchemas:\n  t: {{ \"\\U{:08X}\": 1 }}\n",
            u32::from(key)
        ));
        let (refused, _) = flow(&project, &["run", "--path", "skill", "--id", "r"]);
        assert_eq!(
            refused["error"]["code"], "definition_yaml_parse_failed",
            "{refused}"
        );
    }
}

#[trace("FR-023-AC-4")]
#[test]
fn a_host_commit_holding_a_marker_key_is_refused() {
    for key in ['\u{10e001}', '\u{10e002}'] {
        let project = Project::new();
        let instance = json!({ "id": "r", "x": [{ key.to_string(): "kept?" }] });
        let request = json!({ "operation": "create", "stateDir": "flows", "instance": instance });
        let output = program(&project, &["__commit"], Some(&request.to_string()));
        assert_ne!(output.status.code(), Some(0));
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(said.contains("is not allowed"), "{said}");
        assert!(!project.root().join("flows/instances/r.json").exists());
    }
}

const TWO_PHASES: &str = r#"
name: w
version: "1"
initialPhase: open
phases: [{ name: open }, { name: closed, terminal: true }]
transitions: [{ from: open, to: closed }]
"#;

#[trace("FR-023-AC-15")]
#[test]
fn the_version_quoin_asks_for_is_bare() {
    // Quoin appends `--json` to every call and parses the whole output.
    let output = Command::new(env!("CARGO_BIN_EXE_ix-flow"))
        .args(["--version", "--json"])
        .env_remove("IX_FLOW_VERSION")
        .output()
        .expect("the program starts");
    assert_eq!(output.status.code(), Some(0));
    let expected = format!("{}\n", package_version());
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
}

#[trace("FR-023-AC-16")]
#[test]
fn flags_then_the_environment_then_home_name_the_state_directory() {
    let project = Project::new();
    project.skill(TWO_PHASES);
    let root = project.root();
    let run = |flags: &[&str], env: &[(&str, &str)], id: &str| {
        Command::new(env!("CARGO_BIN_EXE_ix-flow"))
            .args(["run", "--path", "skill", "--id", id])
            .args(flags)
            .current_dir(&root)
            .env_remove("IX_FLOW_STATE_DIR")
            .env_remove("IX_FLOW_CONFIG_ROOT")
            .env("HOME", root.join("home"))
            .envs(env.iter().copied())
            .output()
            .expect("the program starts")
            .status
            .code()
    };
    let both = [
        ("IX_FLOW_STATE_DIR", "env-state"),
        ("IX_FLOW_CONFIG_ROOT", "env-root"),
    ];
    for (id, flags, env, stored) in [
        (
            "a",
            &["--state-dir", "flag-state", "--config-root", "flag-root"][..],
            &both[..],
            "flag-state",
        ),
        (
            "b",
            &["--config-root", "flag-root"],
            &both,
            "flag-root/flows",
        ),
        ("c", &[], &both, "env-state"),
        ("d", &[], &both[1..], "env-root/flows"),
        ("e", &[], &[], "home/.ix/flows"),
    ] {
        assert_eq!(run(flags, env, id), Some(0), "{id}");
        let file = root.join(stored).join(format!("instances/{id}.json"));
        assert!(file.is_file(), "{id} is not under {stored}");
    }

    // Set but empty is refused, whatever else names the directory.
    for env in [
        &[("IX_FLOW_STATE_DIR", "")][..],
        &[("IX_FLOW_CONFIG_ROOT", "")],
        &[
            ("IX_FLOW_STATE_DIR", "env-state"),
            ("IX_FLOW_CONFIG_ROOT", ""),
        ],
    ] {
        for flags in [&[][..], &["--state-dir", "flag-state"]] {
            assert_eq!(run(flags, env, "f"), Some(3), "{env:?} {flags:?}");
        }
    }
}
