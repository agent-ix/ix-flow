//! The result envelope every command returns.

use ix_trace_rs::implements;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::error::ErrorCode;
use crate::event::{ChainVerification, Event};
use crate::instance::Instance;
use crate::json;

/// The coarse outcome a result envelope reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    /// The command succeeded.
    Ok,
    /// A human gate was opened instead of the transition.
    GateDeferred,
    /// A transition invariant did not hold.
    InvariantFailed,
    /// Another writer changed the run first.
    ConcurrencyConflict,
    /// The definition no longer matches the pinned one.
    DefinitionMismatch,
    /// Any other failure.
    Error,
}

impl RunState {
    /// The wire spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::GateDeferred => "gate_deferred",
            Self::InvariantFailed => "invariant_failed",
            Self::ConcurrencyConflict => "concurrency_conflict",
            Self::DefinitionMismatch => "definition_mismatch",
            Self::Error => "error",
        }
    }
}

/// A follow-up question raised by an answer.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowUp {
    /// Interview id.
    pub interview_id: String,
    /// Question key.
    pub question_key: String,
    /// Question text.
    pub prompt: String,
}

/// One executed recipe step.
#[derive(Debug, Clone, Serialize)]
pub struct RecipeStepRun {
    /// Position in the recipe.
    pub index: usize,
    /// Command name.
    pub command: &'static str,
    /// Whether it succeeded.
    pub ok: bool,
    /// Its outcome state.
    pub state: RunState,
}

/// A suggested next command.
#[derive(Debug, Clone, Serialize)]
pub struct NextAction {
    /// The command line.
    pub command: String,
    /// Why to run it.
    pub description: &'static str,
    /// What it unblocks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required_for: Option<String>,
}

/// The error block of a failed command.
#[derive(Debug, Clone, Serialize)]
pub struct ErrorBody {
    /// Stable code.
    pub code: ErrorCode,
    /// Human-readable text.
    pub message: String,
    /// Structured facts.
    pub details: Map<String, Value>,
}

/// An edge of the phase graph.
#[derive(Debug, Clone, Serialize)]
pub struct Edge {
    /// Source phase.
    pub from: String,
    /// Target phase.
    pub to: String,
}

/// A run with its phase graph.
#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    /// The run's own properties.
    #[serde(flatten)]
    pub run: Map<String, Value>,
    /// Phases of the pinned definition, as they were given.
    pub phases: Value,
    /// Transitions of the pinned definition.
    pub transitions: Vec<Edge>,
}

/// The payload of an envelope.
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum Data {
    /// A run.
    Instance(Box<Instance>),
    /// A run and its graph.
    Progress(Box<Progress>),
    /// What the run holds as its log.
    Log(Value),
    /// A chain check.
    Chain(ChainVerification),
    /// Nothing: the field asked of the run was not there.
    Absent,
}

impl Data {
    fn is_absent(&self) -> bool {
        matches!(self, Self::Absent)
    }
}

/// A result of a command that ran.
#[derive(Debug, Clone, Serialize)]
pub struct Completed {
    /// Whether it succeeded.
    pub ok: bool,
    /// Command name.
    pub command: &'static str,
    /// Run id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<Value>,
    /// Coarse outcome.
    pub state: RunState,
    /// Payload.
    #[serde(skip_serializing_if = "Data::is_absent")]
    pub data: Data,
    /// Events this command appended.
    pub events: Vec<Event>,
    /// The run's id, name, definition, phase and version, those it has.
    pub summary: Value,
    /// Failure inside a recipe.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorBody>,
    /// Steps a recipe ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recipe_steps: Option<Vec<RecipeStepRun>>,
    /// Follow-up questions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interview_followups: Option<Vec<FollowUp>>,
    /// Phase after the command.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_phase: Option<Value>,
    /// Reserved; always empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transitions_available: Option<Vec<String>>,
    /// Gates waiting for approval.
    pub open_gates: Value,
    /// Concurrency version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_version: Option<Value>,
    /// Pinned definition hash.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub def_hash: Option<Value>,
    /// Version of this program.
    pub cli_version: &'static str,
    /// Suggested commands.
    pub next_actions: Vec<NextAction>,
    /// The same commands as text.
    #[serde(rename = "nextActions")]
    pub next_action_commands: Vec<String>,
}

/// A command that failed before it had a run to report.
#[derive(Debug, Clone, Serialize)]
pub struct Failed {
    /// Always false.
    pub ok: bool,
    /// Command name.
    pub command: &'static str,
    /// Coarse outcome.
    pub state: RunState,
    /// What went wrong.
    pub error: ErrorBody,
    /// Always empty.
    pub events: Vec<Event>,
    /// Always empty.
    pub next_actions: Vec<NextAction>,
    /// Always empty.
    #[serde(rename = "nextActions")]
    pub next_action_commands: Vec<String>,
}

/// A command result.
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum Envelope {
    /// The command ran.
    Completed(Box<Completed>),
    /// The command failed.
    Failed(Box<Failed>),
}

impl Envelope {
    /// The `--json` form.
    #[implements("FR-011-AC-1")]
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_value(self).map(|value| json::pretty(&value))
    }

    /// Whether the command succeeded.
    pub fn ok(&self) -> bool {
        match self {
            Self::Completed(c) => c.ok,
            Self::Failed(f) => f.ok,
        }
    }

    /// Coarse outcome.
    pub fn state(&self) -> RunState {
        match self {
            Self::Completed(c) => c.state,
            Self::Failed(f) => f.state,
        }
    }

    /// The error, if the command failed.
    pub fn error(&self) -> Option<&ErrorBody> {
        match self {
            Self::Completed(c) => c.error.as_ref(),
            Self::Failed(f) => Some(&f.error),
        }
    }
}
