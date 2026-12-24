//! JavaScript invariant modules, and the hidden commands the npm package
//! calls. These run the built program, which those start again themselves.

mod common;

use std::io::Write as _;
use std::process::{Command, Output, Stdio};

use common::Project;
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
/// deep nesting, a lone surrogate) and returns its text.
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

#[trace("FR-023-AC-1", "FR-023-AC-7")]
#[test]
fn documents_the_typescript_runner_reads_are_read() {
    let nested = format!("{}1{}", "[".repeat(200), "]".repeat(200));
    let project = Project::new();
    project.skill(&format!(
        "name: w\nversion:\t\"1\"\ninitialPhase: open\nphases: [{{ name: open }}, {{ name: closed }}]\ntransitions: [{{ from: open, to: closed }}, {{ from: open, to: closed }}]\nitemSchemas:\n  t: {{ smile: \"\\uD83D\\uDE00\", lone: \"\\uD800\", deep: {nested} }}\n  ? [a, b]\n  : {{}}\n"
    ));
    let (created, _) = flow(&project, &["run", "--path", "skill", "--id", "r"]);
    assert_eq!(created["ok"], true, "{created}");

    let item = format!(r#"{{"id":"n","lone":"\ud800","deep":{nested}}}"#);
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
    assert!(project.read(path).contains(r"\ud800"));
    // A field this runner does not know survives a rewrite.
    project.write(path, &project.read(path).replacen('{', "{\"later\": 1,", 1));
    let advanced = succeeds(&project, &["advance", "r", "closed"]);
    assert!(
        advanced.contains(r#""current_phase": "closed""#),
        "{advanced}"
    );
    assert!(project.read(path).contains("\"later\": 1"));
    let verified = succeeds(&project, &["verify", "r"]);
    assert!(
        verified.contains("\"data\": {\n    \"ok\": true"),
        "{verified}"
    );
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
