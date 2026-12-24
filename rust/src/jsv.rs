//! What JavaScript does with a value read from a run file.
//!
//! The TypeScript runner uses a run as it parsed it, without checking it, so a
//! missing or wrong-typed field behaves as it does in JavaScript: a property is
//! undefined, or using it throws a `TypeError`. These are those rules, with the
//! words of the errors.

use std::borrow::Cow;

use serde_json::{Map, Number, Value};

use crate::error::{CoreError, Result};
use crate::json;

/// The members every object inherits, each with its `length` as a function.
const INHERITED: &[(&str, Option<u32>)] = &[
    ("__proto__", None),
    ("constructor", Some(1)),
    ("hasOwnProperty", Some(1)),
    ("isPrototypeOf", Some(1)),
    ("propertyIsEnumerable", Some(1)),
    ("toLocaleString", Some(0)),
    ("toString", Some(0)),
    ("valueOf", Some(0)),
    ("__defineGetter__", Some(2)),
    ("__defineSetter__", Some(2)),
    ("__lookupGetter__", Some(1)),
    ("__lookupSetter__", Some(1)),
];

/// The `length` of the member `name` that every object inherits, if it is one.
pub(crate) fn inherited(name: &str) -> Option<Option<u32>> {
    INHERITED
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, length)| *length)
}

/// Whether the value is `undefined` or `null`.
pub(crate) fn nullish(value: Option<&Value>) -> bool {
    matches!(value, None | Some(Value::Null))
}

/// Whether JavaScript takes the value for true.
pub(crate) fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

/// `String(value)`.
pub(crate) fn string(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_owned(),
        Some(Value::Null) => "null".to_owned(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => json::number(n),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                item => string(Some(item)),
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".to_owned(),
    }
}

fn units(text: &str) -> Vec<Value> {
    json::units(text)
        .into_iter()
        .map(|unit| Value::from(json::unit_text(unit)))
        .collect()
}

/// `value[key]`, where `value` may be anything.
pub(crate) fn prop<'a>(value: Option<&'a Value>, key: &str) -> Option<Cow<'a, Value>> {
    let index = || key.parse::<usize>().ok().filter(|i| i.to_string() == key);
    match value? {
        Value::Object(map) => map.get(key).map(Cow::Borrowed),
        Value::Array(items) if key == "length" => Some(Cow::Owned(items.len().into())),
        Value::Array(items) => items.get(index()?).map(Cow::Borrowed),
        Value::String(text) if key == "length" => {
            Some(Cow::Owned(text.encode_utf16().count().into()))
        }
        Value::String(text) => units(text).into_iter().nth(index()?).map(Cow::Owned),
        _ => None,
    }
}

fn thrown(message: String) -> CoreError {
    CoreError::command_failed(message)
}

/// `value[key]`, which throws for `undefined` and `null`.
pub(crate) fn read<'a>(value: Option<&'a Value>, key: &str) -> Result<Option<Cow<'a, Value>>> {
    match value {
        None => Err(thrown(format!(
            "Cannot read properties of undefined (reading '{key}')"
        ))),
        Some(Value::Null) => Err(thrown(format!(
            "Cannot read properties of null (reading '{key}')"
        ))),
        some => Ok(prop(some, key)),
    }
}

/// The array `value.method` is called on; `callee` is how the released code
/// names the value.
pub(crate) fn array<'a>(
    value: Option<&'a Value>,
    callee: &str,
    method: &str,
) -> Result<&'a Vec<Value>> {
    match value {
        Some(Value::Array(items)) => Ok(items),
        value if nullish(value) => read(value, method).map(|_| unreachable!("nullish throws")),
        _ => Err(thrown(format!("{callee}.{method} is not a function"))),
    }
}

/// What `[...value]` and `for of value` visit.
pub(crate) fn elements(value: Option<&Value>, callee: &str) -> Result<Vec<Value>> {
    match value {
        Some(Value::Array(items)) => Ok(items.clone()),
        Some(Value::String(text)) => Ok(text.chars().map(|c| Value::from(c.to_string())).collect()),
        _ => Err(thrown(format!("{callee} is not iterable"))),
    }
}

/// The own properties `{ ...value }` copies.
pub(crate) fn spread(value: Option<&Value>) -> Map<String, Value> {
    let indexed = |items: Vec<Value>| {
        items
            .into_iter()
            .enumerate()
            .map(|(index, item)| (index.to_string(), item))
            .collect()
    };
    match value {
        Some(Value::Object(map)) => map.clone(),
        Some(Value::Array(items)) => indexed(items.clone()),
        Some(Value::String(text)) => indexed(units(text)),
        _ => Map::new(),
    }
}

/// `value + 1`; `None` for the `NaN` that is written as `null`.
pub(crate) fn plus_one(value: Option<&Value>) -> Value {
    let number = |n: f64| {
        let sum = n + 1.0;
        if sum.fract() == 0.0 && sum.abs() < 9e15 {
            Value::from(sum as i64)
        } else {
            Number::from_f64(sum).map_or(Value::Null, Value::Number)
        }
    };
    match value {
        None => Value::Null,
        Some(Value::Null) => number(0.0),
        Some(Value::Bool(b)) => number(f64::from(u8::from(*b))),
        Some(Value::Number(n)) => n.as_f64().map_or(Value::Null, number),
        other => Value::from(format!("{}1", string(other))),
    }
}

/// `a === b` for two values parsed apart, so no two objects are the same.
pub(crate) fn same(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (None, None) | (Some(Value::Null), Some(Value::Null)) => true,
        (Some(Value::Number(a)), Some(Value::Number(b))) => a.as_f64() == b.as_f64(),
        (Some(a @ (Value::Bool(_) | Value::String(_))), Some(b)) => a == b,
        _ => false,
    }
}

/// An object of those `fields` that are defined, as `JSON.stringify` writes it.
pub(crate) fn object(fields: &[(&str, Option<&Value>)]) -> Value {
    Value::Object(
        fields
            .iter()
            .filter_map(|(name, value)| Some(((*name).to_owned(), (*value)?.clone())))
            .collect(),
    )
}

/// How Node names a value it refuses as a path.
pub(crate) fn received(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_owned(),
        Some(Value::Null) => "null".to_owned(),
        Some(Value::Bool(b)) => format!("type boolean ({b})"),
        Some(Value::Number(n)) => format!("type number ({})", json::number(n)),
        Some(Value::String(s)) => format!("type string ('{s}')"),
        Some(Value::Array(_)) => "an instance of Array".to_owned(),
        Some(Value::Object(_)) => "an instance of Object".to_owned(),
    }
}

/// `value.key` for a definition or item name, where a name every object
/// inherits finds that member. Only its `length` can be told apart here: it is
/// no string, list or definition.
pub(crate) fn member<'a>(value: Option<&'a Value>, key: &str) -> Result<Option<Cow<'a, Value>>> {
    Ok(read(value, key)?.or_else(|| {
        let length = inherited(key)?;
        let mut found = Map::new();
        if let Some(length) = length {
            found.insert("length".to_owned(), Value::from(length));
        }
        Some(Cow::Owned(Value::Object(found)))
    }))
}

/// `Object.entries(value)`.
pub(crate) fn entries(value: Option<&Value>) -> Result<Map<String, Value>> {
    if nullish(value) {
        return Err(thrown(
            "Cannot convert undefined or null to object".to_owned(),
        ));
    }
    Ok(spread(value))
}
