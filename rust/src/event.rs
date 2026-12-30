//! The hash-chained event log.

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::Result;
use crate::json::canonical;
use crate::jsv;

/// `prevHash` of the first event of a run.
pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// What an event this runner appends records. Stored events keep their kind as
/// text, so a log with other kinds is still read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    /// A run was made.
    WorkflowCreated,
    /// A run moved to another phase.
    PhaseAdvanced,
    /// A human gate was opened.
    GateDeferred,
    /// A gate was approved.
    GateAcknowledged,
    /// A gate was cleared by the gate mode.
    GateAutoAcked,
    /// Interview answers were stored.
    AnswersRecorded,
    /// An item was added.
    ItemAdded,
    /// An item was changed.
    ItemUpdated,
    /// A host seeded a system-owned item.
    ItemSystemSeeded,
    /// Two items were linked.
    ItemsLinked,
    /// Beside a gate event, whose payload other programs read member by member:
    /// it carries what the last or the first event of a change says of the run.
    RunRecorded,
}

impl EventKind {
    /// The stored spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WorkflowCreated => "workflow.created",
            Self::PhaseAdvanced => "phase.advanced",
            Self::GateDeferred => "gate.deferred",
            Self::GateAcknowledged => "gate.acknowledged",
            Self::GateAutoAcked => "gate.auto_acked",
            Self::AnswersRecorded => "interview.answers_recorded",
            Self::ItemAdded => "item.added",
            Self::ItemUpdated => "item.updated",
            Self::ItemSystemSeeded => "item.system_seeded",
            Self::ItemsLinked => "items.linked",
            Self::RunRecorded => "run.recorded",
        }
    }
}

/// Who performed an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActorKind {
    /// An agent.
    Agent,
    /// A person.
    Human,
    /// A trusted host program.
    Service,
}

/// The actor recorded on an event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Actor {
    /// Fields outside the schema, kept as they were.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
    /// Actor class.
    pub kind: ActorKind,
    /// Actor identifier.
    pub id: String,
    /// Acknowledgement token, when a host supplies one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ack_token: Option<String>,
}

/// One entry of a run's log.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    /// Fields outside the schema, kept as they were.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
    /// `evt_<uuid>`.
    pub id: String,
    /// RFC 3339 instant with milliseconds.
    pub ts: String,
    /// Who acted.
    pub actor: Actor,
    /// Event kind, such as `phase.advanced`.
    pub kind: String,
    /// Kind-specific payload.
    pub payload: Value,
    /// Hash of the previous event: whatever its `hash` field held.
    pub prev_hash: Value,
    /// Hash of this event.
    pub hash: String,
}

impl Event {
    /// Builds an event chained onto `prev_hash`.
    pub fn new(
        id: String,
        ts: String,
        actor: Actor,
        kind: EventKind,
        payload: Value,
        prev_hash: Value,
    ) -> Self {
        let mut event = Self {
            extra: serde_json::Map::new(),
            id,
            ts,
            actor,
            kind: kind.as_str().to_owned(),
            payload,
            prev_hash,
            hash: String::new(),
        };
        event.hash = event.expected_hash();
        event
    }

    /// Whether other programs read the payload of this event member by member
    /// and refuse one that they don't know.
    #[implements("FR-013-AC-8")]
    pub(crate) fn has_closed_payload(&self) -> bool {
        self.kind == EventKind::GateAcknowledged.as_str()
            || self.kind == EventKind::GateAutoAcked.as_str()
    }

    /// Records the digest of the run that this event, the last one of its
    /// change, leads to.
    #[implements("FR-013-AC-5")]
    pub(crate) fn seal(&mut self, run: &Value) {
        if let Some(payload) = self.payload.as_object_mut() {
            payload.insert(STATE_HASH.to_owned(), Value::from(state_hash(run)));
            self.hash = self.expected_hash();
        }
    }

    /// Chains this event onto the event with the hash `prev`.
    pub(crate) fn follow(&mut self, prev: &str) {
        self.prev_hash = Value::from(prev);
        self.hash = self.expected_hash();
    }

    /// Records that the run was changed outside ix-flow before this event.
    #[implements("FR-013-AC-7")]
    pub(crate) fn mark_changed_outside(&mut self) {
        if let Some(payload) = self.payload.as_object_mut() {
            payload.insert(CHANGED_OUTSIDE.to_owned(), Value::from(true));
            self.hash = self.expected_hash();
        }
    }

    /// The hash this event's content should carry. Fields outside the schema
    /// are kept but not covered, as in the TypeScript runner.
    #[implements("FR-013-AC-1", "FR-013-AC-4")]
    pub fn expected_hash(&self) -> String {
        expected_hash(&serde_json::to_value(self).unwrap_or_default())
    }
}

fn expected_hash(event: &Value) -> String {
    let fields = ["id", "ts", "actor", "kind", "payload", "prevHash"];
    let content = jsv::object(&fields.map(|field| (field, event.get(field))));
    sha256_hex(canonical(&content).as_bytes())
}

/// Lower-case hexadecimal SHA-256.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Outcome of checking a log.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChainVerification {
    /// Whether every link and hash holds.
    pub ok: bool,
    /// Index of the first event that does not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_break_index: Option<usize>,
    /// What that event should carry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_hash: Option<String>,
    /// What it carries, when it carries anything.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual_hash: Option<Value>,
    /// How the run itself compares with its last event. It is written only when
    /// it differs, so the answer about an unchanged run stays what it was.
    #[serde(skip_serializing_if = "StateCheck::is_quiet")]
    pub state: StateCheck,
    /// The event after which the run was changed outside ix-flow, the first
    /// one when there are several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed_after_index: Option<usize>,
}

/// The run beside its log: its phase, gates, items and the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StateCheck {
    /// It is the one that the last event recorded.
    AsRecorded,
    /// It is another one, so the file was changed outside ix-flow.
    Changed,
    /// The last event does not say, as in a run of an older ix-flow.
    NotCovered,
    /// The log is broken, so there is nothing to compare it with.
    NotChecked,
}

impl StateCheck {
    fn is_quiet(&self) -> bool {
        *self != Self::Changed
    }
}

/// The payload member with the digest of the run after a change.
const STATE_HASH: &str = "stateHash";

/// The payload member of the first event written after such a change.
const CHANGED_OUTSIDE: &str = "changedOutside";

/// The digest of a run without its log.
fn state_hash(run: &Value) -> String {
    let mut state = jsv::spread(Some(run));
    state.shift_remove("events");
    sha256_hex(canonical(&Value::Object(state)).as_bytes())
}

/// The digest of the run that an event recorded.
fn recorded(event: &Value) -> Option<&str> {
    event["payload"][STATE_HASH].as_str()
}

/// Compares a run with its last event: with the digest there, or, where an
/// older ix-flow recorded none in the whole log, with the phase of the last
/// move. Every change ends with a digest, so a log that holds one and ends
/// without one was cut, and so was an empty one.
#[implements("FR-013-AC-5", "FR-013-AC-6", "FR-013-AC-9")]
pub fn check_state(run: &Value, events: &[Value]) -> StateCheck {
    let Some(last) = events.last() else {
        return StateCheck::Changed;
    };
    if let Some(recorded) = recorded(last) {
        return if recorded == state_hash(run) {
            StateCheck::AsRecorded
        } else {
            StateCheck::Changed
        };
    }
    if events.iter().any(|event| recorded(event).is_some()) {
        return StateCheck::Changed;
    }
    let phase = events.iter().rev().find_map(|event| {
        let is_move = event["kind"] == EventKind::PhaseAdvanced.as_str();
        is_move.then(|| &event["payload"]["to"])
    });
    if phase.is_some_and(|phase| *phase != run["phase"]) {
        StateCheck::Changed
    } else {
        StateCheck::NotCovered
    }
}

impl ChainVerification {
    /// Adds to an intact chain how the run compares with it, now and before
    /// each later event.
    #[implements("FR-013-AC-5", "FR-013-AC-6", "FR-013-AC-7")]
    pub fn check_run(&mut self, run: &Value, events: &[Value]) {
        if !self.ok {
            return;
        }
        self.state = check_state(run, events);
        let marked = events
            .iter()
            .position(|event| event["payload"][CHANGED_OUTSIDE] == true);
        if let Some(at) = marked {
            self.state = StateCheck::Changed;
            self.changed_after_index = at.checked_sub(1);
        } else if self.state == StateCheck::Changed {
            self.changed_after_index = events.len().checked_sub(1);
        }
        self.ok = self.state != StateCheck::Changed;
    }
}

/// Checks every link and hash of a log.
#[implements("FR-013-AC-2", "FR-013-AC-3")]
pub fn verify_chain(events: &[Value]) -> Result<ChainVerification> {
    let mut prev = GENESIS_HASH.to_owned();
    for (index, event) in events.iter().enumerate() {
        let carried = jsv::read(Some(event), "prevHash")?;
        let carried = carried.as_deref();
        let broken = if carried.and_then(Value::as_str) != Some(&prev) {
            Some((prev.clone(), carried.cloned()))
        } else {
            let expected = expected_hash(event);
            let hash = event.get("hash");
            (hash.and_then(Value::as_str) != Some(&expected)).then(|| (expected, hash.cloned()))
        };
        if let Some((expected, actual)) = broken {
            return Ok(ChainVerification {
                ok: false,
                first_break_index: Some(index),
                expected_hash: Some(expected),
                actual_hash: actual,
                state: StateCheck::NotChecked,
                changed_after_index: None,
            });
        }
        prev = jsv::string(event.get("hash"));
    }
    Ok(ChainVerification {
        ok: true,
        first_break_index: None,
        expected_hash: None,
        actual_hash: None,
        state: StateCheck::NotChecked,
        changed_after_index: None,
    })
}
