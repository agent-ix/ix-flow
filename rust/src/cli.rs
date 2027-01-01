//! Argument parsing and output of the `ix-flow` command.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use ix_cli_kit::config::resolve;
use ix_cli_kit::streams::{emit_diagnostic, write_result, Diagnostics, Record};
use ix_cli_kit::version::SourceState;
use ix_cli_kit::Outcome;
use ix_trace_rs::implements;
use serde_json::Value;

use crate::definition::GateMode;
use crate::envelope::{Data, Envelope, RunState};
use crate::error::ErrorCode;
use crate::instance::TargetRef;
use crate::json;
use crate::jsv;
use crate::runner::{AckInput, CreateInput, Runner};
use crate::store::check_id;

const USAGE: &str = "ix-flow

Agent workflow runner for Agent IX harnesses.

Usage:
  ix-flow run <flow> [--path <skill-dir>] [--id <id>] [--name <name>] [--target <ref>...]
                     [--gate-mode <auto|hitl|full-auto>] [--gate <from>-><to>=<mode>...]
  ix-flow status <run-id>
  ix-flow progress <run-id>
  ix-flow resume <run-id>
  ix-flow advance <run-id> <phase>
  ix-flow ack <run-id> <token> [--reviewer <id>] [--kind <kind>] [--note <text>]
  ix-flow record-answers <run-id> <interview-id> (--answers <json> | --answers-file <path>) [--merge]
  ix-flow recipe <run-id> <recipe-name>
  ix-flow add-item <run-id> <type> (--item <json> | --item-file <path>)
  ix-flow update-item <run-id> <type> <item-id> (--patch <json> | --patch-file <path>)
  ix-flow link-items <run-id> (--link <json> | --link-file <path>)
  ix-flow verify <run-id>
  ix-flow history <run-id>
  ix-flow workflow <run-id> --operation <json>
  ix-flow hold <run-id> <cause> <condition>
  ix-flow resume-control <run-id> <hold-key>
  ix-flow cancel <run-id> <reason>
  ix-flow present <run-id> <gate-reference>
  ix-flow refuse <run-id> <gate-reference> <reason>
  ix-flow recover <run-id>

Governed coordinates: --request-key <key> --expected-revision <n> [--gate-compare <json>]
Governed commands require an enrolled owner.

Global flags:
  --json
  --state-dir <dir>       Defaults to ~/.ix/flows
  --config-root <dir>     Defaults to ~/.ix

Gate overrides apply to the run only; the definition is never modified. Use
--gate-mode full-auto to drive a hitl workflow unattended (each auto-cleared
gate is recorded as gate.auto_acked), and --gate to exempt single transitions:

  ix-flow run git-coder --gate-mode full-auto --gate 'implementing->committed=hitl'
";

const SWITCHES: &[&str] = &[
    "json",
    "merge",
    "help",
    "version",
    "provenance",
    "no-project-config",
];

const VALUE_FLAGS: &[&str] = &[
    "request-key",
    "expected-revision",
    "gate-compare",
    "operation",
    "path",
    "id",
    "name",
    "target",
    "gate",
    "gate-mode",
    "state-dir",
    "config-root",
    "reviewer",
    "kind",
    "note",
    "answers",
    "answers-file",
    "item",
    "item-file",
    "patch",
    "patch-file",
    "link",
    "link-file",
];

/// A failure reported on stderr with the status of its outcome.
struct CliError {
    outcome: Outcome,
    message: String,
}

fn usage(message: impl std::fmt::Display) -> CliError {
    CliError {
        outcome: Outcome::Invalid,
        message: format!("{message}\n\n{USAGE}"),
    }
}

#[derive(Default)]
struct Args {
    positionals: Vec<String>,
    switches: Vec<String>,
    values: HashMap<String, Vec<String>>,
    /// The first thing wrong with the line, reported unless help or the
    /// version was asked for.
    problem: Option<String>,
}

impl Args {
    fn has(&self, name: &str) -> bool {
        self.switches.iter().any(|s| s == name)
    }

    /// The last occurrence of a flag.
    fn value(&self, name: &str) -> Option<&str> {
        self.values.get(name)?.last().map(String::as_str)
    }

    fn all(&self, name: &str) -> &[String] {
        self.values.get(name).map_or(&[], Vec::as_slice)
    }
}

#[implements("FR-023-AC-4")]
fn parse(argv: Vec<OsString>) -> Result<Args, CliError> {
    let mut args = Args::default();
    let mut rest = argv
        .into_iter()
        .map(|a| {
            a.into_string()
                .map_err(|_| usage("arguments must be valid UTF-8"))
        })
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .peekable();
    while let Some(arg) = rest.next() {
        let problem = if let Some(flag) = arg.strip_prefix("--") {
            let (name, inline) = match flag.split_once('=') {
                Some((name, value)) => (name, Some(value.to_owned())),
                None => (flag, None),
            };
            if SWITCHES.contains(&name) {
                args.switches.push(name.to_owned());
                inline.map(|_| format!("--{name} takes no value"))
            } else if VALUE_FLAGS.contains(&name) {
                match inline.or_else(|| rest.next_if(|next| !next.starts_with('-'))) {
                    Some(value) => {
                        args.values.entry(name.to_owned()).or_default().push(value);
                        None
                    }
                    None => Some(format!("--{name} requires a value")),
                }
            } else {
                Some(format!("unknown flag --{name}"))
            }
        } else if arg.len() > 1 && arg.starts_with('-') {
            match arg.as_str() {
                "-h" => args.switches.push("help".to_owned()),
                "-v" => args.switches.push("version".to_owned()),
                _ => {
                    args.problem
                        .get_or_insert_with(|| format!("unknown flag {arg}"));
                }
            }
            None
        } else {
            args.positionals.push(arg);
            None
        };
        if args.problem.is_none() {
            args.problem = problem;
        }
    }
    Ok(args)
}

fn gate_mode(text: &str, flag: &str) -> Result<GateMode, CliError> {
    GateMode::parse(text).ok_or_else(|| {
        usage(format!(
            "{flag} must be one of auto, hitl, full-auto (got '{text}')"
        ))
    })
}

fn gate_overrides(args: &Args) -> Result<Vec<(String, GateMode)>, CliError> {
    args.all("gate")
        .iter()
        .map(|entry| {
            let malformed = || {
                usage(format!(
                    "--gate expects <from>-><to>=<mode> (got '{entry}')"
                ))
            };
            let (key, mode) = entry.rsplit_once('=').ok_or_else(malformed)?;
            let key = key.trim();
            if !key.contains("->") {
                return Err(malformed());
            }
            Ok((key.to_owned(), gate_mode(mode.trim(), "--gate")?))
        })
        .collect()
}

/// A JSON value from `--<key>` or the file named by `--<key>-file`.
#[implements("FR-007-AC-4")]
fn json_flag(args: &Args, key: &str, command: &str) -> Result<Value, CliError> {
    let label = format!("{command} --{key}");
    let text = match (args.value(key), args.value(&format!("{key}-file"))) {
        (Some(inline), _) => inline.to_owned(),
        (None, Some(path)) => std::fs::read_to_string(path)
            .map_err(|e| usage(format!("{label}-file could not be read: {path}: {e}")))?,
        (None, None) => return Err(usage(format!("{command} requires --{key} or --{key}-file"))),
    };
    json::parse_input(&text).map_err(|e| usage(format!("{label} is not valid JSON: {e}")))
}

/// Exactly `N` positionals after the command.
fn positionals<'a, const N: usize>(
    args: &'a Args,
    command: &str,
    shape: &str,
) -> Result<[&'a str; N], CliError> {
    let rest = args.positionals.get(1..).unwrap_or_default();
    if rest.len() > N {
        return Err(usage(format!("unexpected argument '{}'", rest[N])));
    }
    let found: Vec<&str> = rest
        .iter()
        .map(String::as_str)
        .filter(|s| !s.is_empty())
        .collect();
    found
        .try_into()
        .map_err(|_| usage(format!("{command} requires {shape}")))
}

struct Io<'a> {
    cwd: PathBuf,
    home: Option<PathBuf>,
    out: &'a mut dyn Write,
    err: &'a mut dyn Write,
    /// Offers a newer release, given the config root.
    offer: &'a mut dyn FnMut(&Path, &mut dyn Write),
}

/// Writes one result line. A reader that closed the pipe has what it wanted;
/// any other failure means the result was lost.
#[implements("FR-023-AC-14")]
fn result_line(sink: &mut dyn Write, text: &str) -> Result<(), CliError> {
    let mut sink = sink;
    match write_result(&mut sink, text).and_then(|()| sink.flush()) {
        Err(e) if e.kind() != ErrorKind::BrokenPipe => Err(CliError {
            outcome: Outcome::Internal,
            message: format!("cannot write the result: {e}"),
        }),
        _ => Ok(()),
    }
}

/// Writes a failure to the diagnostic stream. The exit status already reports
/// it, so a diagnostic that cannot be written changes nothing.
fn complain(sink: &mut dyn Write, message: &str) {
    let mut sink = sink;
    let _ = Record::error("error", message).write(Diagnostics::default(), &mut sink);
}

macro_rules! say {
    ($stream:expr, $($text:tt)*) => {
        result_line($stream, &format!($($text)*))?
    };
}

/// The exit status a result reports.
#[implements("FR-023-AC-7", "FR-023-AC-14")]
fn outcome_of(envelope: &Envelope) -> Outcome {
    if envelope.state() == RunState::GateDeferred {
        return Outcome::Ok;
    }
    if let Envelope::Completed(completed) = envelope {
        if let Data::Chain(chain) = &completed.data {
            if chain.first_break_index.is_some() {
                return Outcome::Partial;
            }
        }
    }
    if envelope.ok() {
        return Outcome::Ok;
    }
    envelope
        .error()
        .map_or(Outcome::Refused, |e| ErrorCode::outcome(e.code))
}

#[implements("FR-006-AC-5")]
fn emit(io: &mut Io<'_>, envelope: &Envelope, json_output: bool) -> Result<Outcome, CliError> {
    let deferred = envelope.state() == RunState::GateDeferred;
    let code = outcome_of(envelope);
    if json_output {
        let text = envelope.to_json().map_err(|e| CliError {
            outcome: Outcome::Internal,
            message: e.to_string(),
        })?;
        say!(&mut *io.out, "{text}");
        return Ok(code);
    }
    let completed = match envelope {
        Envelope::Completed(c) if c.ok || deferred => c,
        _ => {
            let (name, message) = envelope
                .error()
                .map_or(("workflow_error", "workflow command failed"), |e| {
                    (e.code.as_str(), e.message.as_str())
                });
            complain(io.err, &format!("{name}: {message}"));
            return Ok(code);
        }
    };
    say!(
        &mut *io.out,
        "{}: {}",
        completed.command,
        completed.state.as_str()
    );
    if jsv::truthy(completed.instance_id.as_ref()) {
        say!(
            &mut *io.out,
            "run: {}",
            jsv::string(completed.instance_id.as_ref())
        );
    }
    if jsv::truthy(completed.current_phase.as_ref()) {
        say!(
            &mut *io.out,
            "phase: {}",
            jsv::string(completed.current_phase.as_ref())
        );
    }
    let open = Some(&completed.open_gates);
    if deferred {
        for gate in completed.open_gates.as_array().into_iter().flatten() {
            let field = |name: &str| jsv::string(gate.get(name));
            say!(
                &mut *io.out,
                "gate: {} (to {})",
                field("token"),
                field("to")
            );
        }
    } else {
        let count = jsv::prop(open, "length");
        if jsv::truthy(count.as_deref()) {
            say!(
                &mut *io.out,
                "open gates: {}",
                jsv::string(count.as_deref())
            );
        }
    }
    if let (false, Data::Chain(chain)) = (deferred, &completed.data) {
        match chain.first_break_index {
            None => {
                say!(&mut *io.out, "chain: intact");
            }
            Some(index) => {
                say!(&mut *io.out, "chain: BROKEN at event {index}");
            }
        }
    }
    for step in completed.recipe_steps.iter().flatten() {
        let outcome = if step.ok {
            step.state.as_str()
        } else {
            "failed"
        };
        say!(
            &mut *io.out,
            "step {}: {} -> {outcome}",
            step.index,
            step.command
        );
    }
    if !deferred {
        for followup in completed.interview_followups.iter().flatten() {
            say!(
                io.out,
                "follow-up ({}.{}): {}",
                followup.interview_id,
                followup.question_key,
                followup.prompt
            );
        }
    }
    for action in &completed.next_action_commands {
        say!(&mut *io.out, "next: {action}");
    }
    Ok(code)
}

/// The bare version, which other programs parse as a semantic version, with or
/// without `--json`. With `--provenance`, the source the program was built from
/// too.
#[implements("FR-023-AC-15")]
fn version_report(version: &str, revision: &str, state: &str, provenance: bool) -> String {
    if !provenance {
        return version.to_owned();
    }
    let source = SourceState::from_str_or_unknown(state).as_str();
    serde_json::json!({ "version": version, "revision": revision, "source": source }).to_string()
}

/// A directory named by the environment. Set but empty is refused.
fn env_dir(name: &'static str) -> Result<Option<(&'static str, PathBuf)>, CliError> {
    match std::env::var_os(name) {
        None => Ok(None),
        Some(value) if value.is_empty() => Err(usage(format!("{name} must not be empty"))),
        Some(value) => Ok(Some((name, PathBuf::from(value)))),
    }
}

/// `--config-root`, then `IX_FLOW_CONFIG_ROOT`, then `~/.ix`.
#[implements("FR-023-AC-16", "FR-023-AC-17")]
fn config_root(flag: Option<&str>, named: Option<PathBuf>, home: Option<&Path>) -> Option<PathBuf> {
    flag.map(PathBuf::from)
        .or(named)
        .or_else(|| home.map(|home| home.join(".ix")))
}

/// The directories one invocation uses.
struct Dirs {
    state: PathBuf,
    config: Option<PathBuf>,
}

/// Flag, then environment, then default. No configuration file is read.
#[implements("FR-023-AC-16")]
fn directories(args: &Args, home: Option<&Path>) -> Result<Dirs, CliError> {
    let flows = |root: &str| PathBuf::from(root).join("flows");
    let flag = args
        .value("state-dir")
        .map(PathBuf::from)
        .or_else(|| args.value("config-root").map(flows));
    // Both are read, so either one set but empty is refused.
    let named = env_dir("IX_FLOW_STATE_DIR")?;
    let root = env_dir("IX_FLOW_CONFIG_ROOT")?.map(|(_, root)| root);
    let config = config_root(args.value("config-root"), root, home);
    let state = resolve(
        flag.map(Some),
        named.map(|(name, dir)| (name, Some(dir))),
        None,
        config.as_ref().map(|root| root.join("flows")),
    )
    .value
    .ok_or_else(|| usage("no home directory; pass --state-dir"))?;
    Ok(Dirs { state, config })
}

#[implements("FR-002-AC-1", "FR-002-AC-2", "FR-002-AC-3", "FR-002-AC-4")]
fn dispatch(argv: Vec<OsString>, io: &mut Io<'_>) -> Result<Outcome, CliError> {
    dispatch_with(argv, io, None)
}
#[implements("FR-026-AC-8")]
fn dispatch_with(
    argv: Vec<OsString>,
    io: &mut Io<'_>,
    authority: Option<Box<dyn crate::workflow::Authority>>,
) -> Result<Outcome, CliError> {
    use crate::workflow::Command;
    let args = parse(argv)?;
    let command = args.positionals.first().map(String::as_str);
    if args.has("version") || command == Some("version") {
        let report = version_report(
            crate::runner::version(),
            env!("IX_FLOW_SOURCE_SHORT"),
            env!("IX_FLOW_SOURCE_STATE"),
            args.has("provenance"),
        );
        say!(&mut *io.out, "{report}");
        return Ok(Outcome::Ok);
    }
    let (Some(command), false) = (command, args.has("help")) else {
        say!(&mut *io.out, "{USAGE}");
        return Ok(Outcome::Ok);
    };
    if let Some(problem) = &args.problem {
        return Err(usage(problem));
    }
    for flag in ["id", "reviewer", "state-dir", "config-root", "path"] {
        if args.value(flag) == Some("") {
            return Err(usage(format!("--{flag} must not be empty")));
        }
    }
    let dirs = directories(&args, io.home.as_deref())?;
    let mut runner = Runner::new(io.cwd.clone(), &dirs.state);
    if let Some(owner) = authority {
        runner = runner.with_authority(owner)
    }
    if ["request-key", "expected-revision", "gate-compare"]
        .iter()
        .any(|key| args.value(key).is_some())
    {
        let key = args
            .value("request-key")
            .filter(|k| !k.is_empty())
            .ok_or_else(|| usage("missing request key"))?;
        let revision = args
            .value("expected-revision")
            .and_then(|r| r.parse().ok())
            .ok_or_else(|| usage("expected revision required"))?;
        let gate = args
            .value("gate-compare")
            .map(|s| serde_json::from_str(s).map_err(usage))
            .transpose()?;
        runner = runner.with_request(key.to_owned(), revision, gate);
        if matches!(command, "history" | "progress" | "verify") {
            return Err(usage("use governed status or a keyed operation"));
        }
    }
    let runner = &runner;
    let json_output = args.has("json");

    // Every argument is read before anything else happens, so a command line
    // that is refused is offered no update.
    let mut usable = true;
    let action: Box<dyn FnOnce() -> Envelope + '_> = match command {
        "workflow" | "hold" | "cancel" | "resume-control" | "present" | "refuse" | "recover" => {
            let operation = match command {
                "hold" => {
                    let [_, cause, condition] =
                        positionals(&args, command, "<run-id> <cause> <condition>")?;
                    Command::Hold {
                        cause: cause.into(),
                        condition: condition.into(),
                    }
                }
                "cancel" => {
                    let [_, reason] = positionals(&args, command, "<run-id> <reason>")?;
                    Command::Cancel {
                        reason: reason.into(),
                    }
                }
                "resume-control" => {
                    let [_, hold] = positionals(&args, command, "<run-id> <hold-key>")?;
                    Command::Resume { hold: hold.into() }
                }
                "present" => {
                    let [_, token] = positionals(&args, command, "<run-id> <gate-reference>")?;
                    Command::Present {
                        token: token.into(),
                    }
                }
                "refuse" => {
                    let [_, token, reason] =
                        positionals(&args, command, "<run-id> <gate-reference> <reason>")?;
                    Command::Refuse {
                        token: token.into(),
                        reason: reason.into(),
                    }
                }
                "recover" => {
                    let [_] = positionals(&args, command, "<run-id>")?;
                    Command::Recover
                }
                _ => {
                    let [_] = positionals(&args, command, "<run-id>")?;
                    serde_json::from_str(
                        args.value("operation")
                            .ok_or_else(|| usage("missing operation"))?,
                    )
                    .map_err(usage)?
                }
            };
            let id = &args.positionals[1];
            Box::new(move || runner.governed(id, operation))
        }
        "run" => {
            if args.positionals.len() > 2 {
                return Err(usage(format!(
                    "unexpected argument '{}'",
                    args.positionals[2]
                )));
            }
            let flow = args.positionals.get(1).filter(|f| !f.is_empty());
            let path = args.value("path");
            if flow.is_none() && path.is_none() {
                return Err(usage("run requires <flow> or --path"));
            }
            let gate_mode = args
                .value("gate-mode")
                .map(|m| gate_mode(m, "--gate-mode"))
                .transpose()?;
            let input = CreateInput {
                id: args.value("id").map(str::to_owned),
                definition_name: flow.cloned(),
                name: args.value("name").map(str::to_owned).or(flow.cloned()),
                targets: args
                    .all("target")
                    .iter()
                    .map(|r| TargetRef {
                        extra: serde_json::Map::new(),
                        kind: "file".to_owned(),
                        reference: r.clone(),
                    })
                    .collect(),
                skill_path: path.map(PathBuf::from),
                gate_mode,
                gates: gate_overrides(&args)?,
            };
            Box::new(move || runner.create(&input))
        }
        "status" | "resume" | "progress" | "verify" | "history" => {
            let [id] = positionals(&args, command, "<run-id>")?;
            Box::new(move || match command {
                "progress" => runner.progress(id),
                "verify" => runner.verify(id),
                "history" => runner.history(id),
                _ => runner.status(id),
            })
        }
        "advance" => {
            let [id, phase] = positionals(&args, command, "<run-id> <phase>")?;
            Box::new(move || runner.advance(id, phase))
        }
        "ack" => {
            let [id, token] = positionals(&args, command, "<run-id> <token>")?;
            let input = AckInput {
                token: token.to_owned(),
                reviewer: args.value("reviewer").map(str::to_owned),
                note: args.value("note").map(str::to_owned),
            };
            Box::new(move || runner.ack(id, &input))
        }
        "record-answers" => {
            let [id, interview] = positionals(&args, command, "<run-id> <interview-id>")?;
            let Value::Object(answers) = json_flag(&args, "answers", command)? else {
                return Err(usage("record-answers --answers must be a JSON object"));
            };
            let merge = args.has("merge");
            Box::new(move || runner.record_answers(id, interview, &answers, merge))
        }
        "recipe" => {
            let [id, name] = positionals(&args, command, "<run-id> <recipe-name>")?;
            Box::new(move || runner.run_recipe(id, name))
        }
        "add-item" => {
            let [id, item_type] = positionals(&args, command, "<run-id> <type>")?;
            let value = json_flag(&args, "item", command)?;
            usable = value.is_object();
            Box::new(move || runner.add_item(id, item_type, &value))
        }
        "update-item" => {
            let [id, item_type, item] = positionals(&args, command, "<run-id> <type> <item-id>")?;
            let patch = json_flag(&args, "patch", command)?;
            usable = patch.is_object();
            Box::new(move || runner.update_item(id, item_type, item, &patch))
        }
        "link-items" => {
            let [id] = positionals(&args, command, "<run-id>")?;
            let link = json_flag(&args, "link", command)?;
            Box::new(move || runner.link_items(id, &link))
        }
        other => return Err(usage(format!("unknown command {other}"))),
    };
    let run_id = match command {
        "run" => args.value("id"),
        _ => args.positionals.get(1).map(String::as_str),
    };
    usable &= run_id.is_none_or(|id| check_id(id).is_ok());
    if usable && !json_output {
        if let Some(root) = &dirs.config {
            (io.offer)(root, io.err);
        }
    }
    let envelope = action();
    let code = emit(io, &envelope, json_output)?;
    if command == "resume" && !json_output {
        say!(
            &mut *io.out,
            "\nResume this run with the current agent harness, then use ix-flow advance/ack as instructed by the workflow."
        );
    }
    Ok(code)
}

/// Runs one command line and returns the exit code.
pub fn run(
    argv: Vec<OsString>,
    cwd: PathBuf,
    home: Option<PathBuf>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    run_with_authority(argv, cwd, home, out, err, None)
}

/// Run native dispatch with an independent deployment owner. Command-line
/// arguments cannot configure this authority.
#[implements("FR-026-AC-8")]
pub fn run_with_authority(
    argv: Vec<OsString>,
    cwd: PathBuf,
    home: Option<PathBuf>,
    out: &mut dyn Write,
    err: &mut dyn Write,
    authority: Option<Box<dyn crate::workflow::Authority>>,
) -> u8 {
    let mut offer = |root: &Path, err: &mut dyn Write| {
        crate::update::offer(root, crate::runner::version(), err);
    };
    let mut io = Io {
        cwd,
        home,
        out,
        err,
        offer: &mut offer,
    };
    match match authority {
        None => dispatch(argv, &mut io),
        Some(owner) => dispatch_with(argv, &mut io, Some(owner)),
    } {
        Ok(outcome) => outcome.code(),
        Err(CliError { outcome, message }) => {
            complain(io.err, &message);
            outcome.code()
        }
    }
}

/// Room for the deepest document [`json::MAX_DEPTH`] allows.
const STACK_BYTES: usize = 256 * 1024 * 1024;

fn process() -> u8 {
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(e) => {
            let message = format!("cannot read the current directory: {e}");
            emit_diagnostic(Diagnostics::default(), "error", &message);
            return Outcome::Internal.code();
        }
    };
    let argv: Vec<OsString> = std::env::args_os().skip(1).collect();
    let hidden = argv
        .first()
        .and_then(|command| command.to_str())
        .and_then(|command| crate::host::run(command, argv.get(1).map(OsString::as_os_str), &cwd));
    hidden.unwrap_or_else(|| {
        run(
            argv,
            cwd,
            std::env::home_dir(),
            &mut std::io::stdout(),
            &mut std::io::stderr(),
        )
    })
}

/// Runs the command line of this process.
pub fn main_from_env() -> u8 {
    let started = std::thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(process);
    match started.map(std::thread::JoinHandle::join) {
        Ok(Ok(code)) => code,
        _ => {
            let message = "the command could not run to the end";
            emit_diagnostic(Diagnostics::default(), "error", message);
            Outcome::Internal.code()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::io::Write;
    use std::path::{Path, PathBuf};

    use ix_trace_rs::trace;

    use super::{config_root, dispatch, version_report, Io};

    /// The config roots `line` was offered an update with.
    fn offered(home: &Path, line: &[&str]) -> Vec<PathBuf> {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut roots = Vec::new();
        let mut offer = |root: &Path, _: &mut dyn Write| roots.push(root.to_owned());
        let _ = dispatch(
            line.iter().map(OsString::from).collect(),
            &mut Io {
                cwd: home.to_owned(),
                home: Some(home.to_owned()),
                out: &mut out,
                err: &mut err,
                offer: &mut offer,
            },
        );
        roots
    }

    #[trace("FR-023-AC-17")]
    #[test]
    fn only_a_usable_command_line_without_json_is_offered_an_update() {
        let home = tempfile::tempdir().expect("temporary directory");
        let home = home.path();
        let root = home.join("named").display().to_string();
        assert_eq!(
            offered(home, &["status", "absent", "--config-root", &root]),
            [home.join("named")]
        );
        for line in [
            &["status", "absent", "--json"][..],
            &["--help"],
            &["--version"],
            &["stauts", "absent"],
            &["status"],
            &["status", "a", "b"],
            &["status", "a/b"],
            &["status", "absent", "--nope"],
            &["run", "x", "--gate-mode", "nope"],
            &["run", "x", "--gate", "a"],
            &["run", "x", "--id", ".."],
            &["record-answers", "r", "i", "--answers", "[]"],
            &["add-item", "r", "t", "--item", "{"],
            &["add-item", "r", "t", "--item", "1"],
            &["update-item", "r", "t", "i", "--patch", "1"],
            &["link-items", "r"],
        ] {
            assert!(offered(home, line).is_empty(), "{line:?}");
        }
    }

    #[trace("FR-023-AC-16", "FR-023-AC-17")]
    #[test]
    fn the_config_root_is_the_flag_then_the_environment_then_the_home() {
        let (home, named) = (Path::new("/h"), PathBuf::from("/env"));
        let root = |flag, named| config_root(flag, named, Some(home));
        assert_eq!(
            root(Some("/flag"), Some(named.clone())),
            Some("/flag".into())
        );
        assert_eq!(root(None, Some(named.clone())), Some(named.clone()));
        assert_eq!(root(None, None), Some("/h/.ix".into()));
        assert_eq!(config_root(None, Some(named.clone()), None), Some(named));
    }

    #[trace("FR-023-AC-15")]
    #[test]
    fn the_version_report_names_the_source_it_was_built_from() {
        for (state, source) in [
            ("clean", "clean"),
            ("dirty", "dirty"),
            ("unknown", "unknown"),
        ] {
            assert_eq!(version_report("1.2.3", "0a1b2c3d", state, false), "1.2.3");
            assert_eq!(
                version_report("1.2.3", "0a1b2c3d", state, true),
                format!(r#"{{"version":"1.2.3","revision":"0a1b2c3d","source":"{source}"}}"#),
            );
        }
        assert_eq!(
            version_report("1.2.3", "unknown", "unknown", true),
            r#"{"version":"1.2.3","revision":"unknown","source":"unknown"}"#
        );
    }
}
