//! The language-independent external invariant provider.

use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::error::{CoreError, ErrorCode, Result};
use crate::instance::Instance;
use crate::invariants::{Failure, Verdict};
use crate::json;
use crate::jsv;

const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_OUTPUT: u64 = 1024 * 1024;

/// The `metadata.ix-flow-invariant-provider` declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Declaration {
    command: String,
    args: Vec<String>,
    request_protocol: String,
    result_protocol: String,
    invariants: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProviderResult {
    protocol: String,
    outcomes: Vec<Outcome>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase", deny_unknown_fields)]
enum Outcome {
    Passed {
        invariant: String,
    },
    Failed {
        invariant: String,
        code: String,
        details: Map<String, Value>,
    },
}

impl Outcome {
    fn invariant(&self) -> &str {
        match self {
            Self::Passed { invariant } | Self::Failed { invariant, .. } => invariant,
        }
    }
}

/// A declared provider of a skill.
#[derive(Debug, Clone)]
pub struct Provider {
    skill_root: PathBuf,
    declaration: Declaration,
}

/// Reads the optional declaration from `SKILL.md` metadata.
#[implements("FR-022-AC-4")]
pub fn read_declaration(
    metadata: Option<&Value>,
    skill_root: &Path,
    skill_md: &Path,
) -> Result<Option<Provider>> {
    let Some(raw) = metadata.and_then(|m| m.get("ix-flow-invariant-provider")) else {
        return Ok(None);
    };
    let invalid = |message: &str, declaration: &str| {
        CoreError::new(
            ErrorCode::SkillFormatInvalid,
            message,
            json!({ "path": skill_md.to_string_lossy(), "declaration": declaration }),
        )
    };
    let declaration = json::typed::<Declaration>(raw.clone())
        .ok()
        .filter(|d| {
            !d.command.is_empty()
                && !d.request_protocol.is_empty()
                && !d.result_protocol.is_empty()
                && !d.invariants.is_empty()
                && d.invariants.iter().all(|i| !i.is_empty())
        })
        .ok_or_else(|| {
            invalid(
                "SKILL.md frontmatter declaration 'metadata.ix-flow-invariant-provider' is invalid.",
                "metadata.ix-flow-invariant-provider",
            )
        })?;
    let mut names = declaration.invariants.clone();
    names.sort_unstable();
    names.dedup();
    if names.len() != declaration.invariants.len() {
        return Err(invalid(
            "SKILL.md external invariant provider names must be unique.",
            "metadata.ix-flow-invariant-provider.invariants",
        ));
    }
    Ok(Some(Provider {
        skill_root: skill_root.to_owned(),
        declaration,
    }))
}

impl Provider {
    /// Whether the declaration names this reference or its base name.
    pub fn owns(&self, reference: &str) -> bool {
        let base = reference.split(':').next().unwrap_or(reference);
        self.declaration
            .invariants
            .iter()
            .any(|name| name == reference || name == base)
    }

    fn command_path(&self) -> PathBuf {
        let command = &self.declaration.command;
        let path = Path::new(command);
        let resolved = if path.is_absolute() {
            path.to_owned()
        } else if command.contains(['/', '\\']) {
            self.skill_root.join(path)
        } else {
            path.to_owned()
        };
        // npm installs `.cmd` launchers, which only PATHEXT lookup finds.
        #[cfg(windows)]
        let resolved = which::which(&resolved).unwrap_or(resolved);
        resolved
    }

    /// Asks the provider about `invariants` in one process.
    #[implements(
        "FR-022-AC-1",
        "FR-022-AC-2",
        "FR-022-AC-5",
        "FR-022-AC-6",
        "FR-022-AC-7",
        "FR-022-AC-9"
    )]
    pub fn evaluate(
        &self,
        instance: &Instance,
        transition_key: &str,
        invariants: &[String],
        evaluated_at: &str,
    ) -> Result<Vec<Verdict>> {
        let command = self.command_path();
        let shown = command.to_string_lossy().into_owned();
        let fail = |code: ErrorCode, message: &str| {
            CoreError::new(code, message, json!({ "command": shown }))
        };
        let malformed = |message: &str| fail(ErrorCode::InvariantProviderOutputMalformed, message);
        let shown_instance = jsv::object(&[
            ("defName", instance.get("defName")),
            ("items", instance.get("items")),
            ("gateConfig", instance.get("gateConfig")),
        ]);
        let key = Value::from(transition_key);
        let run = jsv::object(&[
            ("instance_id", instance.get("id")),
            ("state_version", instance.get("stateVersion")),
            ("state", instance.get("phase")),
            ("transition_key", Some(&key)),
        ]);
        let request = json!({
            "protocol": self.declaration.request_protocol,
            "invariants": invariants,
            "instance": shown_instance,
            "run": run,
            "evaluated_at": evaluated_at,
        });
        let child = Command::new(&command)
            .args(&self.declaration.args)
            .current_dir(&self.skill_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| {
                fail(
                    ErrorCode::InvariantProviderSpawnFailed,
                    "External invariant provider could not be started.",
                )
            })?;
        let (status, stdout) = supervise(child, format!("{}\n", json::compact(&request))).map_err(
            |stop| match stop {
                Stop::Timeout => fail(
                    ErrorCode::InvariantProviderTimeout,
                    "External invariant provider exceeded its execution deadline.",
                ),
                Stop::Oversized => fail(
                    ErrorCode::InvariantProviderOutputOversized,
                    "External invariant provider exceeded an output bound.",
                ),
                Stop::Lost => fail(
                    ErrorCode::InvariantProviderCrashed,
                    "External invariant provider could not be supervised.",
                ),
            },
        )?;
        if let Some(signal) = signal_of(status) {
            return Err(CoreError::new(
                ErrorCode::InvariantProviderCrashed,
                "External invariant provider terminated by signal.",
                json!({ "command": shown, "signal": signal }),
            ));
        }
        if !status.success() {
            return Err(CoreError::new(
                ErrorCode::InvariantProviderExitNonzero,
                "External invariant provider exited unsuccessfully.",
                json!({ "command": shown, "status": status.code() }),
            ));
        }
        let raw: Value = std::str::from_utf8(&stdout)
            .ok()
            .and_then(|text| json::parse_stored(text).ok())
            .ok_or(())
            .map_err(|()| {
                malformed("External invariant provider stdout is not one JSON result.")
            })?;
        if let Some(observed) = raw.get("protocol").and_then(Value::as_str) {
            if observed != self.declaration.result_protocol {
                return Err(CoreError::new(
                    ErrorCode::InvariantProviderProtocolMismatch,
                    "External invariant provider returned an unsupported result protocol.",
                    json!({
                        "command": shown,
                        "expected": self.declaration.result_protocol,
                        "observed": observed,
                    }),
                ));
            }
        }
        let invalid = "External invariant provider returned an invalid result document.";
        let result: ProviderResult = json::typed(raw).map_err(|_| malformed(invalid))?;
        let empty = |o: &Outcome| match o {
            Outcome::Passed { invariant } => invariant.is_empty(),
            Outcome::Failed {
                invariant, code, ..
            } => invariant.is_empty() || code.is_empty(),
        };
        if result.protocol.is_empty() || result.outcomes.iter().any(empty) {
            return Err(malformed(invalid));
        }
        if let Some(unknown) = result
            .outcomes
            .iter()
            .find(|o| !invariants.iter().any(|i| i == o.invariant()))
        {
            return Err(CoreError::new(
                ErrorCode::InvariantProviderUnknownInvariant,
                "External invariant provider returned an unrequested invariant.",
                json!({ "command": shown, "invariant": unknown.invariant() }),
            ));
        }
        if !result
            .outcomes
            .iter()
            .map(Outcome::invariant)
            .eq(invariants.iter().map(String::as_str))
        {
            return Err(malformed(
                "External invariant provider outcomes do not correspond to the request.",
            ));
        }
        Ok(result
            .outcomes
            .into_iter()
            .map(|outcome| match outcome {
                Outcome::Passed { .. } => Ok(()),
                Outcome::Failed { code, details, .. } => {
                    Err(Failure::new(code, Value::Object(details)))
                }
            })
            .collect())
    }
}

enum Stop {
    Timeout,
    Oversized,
    Lost,
}

/// Reads at most one byte past the bound, so overflow is visible.
fn capture(source: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buffer = Vec::new();
        // A read error leaves a partial buffer, which fails to parse.
        let _ = source.take(MAX_OUTPUT + 1).read_to_end(&mut buffer);
        let _ = send.send(buffer);
    });
    receive
}

/// Feeds the request and collects the outputs under one deadline. Threads
/// left behind by a grandchild holding a pipe end with this process.
fn supervise(
    mut child: Child,
    request: String,
) -> std::result::Result<(ExitStatus, Vec<u8>), Stop> {
    let deadline = Instant::now() + TIMEOUT;
    if let Some(mut stdin) = child.stdin.take() {
        std::thread::spawn(move || {
            // A provider may exit without reading its input.
            let _ = stdin.write_all(request.as_bytes());
        });
    }
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(Stop::Lost);
    };
    let collect = |receiver: Receiver<Vec<u8>>| {
        let left = deadline.saturating_duration_since(Instant::now());
        match receiver.recv_timeout(left) {
            Ok(bytes) if bytes.len() as u64 > MAX_OUTPUT => Err(Stop::Oversized),
            Ok(bytes) => Ok(bytes),
            Err(RecvTimeoutError::Timeout) => Err(Stop::Timeout),
            Err(RecvTimeoutError::Disconnected) => Err(Stop::Lost),
        }
    };
    let (out, err) = (capture(out), capture(err));
    let outcome = collect(out).and_then(|stdout| {
        collect(err)?;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return Ok((status, stdout)),
                Ok(None) if Instant::now() >= deadline => return Err(Stop::Timeout),
                Ok(None) => std::thread::sleep(Duration::from_millis(2)),
                Err(_) => return Err(Stop::Lost),
            }
        }
    });
    if outcome.is_err() {
        // Already exited is fine.
        let _ = child.kill();
        let _ = child.wait();
    }
    outcome
}

#[cfg(unix)]
fn signal_of(status: ExitStatus) -> Option<String> {
    use std::os::unix::process::ExitStatusExt as _;
    let number = status.signal()?;
    let name = match number {
        1 => "SIGHUP",
        2 => "SIGINT",
        3 => "SIGQUIT",
        4 => "SIGILL",
        6 => "SIGABRT",
        8 => "SIGFPE",
        9 => "SIGKILL",
        11 => "SIGSEGV",
        13 => "SIGPIPE",
        14 => "SIGALRM",
        15 => "SIGTERM",
        _ => return Some(format!("signal {number}")),
    };
    Some(name.to_owned())
}

#[cfg(not(unix))]
fn signal_of(_status: ExitStatus) -> Option<String> {
    None
}
