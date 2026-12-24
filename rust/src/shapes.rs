//! An array where a run file holds an object.
//!
//! The TypeScript runner reads a run without checking it: a field asked of such
//! an array is undefined, and the array is written back as it was. Each one is
//! read here as an object of placeholder fields that carries the array under a
//! reserved key, and [`crate::json`] writes that object as the array.

use indexmap::IndexMap;
use ix_trace_rs::implements;
use serde_json::{json, Map, Value};

use crate::definition::GateMode;
use crate::json::ARRAY;

/// What the TypeScript runner prints for a field an array does not have.
const UNDEFINED: &str = "undefined";

/// Whether the object holding `fields` stands for an array.
pub(crate) fn is_array(fields: &Map<String, Value>) -> bool {
    fields.contains_key(ARRAY)
}

fn stand_in(slot: Option<&mut Value>, mut fields: Value) {
    let Some(slot) = slot.filter(|slot| slot.is_array()) else {
        return;
    };
    if let Some(map) = fields.as_object_mut() {
        map.insert(ARRAY.to_owned(), slot.take());
    }
    *slot = fields;
}

fn each(list: Option<&mut Value>, fields: &Value) {
    for slot in list.and_then(Value::as_array_mut).into_iter().flatten() {
        stand_in(Some(slot), fields.clone());
    }
}

fn strings(names: &[&str]) -> Value {
    Value::Object(
        names
            .iter()
            .map(|name| ((*name).to_owned(), Value::from(UNDEFINED)))
            .collect(),
    )
}

/// Replaces every array that stands where a run file holds an object, and
/// checks the two maps whose values the run type leaves open.
#[implements("FR-012-AC-1")]
pub(crate) fn read_run(run: &mut Value) -> Result<(), String> {
    if run.is_array() {
        let mut fields = strings(&[
            "id",
            "defName",
            "defVersion",
            "defHash",
            "writerVersion",
            "name",
            "phase",
        ]);
        for (name, empty) in [
            ("targets", json!([])),
            ("gateConfig", json!({})),
            ("items", json!({})),
            ("links", json!([])),
            ("artifacts", json!([])),
            ("openQuestions", json!([])),
            ("events", json!([])),
            ("stateVersion", json!(0)),
        ] {
            fields[name] = empty;
        }
        stand_in(Some(run), fields);
        return Ok(());
    }
    let gate = ["token", "transitionKey", "from", "to", "kind", "issuedAt"];
    let ack = [&gate[..], &["approver", "acknowledgedAt"]].concat();
    each(run.get_mut("targets"), &strings(&["kind", "ref"]));
    each(run.get_mut("openGates"), &strings(&gate));
    each(run.get_mut("satisfiedGates"), &strings(&ack));
    let actor = json!({ "kind": "agent", "id": UNDEFINED });
    for event in run
        .get_mut("events")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        stand_in(event.get_mut("actor"), actor.clone());
        let mut fields = strings(&["id", "ts", "kind", "prevHash", "hash"]);
        fields["actor"] = actor.clone();
        fields["payload"] = Value::Null;
        stand_in(Some(event), fields);
    }
    stand_in(run.get_mut("skillPath"), strings(&["absolute"]));
    for name in ["gateConfig", "items"] {
        stand_in(run.get_mut(name), json!({}));
    }
    check_maps(run)
}

fn check_maps(run: &Value) -> Result<(), String> {
    let entries = |name: &str| {
        run.get(name)
            .and_then(Value::as_object)
            .filter(|map| !is_array(map))
            .into_iter()
            .flatten()
    };
    for (key, mode) in entries("gateConfig") {
        serde_json::from_value::<GateMode>(mode.clone())
            .map_err(|e| format!("gateConfig '{key}': {e}"))?;
    }
    // A key that is an array index came from an array the TypeScript runner
    // copied into an object, whatever its value.
    for (key, list) in entries("items") {
        if !list.is_array() && key.parse::<u32>().is_err() {
            return Err(format!("items '{key}': expected an array"));
        }
    }
    Ok(())
}

/// Turns `items` read from an array into the object the TypeScript runner makes
/// of it when it adds to it: one entry per element, keyed by position.
pub(crate) fn spread(items: &mut IndexMap<String, Value>) {
    let Some(Value::Array(elements)) = items.shift_remove(ARRAY) else {
        return;
    };
    for (index, element) in elements.into_iter().enumerate() {
        items.insert(index.to_string(), element);
    }
}
