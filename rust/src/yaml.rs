//! YAML as the TypeScript runner reads it: the YAML 1.2 core schema.

use std::collections::HashMap;
use std::sync::LazyLock;

use ix_trace_rs::implements;
use regex::Regex;
use serde_json::{Map, Number, Value};
use yaml_rust2::parser::{Event, Parser, Tag};
use yaml_rust2::scanner::TScalarStyle;

use crate::json::{self, MAX_DEPTH};

/// Most values one document may expand to, so aliases cannot multiply.
const MAX_NODES: usize = 100_000;

type Parsed<T> = std::result::Result<T, String>;

fn pattern(source: &str) -> Regex {
    // The sources are the constants below; a test of any of them compiles all.
    Regex::new(source).unwrap_or_else(|e| unreachable!("constant pattern: {e}"))
}

static NULL: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(?:~|[Nn]ull|NULL)?$"));
static TRUE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(?:true|True|TRUE)$"));
static FALSE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(?:false|False|FALSE)$"));
static OCTAL: LazyLock<Regex> = LazyLock::new(|| pattern(r"^0o[0-7]+$"));
static HEX: LazyLock<Regex> = LazyLock::new(|| pattern(r"^0x[0-9a-fA-F]+$"));
static INTEGER: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[-+]?[0-9]+$"));
static NOT_FINITE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^(?:[-+]?\.(?:inf|Inf|INF)|\.nan|\.NaN|\.NAN)$"));
static FLOAT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"^[-+]?(?:(?:\.[0-9]+|[0-9]+(?:\.[0-9]*)?)[eE][-+]?[0-9]+|\.[0-9]+|[0-9]+\.[0-9]*)$")
});

fn finite(value: f64) -> Parsed<Value> {
    Number::from_f64(value)
        .map(Value::Number)
        .ok_or_else(|| "number is not finite".to_owned())
}

/// The value of an unquoted, untagged scalar.
fn resolve(text: String) -> Parsed<Value> {
    if NULL.is_match(&text) {
        return Ok(Value::Null);
    }
    if TRUE.is_match(&text) {
        return Ok(Value::Bool(true));
    }
    if FALSE.is_match(&text) {
        return Ok(Value::Bool(false));
    }
    for (form, radix) in [(&OCTAL, 8), (&HEX, 16)] {
        if form.is_match(&text) {
            return u64::from_str_radix(text.get(2..).unwrap_or_default(), radix)
                .map(Value::from)
                .map_err(|e| e.to_string());
        }
    }
    if INTEGER.is_match(&text) {
        if let Ok(whole) = text.parse::<i64>() {
            return Ok(Value::from(whole));
        }
    } else if NOT_FINITE.is_match(&text) {
        return finite(f64::NAN);
    } else if !FLOAT.is_match(&text) {
        return Ok(Value::String(text));
    }
    finite(
        text.parse()
            .map_err(|_| "number is not finite".to_owned())?,
    )
}

fn core_tag(tag: Option<&Tag>, kind: &str) -> Parsed<bool> {
    match tag {
        None => Ok(false),
        Some(tag) if tag.handle == "tag:yaml.org,2002:" && tag.suffix == kind => Ok(true),
        Some(_) => Err("YAML tags are not supported".to_owned()),
    }
}

struct Builder<'a> {
    parser: Parser<std::str::Chars<'a>>,
    anchors: HashMap<usize, (Value, usize)>,
    nodes: usize,
}

impl Builder<'_> {
    fn next(&mut self) -> Parsed<Event> {
        self.parser
            .next_token()
            .map(|(event, _)| event)
            .map_err(|e| e.to_string())
    }

    fn count(&mut self, nodes: usize) -> Parsed<()> {
        self.nodes = self.nodes.saturating_add(nodes);
        if self.nodes > MAX_NODES {
            return Err("document is too large".to_owned());
        }
        Ok(())
    }

    fn node(&mut self, event: Event, depth: usize) -> Parsed<Value> {
        if depth > MAX_DEPTH {
            return Err("nested too deeply".to_owned());
        }
        let before = self.nodes;
        self.count(1)?;
        let (value, anchor) = match event {
            Event::Scalar(text, style, anchor, tag) => {
                let text_only = core_tag(tag.as_ref(), "str")?;
                let value = if text_only || style != TScalarStyle::Plain {
                    Value::String(text)
                } else {
                    resolve(text)?
                };
                (value, anchor)
            }
            Event::SequenceStart(anchor, tag) => {
                core_tag(tag.as_ref(), "seq")?;
                let mut items = Vec::new();
                loop {
                    match self.next()? {
                        Event::SequenceEnd => break,
                        event => items.push(self.node(event, depth + 1)?),
                    }
                }
                (Value::Array(items), anchor)
            }
            Event::MappingStart(anchor, tag) => {
                core_tag(tag.as_ref(), "map")?;
                let mut map = Map::new();
                loop {
                    let key = match self.next()? {
                        Event::MappingEnd => break,
                        event => key(self.node(event, depth + 1)?)?,
                    };
                    let event = self.next()?;
                    let value = self.node(event, depth + 1)?;
                    if map.insert(key, value).is_some() {
                        return Err("duplicate mapping key".to_owned());
                    }
                }
                (Value::Object(map), anchor)
            }
            Event::Alias(id) => {
                let (value, size) = self
                    .anchors
                    .get(&id)
                    .cloned()
                    .ok_or("alias refers to its own anchor")?;
                self.count(size)?;
                return Ok(value);
            }
            _ => return Err("unexpected YAML event".to_owned()),
        };
        // Anchor 0 means none.
        if anchor > 0 {
            self.anchors
                .insert(anchor, (value.clone(), self.nodes - before));
        }
        Ok(value)
    }
}

/// A mapping key, spelled as a JavaScript object spells it.
fn key(value: Value) -> Parsed<String> {
    let key = match value {
        Value::String(s) => s,
        Value::Number(n) => json::number(&n),
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Array(_) | Value::Object(_) => return Err("mapping keys must be scalars".to_owned()),
    };
    if key == "__proto__" {
        return Err("the key '__proto__' is not allowed".to_owned());
    }
    Ok(key)
}

/// Reads at most one document; an empty stream is null.
#[implements("FR-023-AC-1")]
pub(crate) fn parse(text: &str) -> Parsed<Value> {
    let mut builder = Builder {
        parser: Parser::new_from_str(text),
        anchors: HashMap::new(),
        nodes: 0,
    };
    let mut document = None;
    loop {
        match builder.next()? {
            Event::StreamEnd => return Ok(document.unwrap_or(Value::Null)),
            Event::Nothing | Event::StreamStart | Event::DocumentEnd => {}
            Event::DocumentStart => {
                if document.is_some() {
                    return Err("source contains multiple documents".to_owned());
                }
                let event = builder.next()?;
                document = Some(builder.node(event, 0)?);
            }
            _ => return Err("unexpected YAML event".to_owned()),
        }
    }
}
