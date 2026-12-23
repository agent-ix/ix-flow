//! Skill loading, invariants, interviews, templates and external providers.

mod common;

use common::{repo, Project, Run};
use ix_trace_rs::trace;
use serde_json::{json, Value};

const PLAIN: &str = r#"
name: w
version: "1"
initialPhase: open
phases: [{ name: open }, { name: closed, terminal: true }]
transitions: [{ from: open, to: closed }]
"#;

fn create(project: &Project) -> Value {
    project.flow_json(&["run", "--path", "skill", "--id", "r"])
}

#[trace(
    "FR-016-AC-2",
    "FR-016-AC-3",
    "FR-016-AC-4",
    "FR-016-AC-5",
    "FR-016-AC-6"
)]
#[test]
fn skill_declarations_are_checked() {
    for (frontmatter, ok) in [
        ("metadata:\n  ix-flow-workflows: ./workflows\n", true),
        ("contributes:\n  workflows: ./workflows\n", true),
        (
            "metadata:\n  ix-flow-workflows: ./workflows\ncontributes:\n  workflows: ./workflows\n",
            true,
        ),
        (
            "metadata:\n  ix-flow-workflows: ./workflows\ncontributes:\n  workflows: ./other\n",
            false,
        ),
        ("name: none\n", false),
        (
            "metadata:\n  ix-flow-workflows: \"\"\ncontributes:\n  workflows: ./workflows\n",
            false,
        ),
        (
            "metadata:\n  ix-flow-workflows: ../skill/workflows\n",
            false,
        ),
        ("metadata:\n  ix-flow-workflows: /tmp\n", false),
    ] {
        let project = Project::new();
        project.skill(PLAIN);
        project.write("skill/SKILL.md", &format!("---\n{frontmatter}---\n"));
        let result = create(&project);
        assert_eq!(result["ok"], ok, "{frontmatter}: {result}");
        if !ok {
            assert_eq!(result["error"]["code"], "skill_format_invalid");
        }
    }
}

#[cfg(unix)]
#[trace("FR-016-AC-6")]
#[test]
fn a_workflow_linked_from_outside_is_refused() {
    let project = Project::new();
    project.skill(PLAIN);
    project.write("elsewhere/def.yaml", PLAIN);
    std::os::unix::fs::symlink(
        project.root().join("elsewhere"),
        project.root().join("skill/workflows/linked"),
    )
    .expect("symlink");
    assert_eq!(create(&project)["error"]["code"], "skill_format_invalid");
}

#[trace(
    "FR-014-AC-2",
    "FR-014-AC-3",
    "FR-014-AC-4",
    "FR-014-AC-5",
    "FR-008-AC-4"
)]
#[test]
fn invalid_definitions_are_refused() {
    for change in [
        ("initialPhase: open", "initialPhase: gone"),
        ("to: closed }", "to: gone }"),
        ("to: closed }", "to: closed, extra: 1 }"),
        ("to: closed }", "to: closed }, { from: open, to: closed }"),
        ("version: \"1\"", "version: 1.0"),
        (
            "version: \"1\"",
            "version: \"1\"\nsystemOwnedItemTypes: [x]",
        ),
        (
            "version: \"1\"",
            "version: \"1\"\nrecipes: { a: { steps: [{ command: shell, run: ls }] } }",
        ),
        (
            "version: \"1\"",
            "version: \"1\"\nrecipes: { a: { steps: [{ command: add-item, type: t }] } }",
        ),
    ] {
        let project = Project::new();
        project.skill(&PLAIN.replace(change.0, change.1));
        let result = create(&project);
        assert_eq!(
            result["error"]["code"], "definition_schema_invalid",
            "{}: {result}",
            change.1
        );
    }
    let project = Project::new();
    project.skill("name: [unclosed");
    assert_eq!(
        create(&project)["error"]["code"],
        "definition_yaml_parse_failed"
    );
}

#[trace("FR-023-AC-6", "FR-016-AC-7")]
#[test]
fn a_skill_with_a_javascript_invariant_module_is_refused() {
    for name in ["invariants.js", "invariants.py"] {
        let project = Project::new();
        project.skill(PLAIN);
        project.write(&format!("skill/scripts/{name}"), "\n");
        assert_eq!(
            create(&project)["error"]["code"],
            "skill_script_unsupported"
        );
    }
}

#[trace("FR-015-AC-1", "FR-015-AC-3", "FR-015-AC-4")]
#[test]
fn built_in_invariants_gate_transitions() {
    let project = Project::new();
    project.skill(&PLAIN.replace("to: closed }", "to: closed, invariants: [acyclic] }"));
    create(&project);
    for link in [r#"{"from":"a","to":"b"}"#, r#"{"source":"b","target":"a"}"#] {
        project.flow(&["link-items", "r", "--link", link]);
    }
    let blocked = project.flow_json(&["advance", "r", "closed"]);
    assert_eq!(blocked["state"], "invariant_failed");
    assert_eq!(
        blocked["error"]["details"]["invariantCode"],
        "dependency_cycle"
    );

    for name in ["has_note", "constructor"] {
        let project = Project::new();
        project.skill(&PLAIN.replace(
            "to: closed }",
            &format!("to: closed, invariants: [{name}] }}"),
        ));
        create(&project);
        assert_eq!(
            project.flow_json(&["advance", "r", "closed"])["error"]["code"],
            "transition_invariant_unregistered"
        );
    }
}

#[trace("FR-007-AC-3", "FR-007-AC-5")]
#[test]
fn answers_are_typed_and_raise_follow_ups() {
    let project = Project::new();
    project.skill(
        r#"
name: w
version: "1"
initialPhase: a
phases: [{ name: a }, { name: b }, { name: c }]
transitions:
  - { from: a, to: b }
  - { from: b, to: c, invariants: ["interview.complete:i"] }
itemSchemas: { t: {} }
interviews:
  i:
    itemType: t
    questions:
      - { key: kind, prompt: "Kind?", type: enum, options: [x, y], required: true }
      - { key: why, prompt: "Why?", type: text, required: false, followUpIf: empty }
      - { key: all, prompt: "All?", type: "list<text>", required: false, minItems: 2 }
"#,
    );
    create(&project);
    for (answers, code) in [
        (r#"{"other":1}"#, "interview_answer_unknown_key"),
        (r#"{"kind":1}"#, "interview_answer_type_invalid"),
        (r#"{"kind":"z"}"#, "interview_answer_enum_invalid"),
        (r#"{"all":["a"]}"#, "interview_answer_min_items"),
    ] {
        let result = project.flow_json(&["record-answers", "r", "i", "--answers", answers]);
        assert_eq!(result["error"]["code"], code);
    }
    project.flow(&["record-answers", "r", "i", "--answers", r#"{"kind":"x"}"#]);
    let advanced = project.flow(&["advance", "r", "b"]);
    assert!(
        advanced.out.contains("follow-up (i.why): Why?"),
        "{}",
        advanced.out
    );
}

const TEMPLATED: &str = r#"
name: w
version: "1"
initialPhase: open
phases: [{ name: open }, { name: closed }]
transitions: [{ from: open, to: closed }, { from: closed, to: open }]
artifactTemplates:
  note: { source: templates/note.md, target: "out/${instance.id}.md", phase: closed }
"#;

fn templated(body: &str) -> Project {
    let project = Project::new();
    project.skill(TEMPLATED);
    project.write("skill/templates/note.md", body);
    create(&project);
    project
}

#[trace("FR-010-AC-1", "FR-010-AC-2", "FR-010-AC-3")]
#[test]
fn a_template_renders_on_phase_entry_and_is_not_rewritten() {
    let project = templated("# ${instance.id} [x](./a.png)\n");
    let first = project.flow_json(&["advance", "r", "closed"]);
    assert_eq!(
        project.read("out/r.md"),
        "# r [x](../skill/templates/a.png)\n"
    );
    let record = first["data"]["artifacts"][0].clone();
    project.write("out/r.md", "edited");
    project.flow(&["advance", "r", "open"]);
    let second = project.flow_json(&["advance", "r", "closed"]);
    assert_eq!(second["data"]["artifacts"], json!([record]));
    assert_eq!(project.read("out/r.md"), "edited");
}

#[trace("FR-010-AC-4")]
#[test]
fn a_template_cannot_leave_the_project_or_name_unknown_values() {
    for body in ["${env.HOME}", "${instance.missing}", "${instance}"] {
        let project = templated(body);
        let result = project.flow_json(&["advance", "r", "closed"]);
        assert_eq!(result["error"]["code"], "template_render_failed", "{body}");
    }
    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().expect("temporary directory");
        let project = templated("x");
        std::os::unix::fs::symlink(outside.path(), project.root().join("out")).expect("symlink");
        let result = project.flow_json(&["advance", "r", "closed"]);
        assert_eq!(result["error"]["code"], "template_path_invalid");
        assert!(!outside.path().join("r.md").exists());
    }
}

/// A skill whose invariants are answered by the fixture provider the
/// TypeScript tests use.
fn provided(mode: &str, command: &str, invariants: &str) -> (Project, Run) {
    let project = Project::new();
    project.skill(&PLAIN.replace(
        "to: closed }",
        &format!("to: closed, invariants: {invariants} }}"),
    ));
    let fixture = repo().join("tests/fixtures/external-invariant-provider.mjs");
    let args = json!([
        fixture,
        mode,
        project.root().join("count"),
        project.root().join("request.json"),
        "$(touch marker)",
    ]);
    project.write(
        "skill/SKILL.md",
        &format!(
            "---\nmetadata:\n  ix-flow-workflows: ./workflows\n  ix-flow-invariant-provider:\n    command: {command}\n    args: {args}\n    request-protocol: test.invariant-request/v1\n    result-protocol: test.invariant-result/v1\n    invariants: [external.pass, external.fail]\n---\n"
        ),
    );
    create(&project);
    let run = project.flow(&["advance", "r", "closed", "--json"]);
    (project, run)
}

#[trace("FR-022-AC-1", "FR-022-AC-2", "FR-022-AC-7", "FR-022-AC-9")]
#[test]
fn one_provider_process_answers_the_ordered_batch() {
    let (project, run) = provided(
        "ok",
        "node",
        "[\"external.pass:a\", external.fail, \"external.pass:a\"]",
    );
    let error = &run.json()["error"];
    assert_eq!(error["details"]["invariantCode"], "external_denied");
    assert_eq!(project.read("count"), "invoked\n");
    let request: Value = serde_json::from_str(&project.read("request.json")).expect("request");
    assert_eq!(
        request["invariants"],
        json!(["external.pass:a", "external.fail"])
    );
    assert_eq!(
        request["run"],
        json!({"instance_id":"r","state_version":0,"state":"open","transition_key":"open->closed"})
    );
    assert_eq!(project.read("request.json.args"), "[\"$(touch marker)\"]");
    assert!(!project.root().join("skill/marker").exists());
}

#[trace("FR-022-AC-5", "FR-022-AC-6", "FR-022-AC-8")]
#[test]
fn provider_failures_are_distinct() {
    for (mode, command, code) in [
        (
            "ok",
            "ix-flow-no-such-provider",
            "invariant_provider_spawn_failed",
        ),
        ("crash", "node", "invariant_provider_crashed"),
        ("nonzero", "node", "invariant_provider_exit_nonzero"),
        ("timeout", "node", "invariant_provider_timeout"),
        ("oversized", "node", "invariant_provider_output_oversized"),
        ("malformed", "node", "invariant_provider_output_malformed"),
        (
            "missing-outcome",
            "node",
            "invariant_provider_output_malformed",
        ),
        (
            "wrong-protocol",
            "node",
            "invariant_provider_protocol_mismatch",
        ),
        (
            "unknown-invariant",
            "node",
            "invariant_provider_unknown_invariant",
        ),
    ] {
        let (_project, run) = provided(mode, command, "[external.pass]");
        assert_eq!(run.json()["error"]["code"], code, "{mode}");
    }
    let (project, run) = provided("ok", "node", "[not.registered]");
    assert_eq!(
        run.json()["error"]["code"],
        "transition_invariant_unregistered"
    );
    assert!(!project.root().join("count").exists());
}
