//! JSON as the TypeScript runner reads and writes it.
//!
//! Stored runs and event hashes must be identical across both runners, so
//! numbers print as ECMAScript prints them, array-index object keys sort first,
//! as they do in a JavaScript object, and a lone UTF-16 surrogate survives.
//!
//! A Rust string cannot hold a lone surrogate, so one is held as the
//! private-use character `0x100000 + unit`. A genuine character in that range,
//! or the escape itself, is preceded by the escape, so the two never collide.

use std::borrow::Cow;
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

const SENTINEL_BASE: u32 = 0x10_0000;
const FIRST_SENTINEL: char = '\u{10D800}';
/// Marks the next character as itself.
pub(crate) const ESCAPE: char = '\u{10E000}';
/// The only key of the object standing for a YAML `!!timestamp`.
pub(crate) const DATE: &str = "\u{10E001}";
/// The only key of the object standing for a YAML `!!binary`.
pub(crate) const BYTES: &str = "\u{10E002}";
/// The key, among placeholder fields, of the object standing for an array found
/// where a run file holds an object. It is written back as that array.
pub(crate) const ARRAY: &str = "\u{10E003}";
const LAST_RESERVED: char = '\u{10E003}';

fn reserved(c: char) -> bool {
    (FIRST_SENTINEL..=LAST_RESERVED).contains(&c)
}

/// The surrogate a sentinel stands for.
pub(crate) fn surrogate(c: char) -> Option<u16> {
    (FIRST_SENTINEL..ESCAPE)
        .contains(&c)
        .then(|| u16::try_from(u32::from(c) - SENTINEL_BASE).ok())
        .flatten()
}

fn sentinel(unit: u16) -> char {
    char::from_u32(SENTINEL_BASE + u32::from(unit)).unwrap_or(char::REPLACEMENT_CHARACTER)
}

/// Text from outside, with characters in the reserved range marked as genuine.
pub(crate) fn shield(text: &str) -> Cow<'_, str> {
    if !text.chars().any(reserved) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if reserved(c) {
            out.push(ESCAPE);
        }
        out.push(c);
    }
    Cow::Owned(out)
}

/// Text as a person or a file sees it: a lone surrogate reads as U+FFFD.
pub(crate) fn reveal(text: &str) -> Cow<'_, str> {
    if !text.chars().any(reserved) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == ESCAPE {
            out.extend(chars.next());
        } else if surrogate(c).is_some() {
            out.push(char::REPLACEMENT_CHARACTER);
        } else {
            out.push(c);
        }
    }
    Cow::Owned(out)
}

/// The UTF-16 units JavaScript would hold for `text`.
fn units(text: &str) -> Vec<u16> {
    let mut out = Vec::with_capacity(text.len());
    let mut chars = text.chars();
    let mut buffer = [0; 2];
    while let Some(c) = chars.next() {
        let c = if c == ESCAPE {
            chars.next().unwrap_or(c)
        } else if let Some(unit) = surrogate(c) {
            out.push(unit);
            continue;
        } else {
            c
        };
        out.extend_from_slice(c.encode_utf16(&mut buffer));
    }
    out
}

fn hex_unit(bytes: &[u8]) -> Option<u16> {
    let digits = bytes.strip_prefix(b"\\u")?.get(..4)?;
    u16::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()
}

/// The character a surrogate pair of escapes at the start of `bytes` spells.
fn pair(high: u16, bytes: &[u8]) -> Option<char> {
    let low = hex_unit(bytes.get(6..)?)?;
    char::decode_utf16([high, low]).next()?.ok()
}

/// Rewrites JSON text so that it parses into the representation above.
fn protect(text: &str) -> Cow<'_, str> {
    if !text.contains("\\u") && !text.chars().any(reserved) {
        return Cow::Borrowed(text);
    }
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut at = 0;
    while let Some(c) = text.get(at..).and_then(|rest| rest.chars().next()) {
        let mut take = c.len_utf8();
        if !in_string {
            in_string = c == '"';
        } else if c == '"' {
            in_string = false;
        } else if reserved(c) {
            out.push(ESCAPE);
        } else if c == '\\' {
            let rest = bytes.get(at..).unwrap_or_default();
            if let Some(unit @ 0xD800..=0xDFFF) = hex_unit(rest) {
                let Some(whole) = pair(unit, rest) else {
                    out.push(sentinel(unit));
                    at += 6;
                    continue;
                };
                if reserved(whole) {
                    out.push(ESCAPE);
                }
                take = 12;
            } else {
                // The backslash and whatever it escapes move together.
                take += text
                    .get(at + 1..)
                    .and_then(|r| r.chars().next())
                    .map_or(0, char::len_utf8);
            }
        }
        out.push_str(text.get(at..at + take).unwrap_or_default());
        at += take;
    }
    Cow::Owned(out)
}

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

/// Parses a stored or received document.
pub(crate) fn parse_stored(text: &str) -> Result<Value, serde_json::Error> {
    if too_deep(text) {
        return Err(serde_json::Error::custom("JSON is nested too deeply"));
    }
    let text = protect(text);
    let mut de = serde_json::Deserializer::from_str(&text);
    de.disable_recursion_limit();
    let value = Value::deserialize(&mut de)?;
    de.end()?;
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
    // The TypeScript runner sorts keys by assigning them to a new object, where
    // assigning `__proto__` adds no key.
    if sort {
        entries.retain(|(key, _)| key.as_str() != "__proto__");
    }
    entries.sort_by(|(a, _), (b, _)| match (array_index(a), array_index(b)) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) if sort => units(a).cmp(&units(b)),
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
    if !text.chars().any(reserved) {
        out.push_str(&Value::from(text).to_string());
        return;
    }
    out.push('"');
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if let Some(unit) = surrogate(c) {
            out.push_str(&format!("\\u{unit:04x}"));
            continue;
        }
        let c = if c == ESCAPE {
            chars.next().unwrap_or(c)
        } else {
            c
        };
        let quoted = Value::from(c.to_string()).to_string();
        out.push_str(quoted.get(1..quoted.len() - 1).unwrap_or_default());
    }
    out.push('"');
}

/// What a JavaScript `Date` or `Buffer` turns into: an ISO string or a
/// `{type, data}` object when written, and its own keys (none, or the byte
/// indexes) when hashed.
fn special(map: &Map<String, Value>, sort: bool) -> Option<Value> {
    if let Some(array) = map.get(ARRAY) {
        return Some(array.clone());
    }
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
    let text = protect(text);
    let mut de = serde_json::Deserializer::from_str(&text);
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
            if key == "__proto__" {
                return Err(A::Error::custom("the key '__proto__' is not allowed"));
            }
            let value = access.next_value_seed(child)?;
            if map.insert(key.clone(), value).is_some() {
                return Err(A::Error::custom(format!("duplicate key '{key}'")));
            }
        }
        Ok(Value::Object(map))
    }
}
