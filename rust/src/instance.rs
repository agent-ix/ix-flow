//! The stored run.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::definition::GateMode;
use crate::event::Event;

/// Something a run is about.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TargetRef {
    /// Fields outside the schema, kept as they were.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
    /// Target class; the CLI records `file`.
    pub kind: String,
    /// The reference itself.
    #[serde(rename = "ref")]
    pub reference: String,
}

/// An open human gate.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gate {
    /// Fields outside the schema, kept as they were.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
    /// Token `ack` takes.
    pub token: String,
    /// `<from>-><to>`.
    pub transition_key: String,
    /// Source phase.
    pub from: String,
    /// Target phase.
    pub to: String,
    /// Gate kind.
    pub kind: String,
    /// When the gate opened.
    pub issued_at: String,
}

/// An acknowledged gate.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GateAck {
    /// Fields outside the schema, kept as they were.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
    /// Token that was acknowledged.
    pub token: String,
    /// `<from>-><to>`.
    pub transition_key: String,
    /// Source phase.
    pub from: String,
    /// Target phase.
    pub to: String,
    /// Gate kind.
    pub kind: String,
    /// When the gate opened.
    pub issued_at: String,
    /// Who approved.
    pub approver: String,
    /// Approval note.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// When it was approved.
    pub acknowledged_at: String,
}

/// Where the skill of a path-mode run is.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillPathRef {
    /// Fields outside the schema, kept as they were.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
    /// Path under the parent of the state directory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relative: Option<String>,
    /// Absolute path at creation.
    pub absolute: String,
}

/// A run file.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    /// Fields outside the schema, kept as they were.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
    /// Run id.
    pub id: String,
    /// Definition name.
    pub def_name: String,
    /// Definition version.
    pub def_version: String,
    /// Content hash the run is pinned to.
    pub def_hash: String,
    /// Run format version.
    pub writer_version: String,
    /// Display name.
    pub name: String,
    /// What the run is about.
    pub targets: Vec<TargetRef>,
    /// Current phase.
    pub phase: String,
    /// Gate mode per transition key.
    pub gate_config: IndexMap<String, GateMode>,
    /// Gates waiting for approval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_gates: Option<Vec<Gate>>,
    /// Gates approved and not yet used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub satisfied_gates: Option<Vec<GateAck>>,
    /// Items by type.
    pub items: IndexMap<String, Vec<Value>>,
    /// Links between items.
    pub links: Vec<Value>,
    /// Rendered artifact records.
    pub artifacts: Vec<Value>,
    /// Unanswered questions.
    pub open_questions: Vec<Value>,
    /// The log.
    pub events: Vec<Event>,
    /// Optimistic concurrency version.
    pub state_version: u64,
    /// Skill location for path-mode runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill_path: Option<SkillPathRef>,
}

/// The index and envelope view of a run.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Summary {
    /// Run id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Definition name.
    pub def_name: String,
    /// Definition version.
    pub def_version: String,
    /// Current phase.
    pub phase: String,
    /// Concurrency version.
    pub state_version: u64,
}

impl Instance {
    /// The run's summary.
    pub fn summary(&self) -> Summary {
        Summary {
            id: self.id.clone(),
            name: self.name.clone(),
            def_name: self.def_name.clone(),
            def_version: self.def_version.clone(),
            phase: self.phase.clone(),
            state_version: self.state_version,
        }
    }
}
