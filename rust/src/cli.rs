//! Argument parsing and output of the `ix-flow` command.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;

use ix_trace_rs::implements;
use serde_json::Value;

use crate::definition::GateMode;
use crate::envelope::{Data, Envelope};
use crate::error::node_message;
use crate::instance::TargetRef;
use crate::js::explain;
use crate::json;
use crate::jsv;
use crate::runner::{AckInput, CreateInput, Runner};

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

Global flags:
  --json
  --state-dir <dir>       Defaults to ~/.ix/flows
  --config-root <dir>     Defaults to ~/.ix

Gate overrides apply to the run only; the definition is never modified. Use
--gate-mode full-auto to drive a hitl workflow unattended (each auto-cleared
gate is recorded as gate.auto_acked), and --gate to exempt single transitions:

  ix-flow run git-coder --gate-mode full-auto --gate 'implementing->committed=hitl'
";

const SWITCHES: &[&str] = &["json", "merge", "help", "version", "no-project-config"];

const VALUE_FLAGS: &[&str] = &[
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

/// A failure reported on stderr with exit code 1.
struct CliError(String);

fn usage(message: impl std::fmt::Display) -> CliError {
    CliError(format!("{message}\n\n{USAGE}"))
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
                .map(|a| json::shield(&a).into_owned())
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
        (None, Some(path)) => std::fs::read_to_string(path).map_err(|e| {
            let why = node_message(&e, "open", std::path::Path::new(path));
            usage(format!("{label}-file could not be read: {why}"))
        })?,
        (None, None) => return Err(usage(format!("{command} requires --{key} or --{key}-file"))),
    };
    json::parse_input(&text).map_err(|e| {
        let why = explain("json", &text).unwrap_or_else(|| e.to_string());
        usage(format!("{label} is not valid JSON: {why}"))
    })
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
}

// A closed pipe is the reader's choice, so write errors are ignored.
macro_rules! say {
    ($stream:expr, $($text:tt)*) => {
        let _ = writeln!($stream, $($text)*);
    };
}

#[implements("FR-006-AC-5")]
fn emit(io: &mut Io<'_>, envelope: &Envelope, json_output: bool) -> Result<u8, CliError> {
    let deferred = envelope.state() == "gate_deferred";
    let code = u8::from(!envelope.ok() && !deferred);
    if json_output {
        let text = envelope.to_json().map_err(|e| CliError(e.to_string()))?;
        say!(io.out, "{text}");
        return Ok(code);
    }
    let completed = match envelope {
        Envelope::Completed(c) if c.ok || deferred => c,
        _ => {
            let (name, message) = envelope
                .error()
                .map_or(("workflow_error", "workflow command failed"), |e| {
                    (e.code, e.message.as_str())
                });
            say!(io.err, "{name}: {}", json::reveal(message));
            return Ok(code);
        }
    };
    say!(io.out, "{}: {}", completed.command, completed.state);
    if jsv::truthy(completed.instance_id.as_ref()) {
        say!(
            io.out,
            "run: {}",
            jsv::string(completed.instance_id.as_ref())
        );
    }
    if jsv::truthy(completed.current_phase.as_ref()) {
        say!(
            io.out,
            "phase: {}",
            jsv::string(completed.current_phase.as_ref())
        );
    }
    let open = Some(&completed.open_gates);
    if deferred {
        for gate in completed.open_gates.as_array().into_iter().flatten() {
            let field = |name: &str| jsv::string(gate.get(name));
            say!(io.out, "gate: {} (to {})", field("token"), field("to"));
        }
    } else {
        let count = jsv::prop(open, "length");
        if jsv::truthy(count.as_deref()) {
            say!(io.out, "open gates: {}", jsv::string(count.as_deref()));
        }
    }
    if let (false, Data::Chain(chain)) = (deferred, &completed.data) {
        match chain.first_break_index {
            None => {
                say!(io.out, "chain: intact");
            }
            Some(index) => {
                say!(io.out, "chain: BROKEN at event {index}");
            }
        }
    }
    for step in completed.recipe_steps.iter().flatten() {
        let outcome = if step.ok { step.state } else { "failed" };
        say!(io.out, "step {}: {} -> {outcome}", step.index, step.command);
    }
    if !deferred {
        for followup in completed.interview_followups.iter().flatten() {
            say!(
                io.out,
                "follow-up ({}.{}): {}",
                followup.interview_id,
                followup.question_key,
                json::reveal(&followup.prompt)
            );
        }
    }
    for action in &completed.next_action_commands {
        say!(io.out, "next: {action}");
    }
    Ok(code)
}

#[implements("FR-002-AC-1", "FR-002-AC-2", "FR-002-AC-3", "FR-002-AC-4")]
fn dispatch(argv: Vec<OsString>, io: &mut Io<'_>) -> Result<u8, CliError> {
    let args = parse(argv)?;
    let command = args.positionals.first().map(String::as_str);
    if args.has("version") || command == Some("version") {
        say!(io.out, "{}", crate::runner::version());
        return Ok(0);
    }
    let (Some(command), false) = (command, args.has("help")) else {
        say!(io.out, "{USAGE}");
        return Ok(0);
    };
    if let Some(problem) = &args.problem {
        return Err(usage(problem));
    }
    for flag in ["id", "reviewer", "state-dir", "config-root", "path"] {
        if args.value(flag) == Some("") {
            return Err(usage(format!("--{flag} must not be empty")));
        }
    }
    let state_dir = match (args.value("state-dir"), args.value("config-root")) {
        (Some(dir), _) => PathBuf::from(dir),
        (None, Some(root)) => PathBuf::from(root).join("flows"),
        (None, None) => io
            .home
            .clone()
            .ok_or_else(|| usage("no home directory; pass --state-dir"))?
            .join(".ix")
            .join("flows"),
    };
    let runner = Runner::new(io.cwd.clone(), &state_dir);
    let json_output = args.has("json");

    let envelope = match command {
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
            runner.create(&CreateInput {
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
            })
        }
        "status" | "resume" | "progress" | "verify" | "history" => {
            let [id] = positionals(&args, command, "<run-id>")?;
            match command {
                "progress" => runner.progress(id),
                "verify" => runner.verify(id),
                "history" => runner.history(id),
                _ => runner.status(id),
            }
        }
        "advance" => {
            let [id, phase] = positionals(&args, command, "<run-id> <phase>")?;
            runner.advance(id, phase)
        }
        "ack" => {
            let [id, token] = positionals(&args, command, "<run-id> <token>")?;
            runner.ack(
                id,
                &AckInput {
                    token: token.to_owned(),
                    reviewer: args.value("reviewer").map(str::to_owned),
                    note: args.value("note").map(str::to_owned),
                },
            )
        }
        "record-answers" => {
            let [id, interview] = positionals(&args, command, "<run-id> <interview-id>")?;
            let Value::Object(answers) = json_flag(&args, "answers", command)? else {
                return Err(usage("record-answers --answers must be a JSON object"));
            };
            runner.record_answers(id, interview, &answers, args.has("merge"))
        }
        "recipe" => {
            let [id, name] = positionals(&args, command, "<run-id> <recipe-name>")?;
            runner.run_recipe(id, name)
        }
        "add-item" => {
            let [id, item_type] = positionals(&args, command, "<run-id> <type>")?;
            runner.add_item(id, item_type, &json_flag(&args, "item", command)?)
        }
        "update-item" => {
            let [id, item_type, item] = positionals(&args, command, "<run-id> <type> <item-id>")?;
            runner.update_item(id, item_type, item, &json_flag(&args, "patch", command)?)
        }
        "link-items" => {
            let [id] = positionals(&args, command, "<run-id>")?;
            runner.link_items(id, &json_flag(&args, "link", command)?)
        }
        other => return Err(usage(format!("unknown command {other}"))),
    };
    let code = emit(io, &envelope, json_output)?;
    if command == "resume" && !json_output {
        say!(
            io.out,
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
    let mut io = Io {
        cwd,
        home,
        out,
        err,
    };
    match dispatch(argv, &mut io) {
        Ok(code) => code,
        Err(CliError(message)) => {
            say!(io.err, "{message}");
            1
        }
    }
}

/// Room for the deepest document [`json::MAX_DEPTH`] allows.
const STACK_BYTES: usize = 256 * 1024 * 1024;

fn process() -> u8 {
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(e) => {
            say!(std::io::stderr(), "cannot read the current directory: {e}");
            return 1;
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
            say!(std::io::stderr(), "the command could not run to the end");
            1
        }
    }
}
