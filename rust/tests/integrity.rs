//! `verify` finds a run file that was changed outside ix-flow.

mod common;

use common::{cli, copy_tree, repo, Project};
use ix_trace_rs::trace;
use serde_json::{json, Value};

const DEFINITION: &str = "name: change
version: '1'
initialPhase: asked
phases: [{ name: asked }, { name: review }, { name: done, terminal: true }]
itemSchemas: { request: {}, note: {} }
interviews:
  request:
    itemType: request
    completenessRule: all_required
    questions:
      - { key: title, prompt: Title?, type: text, required: true }
transitions:
  - { from: asked, to: review, defaultGate: auto, invariants: ['interview.complete:request'] }
  - { from: review, to: done, defaultGate: hitl }
";

/// An edit of a run file by hand.
type Change = fn(&mut Value);

/// A run that waits at its review gate, with every kind of recorded content.
fn waiting() -> Project {
    let project = Project::new();
    project.skill(DEFINITION);
    for args in [
        &["run", "--path", "skill", "--id", "r"][..],
        &[
            "record-answers",
            "r",
            "request",
            "--answers",
            r#"{"title":"Pump 4"}"#,
        ],
        &[
            "add-item",
            "r",
            "note",
            "--item",
            r#"{"id":"n1","text":"one"}"#,
        ],
        &[
            "update-item",
            "r",
            "note",
            "n1",
            "--patch",
            r#"{"text":"two"}"#,
        ],
        &["advance", "r", "review"],
        &["advance", "r", "done"],
    ] {
        let run = project.flow(args);
        assert_eq!(run.code, 0, "{args:?}: {}{}", run.out, run.err);
        assert_eq!(verified(&project), json!({ "ok": true }), "{args:?}");
    }
    project
}

fn verified(project: &Project) -> Value {
    project.flow_json(&["verify", "r"])["data"].clone()
}

fn store(project: &Project, run: &Value) {
    project.write("flows/instances/r.json", &run.to_string());
}

#[trace("FR-013-AC-5", "NFR-003")]
#[test]
fn a_change_to_the_run_beside_its_log_is_found() {
    let project = waiting();
    let run = project.run_file("r");
    let changes: [(&str, Change); 9] = [
        ("phase", |r| r["phase"] = json!("done")),
        ("open gate", |r| r["openGates"] = json!([])),
        ("satisfied gate", |r| {
            r["satisfiedGates"] = json!([{ "token": "t", "transitionKey": "review->done" }]);
        }),
        ("gate mode", |r| {
            r["gateConfig"] = json!({ "review->done": "full-auto" })
        }),
        ("answer", |r| {
            r["items"]["request"][0]["title"] = json!("Pump 5")
        }),
        ("item", |r| r["items"]["note"][0]["text"] = json!("three")),
        ("definition", |r| r["defHash"] = json!("0")),
        ("removed member", |r| {
            r.as_object_mut().expect("object").remove("targets");
            r.as_object_mut().expect("object").remove("name");
        }),
        ("cut log", |r| {
            r["events"].as_array_mut().expect("events").pop();
        }),
    ];
    for (name, change) in changes {
        let mut changed = run.clone();
        change(&mut changed);
        store(&project, &changed);
        let last = changed["events"].as_array().expect("events").len() - 1;
        assert_eq!(
            verified(&project),
            json!({ "ok": false, "state": "changed", "changedAfterIndex": last }),
            "{name}"
        );
        let human = project.flow(&["verify", "r"]);
        assert_eq!(human.code, 1, "{name}: a changed run is a partial result");
        let line = format!("run: CHANGED outside ix-flow after event {last}");
        assert!(human.out.contains(&line), "{name}: {}", human.out);
    }
    store(&project, &run);
    let human = project.flow(&["verify", "r"]);
    assert_eq!(human.code, 0);
    assert!(human
        .out
        .contains("chain: intact\nrun: as its last event recorded it"));
}

#[trace("FR-013-AC-5")]
#[test]
fn a_new_run_is_covered_before_its_first_change() {
    let project = Project::new();
    project.skill(DEFINITION);
    project.flow(&["run", "--path", "skill", "--id", "r"]);
    let mut run = project.run_file("r");
    run["targets"] = json!(["elsewhere"]);
    store(&project, &run);
    assert_eq!(
        verified(&project),
        json!({ "ok": false, "state": "changed", "changedAfterIndex": 0 })
    );
}

#[trace("FR-013-AC-7")]
#[test]
fn a_later_command_does_not_hide_the_change() {
    let project = waiting();
    let mut run = project.run_file("r");
    let last = run["events"].as_array().expect("events").len() - 1;
    // The gate is taken off by hand, and the run is then moved on as usual.
    run["gateConfig"] = json!({ "review->done": "full-auto" });
    store(&project, &run);
    let moved = project.flow(&["advance", "r", "done"]);
    assert_eq!(moved.code, 0, "{}{}", moved.out, moved.err);
    let expected = json!({ "ok": false, "state": "changed", "changedAfterIndex": last });
    assert_eq!(verified(&project), expected);
    let item = project.flow(&["add-item", "r", "note", "--item", r#"{"id":"n2"}"#]);
    assert_eq!(item.code, 0, "{}{}", item.out, item.err);
    assert_eq!(verified(&project), expected);
}

#[trace("FR-013-AC-6")]
#[test]
fn a_run_of_an_older_version_is_named_as_not_covered() {
    let project = Project::new();
    copy_tree(
        &repo().join("rust/tests/fixtures/ts-0.3.5"),
        &project.root(),
    );
    let verify = |json: bool| {
        let mut args = vec!["verify", "ts-auto", "--state-dir", "state"];
        args.extend(json.then_some("--json"));
        cli(&project.root(), &args)
    };
    let not_covered = "not covered, because its last event comes from an ix-flow";
    let human = verify(false);
    assert_eq!(human.code, 0);
    assert!(human
        .out
        .contains(&format!("chain: intact\nrun: {not_covered}")));
    let machine = verify(true);
    assert_eq!(machine.json()["data"], json!({ "ok": true }));
    assert!(machine.err.contains(not_covered), "{}", machine.err);

    // Its moves are in its log, so a changed phase is found there too.
    let path = "state/instances/ts-auto.json";
    let mut run: Value = serde_json::from_str(&project.read(path)).expect("run file");
    run["phase"] = json!("elsewhere");
    project.write(path, &run.to_string());
    assert_eq!(verify(true).json()["data"]["state"], "changed");
    assert_eq!(verify(true).code, 1);
}

/// The members that Engineering Assurance knows of an approved gate. It refuses
/// an event with another one.
const APPROVED: [&str; 9] = [
    "token",
    "transitionKey",
    "from",
    "to",
    "kind",
    "issuedAt",
    "approver",
    "note",
    "acknowledgedAt",
];

#[trace("FR-013-AC-8", "FR-013-AC-7")]
#[test]
fn an_approval_keeps_the_members_that_other_programs_know() {
    for changed in [false, true] {
        let project = waiting();
        let mut run = project.run_file("r");
        let last = run["events"].as_array().expect("events").len() - 1;
        if changed {
            run["items"]["note"][0]["text"] = json!("three");
            store(&project, &run);
        }
        let token = run["openGates"][0]["token"].as_str().expect("token");
        let ack = project.flow(&["ack", "r", token, "--reviewer", "mira", "--note", "seen"]);
        assert_eq!(ack.code, 0, "{}{}", ack.out, ack.err);
        let mut run = project.run_file("r");
        let events = run["events"].as_array().expect("events");
        let at = events
            .iter()
            .position(|event| event["kind"] == "gate.acknowledged")
            .expect("an approval");
        let payload = events[at]["payload"].as_object().expect("payload");
        for name in payload.keys() {
            assert!(APPROVED.contains(&name.as_str()), "{changed}: {name}");
        }
        let kinds: Vec<&Value> = events[last + 1..].iter().map(|e| &e["kind"]).collect();
        if changed {
            assert_eq!(kinds, ["run.recorded", "gate.acknowledged", "run.recorded"]);
            let expected = json!({ "ok": false, "state": "changed", "changedAfterIndex": last });
            assert_eq!(verified(&project), expected);
            continue;
        }
        assert_eq!(kinds, ["gate.acknowledged", "run.recorded"]);
        assert_eq!(verified(&project), json!({ "ok": true }));

        // The approval is covered: another name in the run is found.
        run["satisfiedGates"][0]["approver"] = json!("somebody");
        store(&project, &run);
        assert_eq!(
            verified(&project),
            json!({ "ok": false, "state": "changed", "changedAfterIndex": last + 2 })
        );
    }
}

/// An approval is a gate event, which holds no digest. The event after it holds
/// the digest, so a log that ends with the approval was cut.
#[trace("FR-013-AC-9")]
#[test]
fn a_log_cut_back_to_an_approval_is_found() {
    let project = waiting();
    let run = project.run_file("r");
    let token = run["openGates"][0]["token"].as_str().expect("token");
    let ack = project.flow(&["ack", "r", token, "--reviewer", "mira", "--note", "seen"]);
    assert_eq!(ack.code, 0, "{}{}", ack.out, ack.err);
    let run = project.run_file("r");
    let changes: [(&str, Change); 5] = [
        ("nothing else", |_| {}),
        ("approver", |r| {
            r["satisfiedGates"][0]["approver"] = json!("somebody");
        }),
        ("answer", |r| {
            r["items"]["request"][0]["title"] = json!("Pump 5");
        }),
        ("item", |r| r["items"]["note"][0]["text"] = json!("three")),
        ("gate mode", |r| {
            r["gateConfig"] = json!({ "review->done": "full-auto" });
        }),
    ];
    for (name, change) in changes {
        let mut changed = run.clone();
        let events = changed["events"].as_array_mut().expect("events");
        events.pop();
        assert_eq!(
            events.last().expect("event")["kind"],
            "gate.acknowledged",
            "{name}"
        );
        let last = events.len() - 1;
        change(&mut changed);
        store(&project, &changed);
        let expected = json!({ "ok": false, "state": "changed", "changedAfterIndex": last });
        assert_eq!(verified(&project), expected, "{name}");
        assert_eq!(project.flow(&["verify", "r"]).code, 1, "{name}");
        let item = project.flow(&["add-item", "r", "note", "--item", r#"{"id":"n2"}"#]);
        assert_eq!(item.code, 0, "{name}: {}{}", item.out, item.err);
        assert_eq!(
            verified(&project),
            expected,
            "{name}, after another command"
        );
    }

    let mut emptied = run;
    emptied["events"] = json!([]);
    store(&project, &emptied);
    assert_eq!(
        verified(&project),
        json!({ "ok": false, "state": "changed" })
    );
    let human = project.flow(&["verify", "r"]);
    assert_eq!(human.code, 1);
    assert!(
        human
            .out
            .contains("run: CHANGED outside ix-flow, its event log is empty"),
        "{}",
        human.out
    );
}
