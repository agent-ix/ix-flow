//! How a value read from a run file is used.
//!
//! A run is used as it was parsed, without checking it first: a property may be
//! absent, and using an absent or wrong-typed one is an error.

use std::borrow::Cow;

use serde_json::{Map, Number, Value};

use crate::error::{CoreError, Result};
use crate::json;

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

fn chars(text: &str) -> Vec<Value> {
    text.chars().map(|c| Value::from(c.to_string())).collect()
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
        Value::String(text) => chars(text).into_iter().nth(index()?).map(Cow::Owned),
        _ => None,
    }
}

fn thrown(message: String) -> CoreError {
    CoreError::command_failed(message)
}

/// `value[key]`, an error for a missing or null `value`.
pub(crate) fn read<'a>(value: Option<&'a Value>, key: &str) -> Result<Option<Cow<'a, Value>>> {
    match value {
        None | Some(Value::Null) => Err(thrown(format!(
            "the run file holds no object to read '{key}' from"
        ))),
        some => Ok(prop(some, key)),
    }
}

fn not_a_list(field: &str) -> CoreError {
    thrown(format!("'{field}' in the run file is not a list"))
}

/// The array the run file holds as `field`.
pub(crate) fn array<'a>(value: Option<&'a Value>, field: &str) -> Result<&'a Vec<Value>> {
    match value {
        Some(Value::Array(items)) => Ok(items),
        _ => Err(not_a_list(field)),
    }
}

/// The items of a list, or the characters of a string.
pub(crate) fn elements(value: Option<&Value>, field: &str) -> Result<Vec<Value>> {
    match value {
        Some(Value::Array(items)) => Ok(items.clone()),
        Some(Value::String(text)) => Ok(chars(text)),
        _ => Err(not_a_list(field)),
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
        Some(Value::String(text)) => indexed(chars(text)),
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

/// `Object.entries(value)`.
pub(crate) fn entries(value: Option<&Value>) -> Result<Map<String, Value>> {
    if nullish(value) {
        return Err(thrown(
            "the run file holds no object where one is needed".to_owned(),
        ));
    }
    Ok(spread(value))
}
