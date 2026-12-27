//! Commands, exit codes and stored state.

mod common;

use common::{cli, package_version, repo, Project};
use ix_flow::envelope::RunState;
use ix_flow::event::{Actor, ActorKind};
use ix_flow::runner::{CreateInput, Runner};
use ix_trace_rs::trace;
use serde_json::{json, Value};

const GATED: &str = r#"
name: gated
version: "1"
initialPhase: open
phases: [{ name: open }, { name: review }, { name: done, terminal: true }]
itemSchemas: { context: {}, note: {} }
systemOwnedItemTypes: [context]
transitions:
  - { from: open, to: review }
  - { from: review, to: done, defaultGate: hitl }
recipes:
  all:
    steps:
      - { command: advance, to: review }
      - { command: advance, to: done }
  broken:
    steps:
      - { command: add-item, type: note, item: { id: a } }
      - { command: update-item, type: note, itemId: missing, patch: {} }
      - { command: advance, to: review }
"#;

fn started(definition: &str) -> Project {
    let project = Project::new();
    project.skill(definition);
    let run = project.flow(&["run", "--path", "skill", "--id", "r"]);
    assert_eq!(run.code, 0, "{}{}", run.out, run.err);
    project
}

#[trace(
    "FR-003-AC-1",
    "FR-004-AC-1",
    "FR-005-AC-3",
    "FR-007-AC-1",
    "FR-007-AC-2",
    "FR-008-AC-1",
    "FR-017-AC-1"
)]
#[test]
fn the_intake_example_runs_to_completion() {
    let project = Project::new();
    let skill = repo().join("examples/intake");
    let skill = skill.to_str().expect("utf-8 path");
    let created = project.flow(&["run", "intake", "--path", skill, "--id", "i"]);
    assert_eq!(
        created.out,
        "create: ok\nrun: i\nphase: collecting\nnext: ix-flow status i\n"
    );

    let blocked = project.flow(&["advance", "i", "drafting"]);
    assert_eq!(blocked.code, 2);
    assert!(blocked.err.starts_with("transition_invariant_failed: "));
    assert!(blocked.err.contains("invariant_interview_no_answers"));
    assert_eq!(project.run_file("i")["phase"], "collecting");

    let partial = project.flow_json(&[
        "record-answers",
        "i",
        "request",
        "--answers",
        r#"{"title":"t"}"#,
    ]);
    assert_eq!(partial["ok"], true);
    let missing = project.flow_json(&["advance", "i", "drafting"]);
    assert_eq!(
        missing["error"]["details"]["invariantDetails"]["missing"],
        json!(["summary"])
    );

    let answers = [
        "record-answers",
        "i",
        "request",
        "--answers",
        r#"{"summary":"s"}"#,
        "--merge",
    ];
    assert_eq!(project.flow(&answers).code, 0);
    let version = project.run_file("i")["stateVersion"].clone();
    assert_eq!(project.flow(&answers).code, 0);
    assert_eq!(
        project.run_file("i")["stateVersion"],
        version,
        "no new event"
    );

    assert!(project
        .flow(&["advance", "i", "drafting"])
        .out
        .contains("phase: drafting"));
    assert!(project
        .flow(&["resume", "i"])
        .out
        .contains("Resume this run"));
    let finished = project.flow(&["recipe", "i", "finish"]);
    assert_eq!(
        finished.out,
        "recipe run: ok\nrun: i\nphase: done\nstep 0: advance -> ok\nnext: ix-flow status i\n"
    );
    assert!(project.flow(&["verify", "i"]).out.contains("chain: intact"));
    let index: Value = serde_json::from_str(&project.read("flows/index.json")).expect("index");
    assert_eq!(index["instances"][0]["phase"], "done");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let path = project.root().join("flows/instances/i.json");
        let mode = std::fs::metadata(path)
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[trace(
    "FR-006-AC-1",
    "FR-006-AC-3",
    "FR-006-AC-5",
    "FR-023-AC-7",
    "FR-008-AC-2"
)]
#[test]
fn a_human_gate_defers_with_exit_zero_until_acknowledged() {
    let project = started(GATED);
    let recipe = project.flow_json(&["recipe", "r", "all"]);
    assert_eq!(recipe["state"], "gate_deferred");
    assert_eq!(recipe["ok"], false);
    let token = recipe["open_gates"][0]["token"].as_str().expect("token");

    let deferred = project.flow(&["advance", "r", "done"]);
    assert_eq!(deferred.code, 0);
    assert_eq!(
        deferred.out,
        format!(
            "advance: gate_deferred\nrun: r\nphase: review\ngate: {token} (to done)\nnext: ix-flow ack r {token} --reviewer <user>\nnext: ix-flow advance r done\n"
        )
    );

    let wrong = project.flow(&["ack", "r", "nope", "--json"]);
    assert_eq!(wrong.code, 2);
    assert_eq!(wrong.json()["error"]["code"], "gate_token_invalid");
    assert_eq!(project.flow(&["ack", "r", token, "--note", "ok"]).code, 0);
    assert_eq!(project.flow(&["advance", "r", "done"]).code, 0);
    assert_eq!(project.run_file("r")["phase"], "done");
}

#[trace("FR-023-AC-3")]
#[test]
fn gate_overrides_apply_to_one_run_and_record_cleared_gates() {
    let project = Project::new();
    project.skill(GATED);
    let run = |id: &str, extra: &[&str]| {
        let mut args = vec!["run", "--path", "skill", "--id", id];
        args.extend(extra);
        project.flow_json(&args)
    };
    run("auto", &["--gate-mode", "full-auto"]);
    let recipe = project.flow_json(&["recipe", "auto", "all"]);
    assert_eq!(recipe["current_phase"], "done");
    let kinds: Vec<&str> = recipe["events"]
        .as_array()
        .expect("events")
        .iter()
        .filter_map(|e| e["kind"].as_str())
        .collect();
    assert_eq!(
        kinds,
        ["phase.advanced", "gate.auto_acked", "phase.advanced"]
    );

    let exempt = run(
        "one",
        &["--gate-mode", "hitl", "--gate", "open->review=auto"],
    );
    assert_eq!(exempt["data"]["gateConfig"]["open->review"], "auto");
    assert_eq!(exempt["data"]["gateConfig"]["review->done"], "hitl");
    assert_eq!(exempt["def_hash"], run("plain", &[])["def_hash"]);

    let unknown = run("no", &["--gate", "open->done=auto"]);
    assert_eq!(unknown["error"]["code"], "gate_override_unknown_transition");
    assert!(!project.root().join("flows/instances/no.json").exists());
}

#[trace(
    "FR-008-AC-3",
    "FR-005-AC-2",
    "FR-004-AC-2",
    "FR-021-AC-2",
    "FR-023-AC-7"
)]
#[test]
fn failures_carry_a_code_and_exit_two() {
    let project = started(GATED);
    let recipe = project.flow(&["recipe", "r", "broken", "--json"]);
    assert_eq!(recipe.code, 2);
    let recipe = recipe.json();
    assert_eq!(recipe["error"]["code"], "item_not_found");
    assert_eq!(recipe["error"]["details"]["step"], 1);
    assert_eq!(recipe["recipe_steps"][1]["ok"], false);
    assert_eq!(project.run_file("r")["phase"], "open");

    for (args, code) in [
        (&["advance", "r", "done"][..], "transition_not_found"),
        (&["status", "absent"], "instance_not_found"),
        (&["recipe", "r", "absent"], "recipe_not_found"),
        (
            &["run", "--path", "skill", "--id", "r"],
            "state_version_mismatch",
        ),
        (&["run", "other", "--path", "skill"], "definition_not_found"),
        (&["run", "gated"], "definition_not_found"),
        (&["run", "--path", "absent"], "skill_not_found"),
    ] {
        let mut args = args.to_vec();
        args.push("--json");
        let run = project.flow(&args);
        assert_eq!(run.code, 2, "{args:?}");
        assert_eq!(run.json()["error"]["code"], code, "{args:?}");
    }

    project.write(
        "skill/workflows/w/def.yaml",
        &GATED.replace("\"1\"", "\"2\""),
    );
    let changed = project.flow_json(&["advance", "r", "review"]);
    assert_eq!(changed["state"], "definition_mismatch");
}

#[trace(
    "FR-009-AC-1",
    "FR-009-AC-2",
    "FR-019-AC-1",
    "FR-019-AC-2",
    "FR-019-AC-3",
    "FR-020-AC-1",
    "FR-022-AC-11"
)]
#[test]
fn items_and_links_follow_ownership_rules() {
    let project = started(GATED);
    let code = |args: &[&str]| project.flow_json(args)["error"]["code"].clone();
    let add = |kind: &str, item: &str| project.flow_json(&["add-item", "r", kind, "--item", item]);

    assert_eq!(
        add("context", r#"{"id":"early"}"#)["error"]["code"],
        "item_system_owned"
    );
    assert_eq!(add("note", r#"{"id":"n","a":1}"#)["ok"], true);
    assert_eq!(
        add("note", r#"{"id":"n"}"#)["error"]["code"],
        "item_already_exists"
    );
    assert_eq!(
        add("note", r#"{"a":1}"#)["error"]["code"],
        "item_id_required"
    );
    let updated = project.flow_json(&[
        "update-item",
        "r",
        "note",
        "n",
        "--patch",
        r#"{"a":2,"id":"z"}"#,
    ]);
    assert_eq!(updated["data"]["items"]["note"], json!([{"id":"n","a":2}]));
    assert_eq!(
        code(&["update-item", "r", "note", "q", "--patch", "{}"]),
        "item_not_found"
    );
    let linked = project.flow_json(&["link-items", "r", "--link", r#"{"from":"n","to":"m"}"#]);
    assert_eq!(linked["data"]["links"], json!([{"from":"n","to":"m"}]));
    // The TypeScript runner records whatever value is given as a link.
    let linked = project.flow_json(&["link-items", "r", "--link", "5"]);
    assert_eq!(linked["data"]["links"][1], json!(5));

    let runner = Runner::new(project.root(), "flows".as_ref()).with_actor(Actor {
        extra: serde_json::Map::new(),
        kind: ActorKind::Service,
        id: "host".to_owned(),
        ack_token: None,
    });
    assert!(runner
        .seed_system_owned_item("r", "context", &json!({"id":"c"}))
        .ok());
    assert_eq!(
        add("context", r#"{"id":"d"}"#)["error"]["code"],
        "item_system_owned"
    );
    assert_eq!(
        code(&["update-item", "r", "context", "c", "--patch", "{}"]),
        "item_system_owned"
    );
}

#[trace("FR-023-AC-4")]
#[test]
fn malformed_command_lines_change_nothing() {
    let project = started(GATED);
    let before = project.read("flows/instances/r.json");
    let deep = format!("{}{}", "[".repeat(3000), "]".repeat(3000));
    for args in [
        &["advance", "r", "review", "--force"][..],
        &["advance", "r", "review", "extra"],
        &["advance", "r", "review", "-x"],
        &["advance", "r", "review", "--note"],
        &["advance", "r", "review", "--json=yes"],
        &["advance", "r"],
        &["ack", "r", "t", "--reviewer="],
        &["add-item", "r", "note", "--item", r#"{"id":"a","id":"b"}"#],
        &[
            "add-item",
            "r",
            "note",
            "--item",
            r#"{"id":"a","__proto__":1}"#,
        ],
        &[
            "add-item",
            "r",
            "note",
            "--item",
            r#"{"id":"a","n":9007199254740993}"#,
        ],
        &["add-item", "r", "note", "--item", "not-json"],
        &["add-item", "r", "note", "--item", &deep],
        &["record-answers", "r", "x", "--answers", "[]"],
        &["nonsense", "r"],
    ] {
        let run = project.flow(args);
        assert_eq!(run.code, 3, "{args:?}: {}", run.out);
        assert!(run.err.contains("Usage:"), "{args:?}: {}", run.err);
        assert_eq!(project.read("flows/instances/r.json"), before, "{args:?}");
    }
}

#[trace("FR-002-AC-1")]
#[test]
fn with_no_override_state_lives_under_the_home_directory() {
    let (project, home) = (Project::new(), Project::new());
    project.skill(GATED);
    let args = ["run", "--path", "skill", "--id", "d"];
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = ix_flow::cli::run(
        args.iter().map(std::ffi::OsString::from).collect(),
        project.root(),
        Some(home.root()),
        &mut out,
        &mut err,
    );
    assert_eq!(code, 0, "{}", String::from_utf8_lossy(&err));
    assert!(home.root().join(".ix/flows/instances/d.json").exists());
}

#[trace("FR-002-AC-4", "FR-023-AC-15")]
#[test]
fn version_help_and_config_root() {
    let project = Project::new();
    for args in [
        &["--version"][..],
        &["version"],
        &["-v"],
        &["--version", "--json"],
    ] {
        // Quoin parses the whole output as a semantic version.
        let expected = format!("{}\n", package_version());
        assert_eq!(cli(&project.root(), args).out, expected);
    }
    let head = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo())
        .output()
        .expect("git runs");
    let head = String::from_utf8(head.stdout).expect("utf-8");
    let report = cli(&project.root(), &["--version", "--provenance"]).json();
    assert_eq!(report["version"], package_version());
    assert_eq!(report["revision"], head[..8]);
    assert_eq!(report["source"], env!("IX_FLOW_SOURCE_STATE"));
    for args in [&[][..], &["--help"], &["status", "-h"]] {
        let run = cli(&project.root(), args);
        assert_eq!(run.code, 0);
        assert!(run.out.starts_with("ix-flow\n"));
    }
    let run = cli(
        &project.root(),
        &["status", "a", "--config-root", "cfg", "--json"],
    );
    assert_eq!(run.json()["error"]["code"], "instance_not_found");

    project.skill(GATED);
    let created = cli(
        &project.root(),
        &[
            "run",
            "--path",
            "skill",
            "--id",
            "c",
            "--config-root",
            "cfg",
        ],
    );
    assert_eq!(created.code, 0, "{}", created.err);
    assert!(project.root().join("cfg/flows/instances/c.json").exists());
}

#[trace("FR-023-AC-5")]
#[test]
fn a_run_id_cannot_leave_the_state_directory() {
    let project = Project::new();
    project.skill(GATED);
    for id in ["../../escaped", "a/b", "..", "a\\b"] {
        let run = project.flow_json(&["run", "--path", "skill", "--id", id]);
        assert_eq!(run["error"]["code"], "instance_id_invalid", "{id}");
        let read = project.flow_json(&["status", id]);
        assert_eq!(read["error"]["code"], "instance_id_invalid", "{id}");
    }
    assert!(!project.root().join("escaped.json").exists());
    assert!(!project.root().join("flows/instances").exists());
}

#[trace("FR-023-AC-8", "FR-021-AC-1", "FR-021-AC-3")]
#[test]
fn concurrent_writers_keep_every_accepted_write() {
    let project = started(GATED);
    let root = project.root();
    let accepted: usize = std::thread::scope(|scope| {
        let writers: Vec<_> = (0..8)
            .map(|n| {
                let root = root.clone();
                scope.spawn(move || {
                    let runner = Runner::new(root, "flows".as_ref());
                    (0..5)
                        .filter(|i| {
                            let result =
                                runner.add_item("r", "note", &json!({ "id": format!("{n}-{i}") }));
                            assert!(
                                result.ok() || result.state() == RunState::ConcurrencyConflict,
                                "{:?}",
                                result.error()
                            );
                            result.ok()
                        })
                        .count()
                })
            })
            .collect();
        writers.into_iter().map(|w| w.join().expect("writer")).sum()
    });
    let run = project.run_file("r");
    assert_eq!(
        run["items"]["note"].as_array().map(Vec::len),
        Some(accepted)
    );
    assert_eq!(run["stateVersion"], accepted);
    assert!(project.flow(&["verify", "r"]).out.contains("intact"));
}

#[trace("FR-003-AC-2", "FR-003-AC-3")]
#[test]
fn a_registered_workflow_resolves_by_name() {
    let project = Project::new();
    project.skill(GATED);
    let workflows = ix_flow::skill::load_skill(&project.root().join("skill")).expect("skill");
    let mut runner = Runner::new(project.root(), "flows".as_ref());
    runner.register("one", workflows.clone()).expect("first");
    let conflict = runner
        .register("two", workflows)
        .expect_err("duplicate name");
    assert_eq!(conflict.code.as_str(), "workflow_name_conflict");
    let created = runner.create(&CreateInput {
        definition_name: Some("gated".to_owned()),
        ..CreateInput::default()
    });
    assert!(created.ok());
}

/// A stream that fails every write.
struct Broken(std::io::ErrorKind);

impl std::io::Write for Broken {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(self.0.into())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[trace("FR-023-AC-14")]
#[test]
fn a_result_that_cannot_be_written_is_not_a_success() {
    let project = started(GATED);
    for (kind, code) in [
        (std::io::ErrorKind::StorageFull, 4),
        (std::io::ErrorKind::BrokenPipe, 0),
    ] {
        for args in [
            &["status", "r", "--state-dir", "flows", "--json"][..],
            &["status", "r", "--state-dir", "flows"],
            &["--version"],
        ] {
            let mut err = Vec::new();
            let status = ix_flow::cli::run(
                args.iter().map(std::ffi::OsString::from).collect(),
                project.root(),
                None,
                &mut Broken(kind),
                &mut err,
            );
            assert_eq!(status, code, "{kind:?} {args:?}");
        }
    }
}

#[trace("FR-023-AC-14")]
#[test]
fn unusable_input_exits_three_and_a_broken_file_exits_four() {
    let project = started(GATED);
    for (args, code) in [
        (&["status", "../r"][..], "instance_id_invalid"),
        (
            &["add-item", "r", "note", "--item", "[1]"],
            "json_object_required",
        ),
    ] {
        let mut args = args.to_vec();
        args.push("--json");
        let run = project.flow(&args);
        assert_eq!(run.json()["error"]["code"], code, "{}", run.out);
        assert_eq!(run.code, 3, "{args:?}");
    }
    project.write("flows/instances/r.json", "{ not");
    let run = project.flow(&["status", "r", "--json"]);
    assert_eq!(run.json()["error"]["code"], "workflow_command_failed");
    assert_eq!(run.code, 4);
}
