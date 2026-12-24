//! JSON as stored runs and event hashes require it.
//!
//! Stored runs and event hashes keep the format of the TypeScript runner:
//! numbers print as ECMAScript prints them and array-index object keys sort
//! first.

use std::cmp::Ordering;
use std::fmt;

use ix_trace_rs::implements;
use serde::de::{DeserializeOwned, DeserializeSeed, Error as _, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};

/// Deepest nesting accepted in input, definitions and stored files.
///
/// Reading a document near this bound takes far more stack than a default
/// thread has; [`crate::cli::main_from_env`] runs on a thread that has it.
pub const MAX_DEPTH: usize = 2000;

/// Largest magnitude a JSON number keeps exactly in the TypeScript runner.
const MAX_EXACT: f64 = 9_007_199_254_740_992.0;

/// The only key of the object standing for a YAML `!!timestamp`.
pub(crate) const DATE: &str = "\u{10E001}";
/// The only key of the object standing for a YAML `!!binary`.
pub(crate) const BYTES: &str = "\u{10E002}";
fn too_deep(text: &str) -> bool {
    let (mut depth, mut in_string, mut escaped) = (0_usize, false, false);
    for byte in text.bytes() {
        if in_string {
            in_string = escaped || byte != b'"';
            escaped = !escaped && byte == b'\\';
        } else {
            match byte {
                b'"' => in_string = true,
                b'[' | b'{' => {
                    depth += 1;
                    // A stored run wraps accepted input in a few more levels.
                    if depth > MAX_DEPTH + 8 {
                        return true;
                    }
                }
                b']' | b'}' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    false
}

/// Refuses a marker key anywhere in `value`. Written documents never hold one:
/// [`compact`] and [`pretty`] write what a marker stands for, so one that is
/// read came from outside.
fn refuse_markers(value: &Value) -> Result<(), serde_json::Error> {
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            Value::Array(items) => pending.extend(items),
            Value::Object(map) => {
                if let Some(key) = map.keys().find(|k| matches!(k.as_str(), DATE | BYTES)) {
                    return Err(serde_json::Error::custom(format!(
                        "the key '{key}' is not allowed"
                    )));
                }
                pending.extend(map.values());
            }
            _ => {}
        }
    }
    Ok(())
}

/// Parses a stored or received document.
#[implements("FR-023-AC-4")]
pub(crate) fn parse_stored(text: &str) -> Result<Value, serde_json::Error> {
    if too_deep(text) {
        return Err(serde_json::Error::custom("JSON is nested too deeply"));
    }
    let mut de = serde_json::Deserializer::from_str(text);
    de.disable_recursion_limit();
    let value = Value::deserialize(&mut de)?;
    de.end()?;
    refuse_markers(&value)?;
    Ok(value)
}

/// Reads a stored or received document into `T`, refusing an array or object
/// that stands where `T` writes something else. Derived deserializers alone
/// read a positional array as a struct.
#[implements("FR-014-AC-4", "FR-022-AC-6")]
pub(crate) fn typed<T: DeserializeOwned + Serialize>(value: Value) -> Result<T, String> {
    let parsed = T::deserialize(&value).map_err(|e| e.to_string())?;
    let written = serde_json::to_value(&parsed).map_err(|e| e.to_string())?;
    same_shape(&value, &written)?;
    Ok(parsed)
}

fn same_shape(read: &Value, written: &Value) -> Result<(), String> {
    match (read, written) {
        (Value::Object(read), Value::Object(written)) => written
            .iter()
            .filter_map(|(key, value)| read.get(key).map(|r| (r, value)))
            .try_for_each(|(r, w)| same_shape(r, w)),
        (Value::Array(read), Value::Array(written)) if read.len() == written.len() => read
            .iter()
            .zip(written)
            .try_for_each(|(r, w)| same_shape(r, w)),
        _ if std::mem::discriminant(read) == std::mem::discriminant(written) => Ok(()),
        _ => Err("expected a different kind of JSON value".to_owned()),
    }
}

/// Compact text with object keys in insertion order.
pub fn compact(value: &Value) -> String {
    let mut out = String::new();
    write(value, &mut out, None, false);
    out
}

/// Two-space indented text with object keys in insertion order.
pub fn pretty(value: &Value) -> String {
    let mut out = String::new();
    write(value, &mut out, Some(0), false);
    out
}

/// Compact text with sorted object keys: the form event and definition hashes
/// cover.
#[implements("FR-013-AC-4")]
pub fn canonical(value: &Value) -> String {
    let mut out = String::new();
    write(value, &mut out, None, true);
    out
}

fn array_index(key: &str) -> Option<u32> {
    let canonical = key == "0" || (!key.starts_with('0') && !key.is_empty());
    if !canonical || !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    key.parse::<u32>().ok().filter(|n| *n < u32::MAX)
}

pub(crate) fn ordered(map: &Map<String, Value>, sort: bool) -> Vec<(&String, &Value)> {
    let mut entries: Vec<_> = map.iter().collect();
    // Stable: non-index keys keep insertion order unless sorting.
    // Hashes of stored runs were made without any `__proto__` key.
    if sort {
        entries.retain(|(key, _)| key.as_str() != "__proto__");
    }
    entries.sort_by(|(a, _), (b, _)| match (array_index(a), array_index(b)) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) if sort => a.encode_utf16().cmp(b.encode_utf16()),
        (None, None) => Ordering::Equal,
    });
    entries
}

/// Formats a finite number as ECMAScript `Number::toString` does.
pub fn number(value: &Number) -> String {
    match value.as_f64() {
        Some(f) if f.is_finite() => ryu_js::Buffer::new().format_finite(f).to_owned(),
        _ => "null".to_owned(),
    }
}

fn string(text: &str, out: &mut String) {
    // serde_json escapes exactly the set `JSON.stringify` escapes.
    out.push_str(&Value::from(text).to_string());
}

/// What a JavaScript `Date` or `Buffer` turns into: an ISO string or a
/// `{type, data}` object when written, and its own keys (none, or the byte
/// indexes) when hashed.
fn special(map: &Map<String, Value>, sort: bool) -> Option<Value> {
    let (key, value) = map.iter().next().filter(|_| map.len() == 1)?;
    match key.as_str() {
        DATE if sort => Some(Value::Object(Map::new())),
        DATE => Some(value.clone()),
        BYTES if sort => Some(Value::Object(
            value
                .as_array()?
                .iter()
                .enumerate()
                .map(|(i, byte)| (i.to_string(), byte.clone()))
                .collect(),
        )),
        BYTES => Some(serde_json::json!({ "type": "Buffer", "data": value })),
        _ => None,
    }
}

fn write(value: &Value, out: &mut String, indent: Option<usize>, sort: bool) {
    let inner = indent.map(|level| level + 1);
    let newline = |out: &mut String, level: Option<usize>| {
        if let Some(level) = level {
            out.push('\n');
            out.extend(std::iter::repeat_n("  ", level));
        }
    };
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&number(n)),
        Value::String(s) => string(s, out),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, inner);
                write(item, out, inner, sort);
            }
            if !items.is_empty() {
                newline(out, indent);
            }
            out.push(']');
        }
        Value::Object(map) => {
            if let Some(plain) = special(map, sort) {
                write(&plain, out, indent, sort);
                return;
            }
            out.push('{');
            for (i, (key, item)) in ordered(map, sort).into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, inner);
                string(key, out);
                out.push(':');
                if indent.is_some() {
                    out.push(' ');
                }
                write(item, out, inner, sort);
            }
            if !map.is_empty() {
                newline(out, indent);
            }
            out.push('}');
        }
    }
}

/// Parses caller input, refusing what the TypeScript runner accepted and then
/// altered: duplicate keys, `__proto__`, inexact numbers, unbounded nesting.
#[implements("FR-023-AC-4")]
pub fn parse_input(text: &str) -> Result<Value, serde_json::Error> {
    if too_deep(text) {
        return Err(serde_json::Error::custom("JSON is nested too deeply"));
    }
    let mut de = serde_json::Deserializer::from_str(text);
    de.disable_recursion_limit();
    let value = Strict { depth: 0 }.deserialize(&mut de)?;
    de.end()?;
    Ok(value)
}

#[derive(Clone, Copy)]
struct Strict {
    depth: usize,
}

impl Strict {
    fn child<E: serde::de::Error>(self) -> Result<Self, E> {
        if self.depth >= MAX_DEPTH {
            return Err(E::custom("JSON is nested too deeply"));
        }
        Ok(Self {
            depth: self.depth + 1,
        })
    }
}

fn exact<E: serde::de::Error>(n: Number) -> Result<Value, E> {
    match n.as_f64() {
        Some(f) if f.abs() <= MAX_EXACT => Ok(Value::Number(n)),
        _ => Err(E::custom("number is too large to be kept exactly")),
    }
}

impl<'de> DeserializeSeed<'de> for Strict {
    type Value = Value;

    fn deserialize<D: serde::Deserializer<'de>>(self, de: D) -> Result<Value, D::Error> {
        de.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Strict {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }

    fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Value, E> {
        if v.unsigned_abs() > MAX_EXACT as u64 {
            return Err(E::custom("number is too large to be kept exactly"));
        }
        exact(v.into())
    }

    fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Value, E> {
        if v > MAX_EXACT as u64 {
            return Err(E::custom("number is too large to be kept exactly"));
        }
        exact(v.into())
    }

    fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Value, E> {
        match Number::from_f64(v) {
            Some(n) => exact(n),
            None => Err(E::custom("number is not finite")),
        }
    }

    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(Value::String(v.to_owned()))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let child = self.child()?;
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(child)? {
            items.push(item);
        }
        Ok(Value::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Value, A::Error> {
        let child = self.child()?;
        let mut map = Map::new();
        while let Some(key) = access.next_key::<String>()? {
            if matches!(key.as_str(), "__proto__" | DATE | BYTES) {
                return Err(A::Error::custom(format!("the key '{key}' is not allowed")));
            }
            let value = access.next_value_seed(child)?;
            if map.insert(key.clone(), value).is_some() {
                return Err(A::Error::custom(format!("duplicate key '{key}'")));
            }
        }
        Ok(Value::Object(map))
    }
}
