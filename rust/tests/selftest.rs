//! The tests that a release ships for `ix-flow selftest` (FR-025), and tests of
//! that command itself.
//!
//! A shipped test drives the program as another process, with nothing but its
//! own directory. `selftest-tests.txt` names them.
#![cfg(target_os = "linux")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_cli_kit::evidence_kit::{
    check_functions, parse_functions, require_noticed, wording_findings, SeededFault,
};
use ix_flow::selftest::SELF_TEST;
use ix_trace_rs::trace;
use serde_json::{json, Value};

const VARIABLE: &str = "IX_FLOW_SELFTEST_BINARY";
const LIST: &str = include_str!("../selftest-tests.txt");
const DEFINITION: &str = "name: change
version: '1'
initialPhase: asked
phases: [{ name: asked }, { name: review }, { name: done, terminal: true }]
itemSchemas: { request: {} }
interviews:
  request:
    itemType: request
    completenessRule: all_required
    questions:
      - { key: reason, prompt: Why?, type: text, required: true }
transitions:
  - { from: asked, to: review, defaultGate: auto, invariants: ['interview.complete:request'] }
  - { from: review, to: done, defaultGate: hitl }
";

/// An edit of a run file by hand.
type Change = fn(&mut Value);

/// The program under test: the one a self-test run names, else the built one.
fn program() -> PathBuf {
    std::env::var_os(VARIABLE).map_or_else(|| env!("CARGO_BIN_EXE_ix-flow").into(), PathBuf::from)
}

/// The program in a directory of its own.
struct Place(tempfile::TempDir);

impl Place {
    fn empty() -> Self {
        Self(tempfile::tempdir().expect("a directory"))
    }

    /// With the workflow above and the run `r` at its first step.
    fn with_run() -> Self {
        let place = Self::empty();
        let skill = place.0.path().join("skill");
        fs::create_dir_all(skill.join("workflows/w")).expect("directories");
        let about = "---\nname: s\nmetadata:\n  ix-flow-workflows: ./workflows\n---\n# s\n";
        fs::write(skill.join("SKILL.md"), about).expect("a file");
        fs::write(skill.join("workflows/w/def.yaml"), DEFINITION).expect("a file");
        let created = place.flow(&["run", "--path", "skill", "--id", "r"]);
        assert_eq!(created["ok"], true, "{created}");
        place
    }

    /// With the run `r` at the step that a person has to approve.
    fn in_review() -> Self {
        let place = Self::with_run();
        place.answer();
        assert_eq!(place.flow(&["advance", "r", "review"])["ok"], true);
        place
    }

    fn start(&self, arguments: &[&str]) -> Output {
        Command::new(program())
            .args(arguments)
            .current_dir(self.0.path())
            .env("HOME", self.0.path())
            .env_remove("IX_FLOW_STATE_DIR")
            .env_remove("IX_FLOW_CONFIG_ROOT")
            .output()
            .expect("the program starts")
    }

    /// The JSON answer of one command.
    fn flow(&self, arguments: &[&str]) -> Value {
        let mut all = arguments.to_vec();
        all.extend(["--state-dir", "flows", "--json"]);
        let output = self.start(&all);
        serde_json::from_slice(&output.stdout).expect("one JSON answer")
    }

    fn answer(&self) {
        let answers = r#"{"reason":"A worn part"}"#;
        let recorded = self.flow(&["record-answers", "r", "request", "--answers", answers]);
        assert_eq!(recorded["ok"], true, "{recorded}");
    }

    fn phase(&self) -> Value {
        self.flow(&["status", "r"])["current_phase"].clone()
    }

    fn file(&self) -> PathBuf {
        self.0.path().join("flows/instances/r.json")
    }

    fn stored(&self) -> Value {
        serde_json::from_slice(&fs::read(self.file()).expect("the run file")).expect("JSON")
    }
}

fn shipped() -> Vec<&'static str> {
    LIST.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once(' '))
        .map(|(_, test)| test)
        .collect()
}

/// `test` has to pass on the program and to fail, with `because` in its report,
/// on `script`, in which `$REAL` is the program.
fn noticed(test: &str, because: &str, script: &str) {
    let result = require_noticed(&SeededFault {
        program: &program(),
        program_variable: VARIABLE,
        test,
        because,
        script,
    });
    assert_eq!(result, Ok(()));
}

#[trace("FR-025-AC-1")]
#[test]
fn the_list_names_every_shipped_test() {
    let output = Place::empty().start(&["selftest", "--list"]);
    assert!(output.status.success());
    let names = String::from_utf8(output.stdout).expect("text");
    assert_eq!(names.lines().collect::<Vec<_>>(), shipped());
}

#[trace("FR-025-AC-5")]
#[test]
fn a_list_that_drops_tests_is_noticed() {
    noticed(
        "the_list_names_every_shipped_test",
        "assertion `left == right` failed",
        r#"[ "$1" = selftest ] || exec "$REAL" "$@"
"$REAL" "$@" | head -n 2"#,
    );
}

#[trace("FR-023-AC-15")]
#[test]
fn the_version_is_one_that_programs_can_read() {
    let output = Place::empty().start(&["--version"]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).expect("text");
    let version = text.strip_suffix('\n').expect("one line");
    let core = version.split(['-', '+']).next().unwrap_or_default();
    let numbers: Vec<_> = core.split('.').map(str::parse::<u64>).collect();
    assert!(
        numbers.len() == 3 && numbers.iter().all(Result::is_ok),
        "{version}"
    );
}

#[trace("FR-005-AC-1", "FR-005-AC-2")]
#[test]
fn a_run_moves_only_along_a_declared_step() {
    let place = Place::with_run();
    let skipped = place.flow(&["advance", "r", "done"]);
    assert_eq!(skipped["ok"], false, "a step that is not declared");
    assert_eq!(skipped["error"]["code"], "transition_not_found");
    assert_eq!(place.phase(), "asked");
    place.answer();
    assert_eq!(place.flow(&["advance", "r", "review"])["ok"], true);
    assert_eq!(place.phase(), "review");
}

#[trace("FR-025-AC-5")]
#[test]
fn a_step_that_was_never_declared_is_noticed() {
    noticed(
        "a_run_moves_only_along_a_declared_step",
        "a step that is not declared",
        r#"[ "$1" = advance ] || exec "$REAL" "$@"
exec "$REAL" status "$2" --state-dir flows --json"#,
    );
}

#[trace("FR-006-AC-1", "FR-006-AC-2", "FR-006-AC-3", "FR-006-AC-4")]
#[test]
fn a_gate_waits_until_somebody_approves() {
    let place = Place::in_review();
    let waiting = place.start(&["advance", "r", "done", "--state-dir", "flows", "--json"]);
    assert!(waiting.status.success());
    let waiting: Value = serde_json::from_slice(&waiting.stdout).expect("JSON");
    assert_eq!(waiting["state"], "gate_deferred", "the gate has to wait");
    assert_eq!(place.phase(), "review");
    let token = waiting["open_gates"][0]["token"].as_str().expect("a token");
    let wrong = place.flow(&["ack", "r", "ack_other", "--reviewer", "somebody"]);
    assert_eq!(wrong["error"]["code"], "gate_token_invalid", "{wrong}");
    assert_eq!(
        place.flow(&["advance", "r", "done"])["state"],
        "gate_deferred"
    );
    assert_eq!(
        place.flow(&["ack", "r", token, "--reviewer", "somebody"])["ok"],
        true
    );
    assert_eq!(place.flow(&["advance", "r", "done"])["ok"], true);
    assert_eq!(place.phase(), "done");
}

#[trace("FR-025-AC-5")]
#[test]
fn a_gate_that_opens_by_itself_is_noticed() {
    noticed(
        "a_gate_waits_until_somebody_approves",
        "the gate has to wait",
        r#"[ "$1" = run ] || exec "$REAL" "$@"
exec "$REAL" "$@" --gate-mode full-auto"#,
    );
}

#[trace("FR-005-AC-3", "FR-007-AC-1")]
#[test]
fn a_step_waits_for_the_required_answers() {
    let place = Place::with_run();
    let early = place.flow(&["advance", "r", "review"]);
    assert_eq!(early["ok"], false, "an answer is missing");
    assert_eq!(early["error"]["code"], "transition_invariant_failed");
    assert_eq!(place.phase(), "asked");
    place.answer();
    assert_eq!(place.flow(&["advance", "r", "review"])["ok"], true);
}

#[trace("FR-025-AC-5")]
#[test]
fn an_answer_that_nobody_gave_is_noticed() {
    noticed(
        "a_step_waits_for_the_required_answers",
        "an answer is missing",
        r#"if [ "$1" = advance ]; then
"$REAL" record-answers "$2" request --answers '{"reason":"x"}' --state-dir flows > /dev/null
fi
exec "$REAL" "$@""#,
    );
}

#[trace("FR-013-AC-2", "FR-013-AC-3", "FR-013-AC-5")]
#[test]
fn a_run_changed_by_hand_is_found() {
    let place = Place::in_review();
    assert_eq!(place.flow(&["verify", "r"])["data"]["ok"], true);
    let whole = place.stored();
    let changes: [(&str, Change); 4] = [
        ("the step", |run| run["phase"] = json!("done")),
        ("an answer", |run| {
            run["items"]["request"][0]["reason"] = json!("Another");
        }),
        ("a cut log", |run| {
            run["events"].as_array_mut().expect("events").pop();
        }),
        ("an old event", |run| {
            run["events"][1]["payload"]["itemId"] = json!("other");
        }),
    ];
    for (name, change) in changes {
        let mut run = whole.clone();
        change(&mut run);
        fs::write(place.file(), run.to_string()).expect("a file");
        let output = place.start(&["verify", "r", "--state-dir", "flows", "--json"]);
        let answer: Value = serde_json::from_slice(&output.stdout).expect("JSON");
        assert_eq!(answer["data"]["ok"], false, "{name} was changed");
        assert_eq!(output.status.code(), Some(1), "{name}");
    }
}

#[trace("FR-025-AC-5")]
#[test]
fn a_check_that_always_passes_is_noticed() {
    noticed(
        "a_run_changed_by_hand_is_found",
        "the step was changed",
        r#"[ "$1" = verify ] || exec "$REAL" "$@"
printf '{"ok":true,"data":{"ok":true}}\n'"#,
    );
}

#[trace("FR-012-AC-1", "FR-021-AC-2")]
#[test]
fn a_run_is_kept_between_commands() {
    let place = Place::in_review();
    let before = place.stored();
    let again = place.flow(&["run", "--path", "skill", "--id", "r"]);
    assert_eq!(again["ok"], false, "the id is taken");
    assert_eq!(again["error"]["code"], "state_version_mismatch");
    assert_eq!(place.stored(), before);
    assert_eq!(place.phase(), "review");
}

#[trace("FR-025-AC-5")]
#[test]
fn a_run_that_is_overwritten_is_noticed() {
    noticed(
        "a_run_is_kept_between_commands",
        "the id is taken",
        r#"[ "$1" = run ] && rm -f flows/instances/r.json
exec "$REAL" "$@""#,
    );
}

/// This executable as the installed runner below `cache`.
fn install(cache: &Path) {
    let directory = cache
        .join("ix-flow/selftest")
        .join(format!("v{}", SELF_TEST.version))
        .join(SELF_TEST.target);
    fs::create_dir_all(&directory).expect("directories");
    let runner = std::env::current_exe().expect("this executable");
    std::os::unix::fs::symlink(runner, directory.join("selftest")).expect("a link");
}

fn self_test(place: &Place, arguments: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ix-flow"));
    command.arg("selftest").args(arguments);
    command.current_dir(place.0.path());
    command.env("IX_FLOW_SELFTEST_CACHE_DIR", place.0.path().join("cache"));
    command.output().expect("the program starts")
}

#[trace("FR-025-AC-2", "FR-025-AC-4")]
#[test]
fn a_run_of_the_shipped_tests_writes_the_record_and_the_kit() {
    let place = Place::empty();
    install(&place.0.path().join("cache"));
    let output = self_test(&place, &["--run", "--out", "run.json", "--kit", "kit.md"]);
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_eq!(output.status.code(), Some(0), "{printed}{output:?}");
    let record = fs::read(place.0.path().join("run.json")).expect("the record");
    let record: Value = serde_json::from_slice(&record).expect("JSON");
    assert_eq!(record["toolVersion"], SELF_TEST.version);
    let ran: Vec<_> = record["results"]
        .as_array()
        .expect("results")
        .iter()
        .map(|result| {
            assert_eq!(result["status"], "pass", "{result}");
            result["id"].as_str().expect("an id").to_owned()
        })
        .collect();
    assert_eq!(ran, shipped());
    let kit = fs::read_to_string(place.0.path().join("kit.md")).expect("the kit");
    assert!(!kit.contains("| fail |") && !kit.contains("| not run |"));
    assert!(kit.contains("The workflow runner for work that agents and people do together"));
    assert_eq!(wording_findings(&kit), Vec::<String>::new());
}

#[trace("FR-025-AC-3")]
#[test]
fn a_run_that_cannot_start_writes_nothing() {
    let place = Place::empty();
    for (arguments, message) in [
        (
            &["--run", "--out", "run.json"][..],
            "no self-test runner is installed",
        ),
        (
            &["--run", "--out", "run.json", "--case", "other"],
            "unknown self-test other",
        ),
        (&["--run"], "requires --out"),
        (&["--run", "--out="], "must not be empty"),
        (&["--run", "--list"], "either --list or --run"),
        (&[], "either --list or --run"),
        (&["--list", "--out", "run.json"], "belong to selftest --run"),
        (&["--list", "r"], "unexpected argument"),
    ] {
        let output = self_test(&place, arguments);
        let error = String::from_utf8_lossy(&output.stderr).into_owned();
        assert_eq!(output.status.code(), Some(3), "{arguments:?}: {error}");
        assert!(error.contains(message), "{arguments:?}: {error}");
        assert!(!place.0.path().join("run.json").exists(), "{arguments:?}");
    }
}

#[trace("FR-025-AC-4")]
#[test]
fn the_function_list_fits_the_shipped_tests() {
    let functions = parse_functions(SELF_TEST.functions).expect("the function list");
    let checked = check_functions(&functions, SELF_TEST.cases);
    assert!(checked.is_ok(), "{checked:?}");
}

#[trace("FR-025-AC-5")]
#[test]
fn every_shipped_test_fails_against_a_program_that_does_nothing() {
    let runner = std::env::current_exe().expect("this executable");
    for nothing in ["/bin/true", "/bin/false"] {
        let output = Command::new(&runner)
            .arg("--exact")
            .args(shipped())
            .env(VARIABLE, nothing)
            .output()
            .expect("the tests start");
        let report = String::from_utf8_lossy(&output.stdout);
        for test in shipped() {
            let failed = format!("test {test} ... FAILED");
            assert!(
                report.contains(&failed),
                "{test} against {nothing}: {report}"
            );
        }
    }
}
