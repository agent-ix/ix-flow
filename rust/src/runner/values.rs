//! Reading and rewriting the values a run holds.

use super::*;

/// The current instant as an RFC 3339 string with milliseconds.
pub(super) fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub(super) fn item_id(item: &Value) -> Option<&str> {
    item.get("id")?.as_str()
}

pub(super) fn require_object<'a>(value: &'a Value, label: &str) -> Result<&'a Map<String, Value>> {
    value.as_object().ok_or_else(|| {
        CoreError::new(
            ErrorCode::JsonObjectRequired,
            format!("Workflow {label} must be a JSON object."),
            json!({ "label": label }),
        )
    })
}

pub(super) fn system_owned(id: &str, item_type: &str) -> CoreError {
    CoreError::new(
        ErrorCode::ItemSystemOwned,
        format!("Workflow item type '{item_type}' is system-owned."),
        json!({ "id": id, "type": item_type }),
    )
}

pub(super) fn item_id_required<'a>(id: &str, item_type: &str, item: &'a Value) -> Result<&'a str> {
    require_object(item, "item")?;
    item_id(item).filter(|s| !s.is_empty()).ok_or_else(|| {
        CoreError::new(
            ErrorCode::ItemIdRequired,
            "Workflow item must include a non-empty string id.",
            json!({ "id": id, "type": item_type }),
        )
    })
}

/// `t.items[type] ?? []`, which may be anything but a missing value.
pub(super) fn items_of<'a>(run: &'a Instance, item_type: &str) -> Result<Cow<'a, Value>> {
    let found = jsv::read(run.get("items"), item_type)?;
    Ok(found
        .filter(|list| !list.is_null())
        .unwrap_or_else(|| Cow::Owned(Value::Array(Vec::new()))))
}

/// `{ ...run, field: value }`.
pub(super) fn with(run: &Instance, field: &str, value: Value) -> Instance {
    let mut next = jsv::spread(Some(&run.0));
    next.insert(field.to_owned(), value);
    Instance(Value::Object(next))
}

/// `{ ...run, items: { ...run.items, type: list } }`.
pub(super) fn with_items(run: &Instance, item_type: &str, list: Vec<Value>) -> Instance {
    let mut items = jsv::spread(run.get("items"));
    items.insert(item_type.to_owned(), Value::Array(list));
    with(run, "items", Value::Object(items))
}

/// `(run.field ?? [])`.
pub(super) fn listed<'a>(run: &'a Instance, field: &str) -> Result<&'a [Value]> {
    match run.get(field) {
        None | Some(Value::Null) => Ok(&[]),
        some => jsv::array(some, field).map(Vec::as_slice),
    }
}

/// `[...run.field ?? []]`.
pub(super) fn copied(run: &Instance, field: &str) -> Result<Vec<Value>> {
    match run.get(field) {
        None | Some(Value::Null) => Ok(Vec::new()),
        some => jsv::elements(some, field),
    }
}

/// The first gate whose `key` is the string `wanted`.
pub(super) fn gate_with<'a>(
    gates: &'a [Value],
    key: &str,
    wanted: &str,
) -> Result<Option<&'a Value>> {
    for gate in gates {
        if jsv::read(Some(gate), key)?
            .as_deref()
            .and_then(Value::as_str)
            == Some(wanted)
        {
            return Ok(Some(gate));
        }
    }
    Ok(None)
}

/// The gates whose `key` is not the string `unwanted`.
pub(super) fn gates_without(gates: &[Value], key: &str, unwanted: &str) -> Result<Vec<Value>> {
    let mut kept = Vec::new();
    for gate in gates {
        if jsv::read(Some(gate), key)?
            .as_deref()
            .and_then(Value::as_str)
            != Some(unwanted)
        {
            kept.push(gate.clone());
        }
    }
    Ok(kept)
}

/// `run.events.at(-1)?.hash ?? GENESIS`.
pub(super) fn last_hash(run: &Instance) -> Result<Value> {
    let last = jsv::elements(run.get("events"), "events")?.pop();
    Ok(jsv::prop(last.as_ref(), "hash")
        .map(Cow::into_owned)
        .filter(|hash| !hash.is_null())
        .unwrap_or_else(|| Value::from(GENESIS_HASH)))
}

pub(super) fn encode<T: serde::Serialize>(value: &T) -> Result<Value> {
    serde_json::to_value(value).map_err(|e| CoreError::command_failed(e.to_string()))
}

/// The own enumerable properties `Object.keys` finds in `value`.
pub(super) fn object_keys(value: Option<&Value>) -> Result<Map<String, Value>> {
    jsv::entries(value)
}

/// The definition as a JavaScript evaluator sees it.
pub(super) fn shown_definition(pinned: &Pinned) -> Result<Value> {
    if let Some(given) = &pinned.source {
        return Ok(given.clone());
    }
    let mut definition = encode(&pinned.def)?;
    definition["contentHash"] = Value::from(pinned.content_hash.as_str());
    Ok(definition)
}

/// Takes the changes an evaluator made to the run it was shown.
pub(super) fn adopt(instance: &mut Instance, reply: &Value) {
    if let Some(changed) = reply.get("instance") {
        *instance = Instance(changed.clone());
    }
}

/// `null` passes; an object refuses; anything else holds the gate.
pub(super) fn verdict(failure: Option<&Value>) -> Result<Verdict> {
    let unreadable = || CoreError::command_failed("unreadable invariant result");
    match failure {
        Some(Value::Null) => Ok(Ok(())),
        Some(Value::Object(failure)) => {
            let text = |key: &str| {
                failure
                    .get(key)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(unreadable)
            };
            Ok(Err(Failure {
                code: text("code")?,
                message: text("message")?,
                details: failure
                    .get("details")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default(),
            }))
        }
        _ => Err(unreadable()),
    }
}

#[implements("FR-023-AC-3")]
pub(super) fn gate_config(
    pinned: &Pinned,
    input: &CreateInput,
) -> Result<IndexMap<String, GateMode>> {
    let mut config: IndexMap<String, GateMode> = pinned
        .def
        .transitions
        .iter()
        .map(|t| (t.key(), input.gate_mode.unwrap_or(t.default_gate)))
        .collect();
    for (key, mode) in &input.gates {
        let known: Vec<String> = config.keys().cloned().collect();
        let Some(slot) = config.get_mut(key) else {
            return Err(CoreError::new(
                ErrorCode::GateOverrideUnknownTransition,
                format!(
                    "Gate override '{key}' does not match any transition in '{}'.",
                    pinned.def.name
                ),
                json!({ "transition": key, "known": known }),
            ));
        };
        *slot = *mode;
    }
    Ok(config)
}
