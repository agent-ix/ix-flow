//! The stored run.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::definition::GateMode;
use crate::event::Event;
use crate::jsv;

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

/// A run, as its file holds it.
///
/// The file is not checked against a schema: a missing or wrong-typed field is
/// used as the TypeScript runner uses it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Instance(pub Value);

impl Instance {
    /// A field of the run; `None` when it has none.
    pub fn get(&self, field: &str) -> Option<&Value> {
        self.0.as_object()?.get(field)
    }

    /// A field as `String()` prints it: `undefined` when the run has none.
    pub fn text(&self, field: &str) -> String {
        jsv::string(self.get(field))
    }

    /// The run's id, name, definition, phase and version, those it has.
    pub fn summary(&self) -> Value {
        let fields = [
            "id",
            "name",
            "defName",
            "defVersion",
            "phase",
            "stateVersion",
        ];
        jsv::object(&fields.map(|field| (field, self.get(field))))
    }
}

/// The fields of a new run, in the order its file holds them.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NewRun {
    pub(crate) id: String,
    pub(crate) def_name: String,
    pub(crate) def_version: String,
    pub(crate) def_hash: String,
    pub(crate) writer_version: String,
    pub(crate) name: String,
    pub(crate) targets: Vec<TargetRef>,
    pub(crate) phase: String,
    pub(crate) gate_config: IndexMap<String, GateMode>,
    pub(crate) open_gates: Vec<Gate>,
    pub(crate) satisfied_gates: Vec<Value>,
    pub(crate) items: IndexMap<String, Value>,
    pub(crate) links: Vec<Value>,
    pub(crate) artifacts: Vec<Value>,
    pub(crate) open_questions: Vec<Value>,
    pub(crate) events: Vec<Event>,
    pub(crate) state_version: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) skill_path: Option<SkillPathRef>,
}
