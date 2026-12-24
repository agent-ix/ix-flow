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
        (
            "transitions: [{ from: open, to: closed }]",
            "transitions: [[open, closed]]",
        ),
        (
            "phases: [{ name: open }, { name: closed, terminal: true }]",
            "phases: [[open, false], [closed, true]]",
        ),
        (
            "version: \"1\"",
            "version: \"1\"\nrecipes: { a: { steps: [[advance, closed]] } }",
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

#[trace("FR-016-AC-7")]
#[test]
fn a_skill_with_a_python_invariant_module_is_refused() {
    let project = Project::new();
    project.skill(PLAIN);
    project.write("skill/scripts/invariants.py", "\n");
    assert_eq!(
        create(&project)["error"]["code"],
        "skill_script_unsupported"
    );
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

#[trace("FR-023-AC-5", "FR-010-AC-4")]
#[test]
fn a_stored_id_that_is_no_file_name_renders_no_artifact() {
    let project = templated("# ${instance.id}\n");
    let path = "flows/instances/r.json";
    let mut run: Value = serde_json::from_str(&project.read(path)).expect("run file");
    // The target stays inside the project, so only the id check stops it.
    run["id"] = json!("sub/escaped");
    let held = run.to_string();
    project.write(path, &held);
    let result = project.flow_json(&["advance", "r", "closed"]);
    assert_eq!(result["error"]["code"], "instance_id_invalid", "{result}");
    assert!(!project.root().join("out/sub/escaped.md").exists());
    assert_eq!(project.read(path), held);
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

/// Declares a provider that prints `body` whatever it is asked.
fn echoing(body: &str) -> (Project, Value) {
    let project = Project::new();
    project.skill(&PLAIN.replace("to: closed }", "to: closed, invariants: [external.pass] }"));
    let args = json!([repo().join("rust/tests/fixtures/echo-provider.mjs"), body]);
    project.write(
        "skill/SKILL.md",
        &format!(
            "---\nmetadata:\n  ix-flow-workflows: ./workflows\n  ix-flow-invariant-provider:\n    command: node\n    args: {args}\n    request-protocol: q/v1\n    result-protocol: r/v1\n    invariants: [external.pass]\n---\n"
        ),
    );
    create(&project);
    let advanced = project.flow_json(&["advance", "r", "closed"]);
    (project, advanced)
}

#[trace("FR-022-AC-6")]
#[test]
fn a_provider_result_must_be_made_of_objects() {
    for body in [
        r#"["TOTALLY/WRONG",[["passed","external.pass"]]]"#,
        r#"["r/v1",[["passed","external.pass"]]]"#,
        r#"{"protocol":"r/v1","outcomes":[["passed","external.pass"]]}"#,
        r#"{"outcomes":[{"invariant":"external.pass","status":"passed"}]}"#,
    ] {
        let (project, advanced) = echoing(body);
        assert_eq!(
            advanced["error"]["code"], "invariant_provider_output_malformed",
            "{body}: {advanced}"
        );
        assert_eq!(project.run_file("r")["phase"], "open", "{body}");
    }
    let passing =
        r#"{"protocol":"r/v1","outcomes":[{"invariant":"external.pass","status":"passed"}]}"#;
    assert_eq!(echoing(passing).1["current_phase"], "closed");
}

#[trace("FR-022-AC-3", "FR-022-AC-4")]
#[test]
fn a_bad_or_conflicting_provider_declaration_is_refused() {
    let good =
        "{ command: node, args: [], request-protocol: q, result-protocol: r, invariants: [a] }";
    let declare = |declaration: &str, module: bool| {
        let project = Project::new();
        project.skill(PLAIN);
        project.write(
            "skill/SKILL.md",
            &format!(
                "---\nmetadata:\n  ix-flow-workflows: ./workflows\n  ix-flow-invariant-provider: {declaration}\n---\n"
            ),
        );
        if module {
            project.write("skill/scripts/invariants.js", "\n");
        }
        create(&project)
    };
    assert_eq!(declare(good, false)["ok"], true);
    assert_eq!(
        declare(good, true)["error"]["code"],
        "skill_invariant_provider_conflict"
    );
    for bad in [
        good.replace("command: node, ", ""),
        good.replace("command: node, ", "command: node, extra: 1, "),
        good.replace("invariants: [a]", "invariants: [a, a]"),
        "[node, [], q, r, [a]]".to_owned(),
    ] {
        let result = declare(&bad, false);
        assert_eq!(
            result["error"]["code"], "skill_format_invalid",
            "{bad}: {result}"
        );
    }
}

fn gated_by(invariant: &str, rule: &str) -> Project {
    let project = Project::new();
    project.skill(&format!(
        r#"
name: w
version: "1"
initialPhase: open
phases: [{{ name: open }}, {{ name: closed }}]
transitions: [{{ from: open, to: closed, invariants: ["{invariant}"] }}]
itemSchemas: {{ t: {{}} }}
interviews:
  i:
    itemType: t
    completenessRule: "{rule}"
    questions:
      - {{ key: a, prompt: "A?", type: text, required: false }}
      - {{ key: b, prompt: "B?", type: text, required: false }}
"#
    ));
    create(&project);
    project
}

fn blocked_by(project: &Project) -> Value {
    project.flow_json(&["advance", "r", "closed"])["error"]["details"]["invariantCode"].clone()
}

#[trace("FR-015-AC-1", "FR-007-AC-2", "FR-015-AC-4")]
#[test]
fn open_questions_and_completeness_rules_gate_transitions() {
    let project = gated_by("no_open_questions", "all_required");
    let mut run = project.run_file("r");
    run["openQuestions"] = json!(["why?"]);
    project.write("flows/instances/r.json", &run.to_string());
    assert_eq!(blocked_by(&project), "open_questions_remain");

    // A lone surrogate is one UTF-16 unit; `json!` cannot hold one.
    run["openQuestions"] = json!("lone");
    let text = run.to_string().replace(r#""lone""#, r#""\ud800""#);
    project.write("flows/instances/r.json", &text);
    let blocked = project.flow_json(&["advance", "r", "closed"]);
    assert_eq!(blocked["error"]["details"]["invariantDetails"]["count"], 1);

    let project = gated_by("interview.complete:i", "min_count:2");
    let answer = |answers: &str| {
        project.flow(&["record-answers", "r", "i", "--answers", answers, "--merge"]);
    };
    answer(r#"{"a":"x"}"#);
    assert_eq!(blocked_by(&project), "invariant_interview_incomplete");
    answer(r#"{"b":"y"}"#);
    assert_eq!(
        project.flow_json(&["advance", "r", "closed"])["current_phase"],
        "closed"
    );

    for (rule, code) in [
        ("custom_invariant:no_open_questions", Value::Null),
        ("custom_invariant:nobody", json!("invariant_custom_unknown")),
    ] {
        let project = gated_by("interview.complete:i", rule);
        project.flow(&["record-answers", "r", "i", "--answers", r#"{"a":"x"}"#]);
        assert_eq!(blocked_by(&project), code, "{rule}");
    }
}

#[trace("FR-009-AC-1", "FR-019-AC-1", "FR-020-AC-1", "FR-007-AC-1")]
#[test]
fn arguments_can_come_from_files() {
    let project = gated_by("acyclic", "all_required");
    project.write("item.json", r#"{"id":"n","v":1}"#);
    project.write("patch.json", r#"{"v":2}"#);
    project.write("link.json", r#"{"from":"a","to":"b"}"#);
    project.write("answers.json", r#"{"a":"x"}"#);
    let file = |name: &str| project.root().join(name).to_string_lossy().into_owned();
    let (item, patch) = (file("item.json"), file("patch.json"));
    let (link, answers) = (file("link.json"), file("answers.json"));
    for args in [
        &["add-item", "r", "t", "--item-file", &item][..],
        &["update-item", "r", "t", "n", "--patch-file", &patch],
        &["link-items", "r", "--link-file", &link],
        &["record-answers", "r", "i", "--answers-file", &answers],
    ] {
        let result = project.flow_json(args);
        assert_eq!(result["ok"], true, "{args:?}: {result}");
    }
    let run = project.run_file("r");
    assert_eq!(run["items"]["t"][0]["v"], 2);
    assert_eq!(run["links"][0]["to"], "b");
}

fn created_from(definition: &str) -> (Project, Value) {
    let project = Project::new();
    project.skill(definition);
    let result = create(&project);
    (project, result)
}

fn hash_of(definition: &str) -> Value {
    let (project, result) = created_from(definition);
    assert_eq!(result["ok"], true, "{definition}: {result}");
    project.run_file("r")["defHash"].clone()
}

#[trace("FR-023-AC-1")]
#[test]
fn a_byte_order_mark_and_the_bare_tag_load_as_typescript_loads_them() {
    for definition in [PLAIN.to_owned(), format!("# c{PLAIN}")] {
        assert_eq!(hash_of(&format!("\u{feff}{definition}")), hash_of(PLAIN));
    }
    let tagged = format!("{PLAIN}itemSchemas: {{ t: {{ a: ! 010, b: ! [010] }} }}\n");
    let spelled = format!("{PLAIN}itemSchemas: {{ t: {{ a: \"010\", b: [10] }} }}\n");
    assert_eq!(hash_of(&tagged), hash_of(&spelled));
}

#[trace("FR-023-AC-1")]
#[test]
fn aliases_are_limited_as_the_typescript_library_limits_them() {
    let aliases = |name: &str, count: usize| vec![format!("*{name}"); count].join(", ");
    let flat = |count| format!("a: &x 1, b: [{}]", aliases("x", count));
    let nested = |inner, outer| {
        format!(
            "a: &x 1, b: &y [{}], c: [{}]",
            aliases("x", inner),
            aliases("y", outer)
        )
    };
    for (schema, ok) in [
        (flat(99), true),
        (flat(100), false),
        (nested(9, 9), true),
        (nested(9, 10), false),
    ] {
        let definition = format!("{PLAIN}itemSchemas: {{ t: {{ {schema} }} }}\n");
        let (_project, result) = created_from(&definition);
        assert_eq!(result["ok"], ok, "{schema}: {result}");
        if !ok {
            assert_eq!(result["error"]["code"], "definition_yaml_parse_failed");
        }
    }
}
