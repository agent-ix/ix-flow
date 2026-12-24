//! The hash-chained event log.

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::json::canonical;
use crate::shapes;

/// `prevHash` of the first event of a run.
pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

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
    /// Hash of the previous event.
    pub prev_hash: String,
    /// Hash of this event.
    pub hash: String,
}

impl Event {
    /// Builds an event chained onto `prev_hash`.
    pub fn new(
        id: String,
        ts: String,
        actor: Actor,
        kind: &str,
        payload: Value,
        prev_hash: String,
    ) -> Self {
        let mut event = Self {
            extra: serde_json::Map::new(),
            id,
            ts,
            actor,
            kind: kind.to_owned(),
            payload,
            prev_hash,
            hash: String::new(),
        };
        event.hash = event.expected_hash();
        event
    }

    /// The hash this event's content should carry. Fields outside the schema
    /// are kept but not covered, as in the TypeScript runner.
    #[implements("FR-013-AC-1", "FR-013-AC-4")]
    pub fn expected_hash(&self) -> String {
        let mut actor = json!({ "kind": self.actor.kind, "id": self.actor.id });
        if let Some(token) = &self.actor.ack_token {
            actor["ackToken"] = Value::from(token.as_str());
        }
        for (key, value) in &self.actor.extra {
            actor[key.as_str()] = value.clone();
        }
        let content = json!({
            "id": self.id,
            "ts": self.ts,
            "actor": actor,
            "kind": self.kind,
            "payload": self.payload,
            "prevHash": self.prev_hash,
        });
        sha256_hex(canonical(&content).as_bytes())
    }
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
    /// What it carries.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual_hash: Option<String>,
}

/// Checks every link and hash of a log.
#[implements("FR-013-AC-2", "FR-013-AC-3")]
pub fn verify_chain(events: &[Event]) -> ChainVerification {
    let mut prev = GENESIS_HASH.to_owned();
    for (index, event) in events.iter().enumerate() {
        let broken = if event.prev_hash != prev {
            // An array carries no hashes to report.
            let carried = (!shapes::is_array(&event.extra)).then(|| event.prev_hash.clone());
            Some((prev.clone(), carried))
        } else {
            let expected = event.expected_hash();
            (event.hash != expected).then(|| (expected, Some(event.hash.clone())))
        };
        if let Some((expected, actual)) = broken {
            return ChainVerification {
                ok: false,
                first_break_index: Some(index),
                expected_hash: Some(expected),
                actual_hash: actual,
            };
        }
        prev.clone_from(&event.hash);
    }
    ChainVerification {
        ok: true,
        first_break_index: None,
        expected_hash: None,
        actual_hash: None,
    }
}
