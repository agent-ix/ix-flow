//! YAML as the TypeScript runner reads it: the YAML 1.2 core schema.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use ix_trace_rs::implements;
use regex::Regex;
use serde_json::{Map, Number, Value};
use yaml_rust2::parser::{Event, Parser, Tag};
use yaml_rust2::scanner::{ScanError, TScalarStyle};

use crate::json::{self, MAX_DEPTH};

/// Most values aliases may add to one document, so they cannot multiply.
const MAX_NODES: usize = 100_000;

/// Most `uses * weight` of one anchor, the limit the TypeScript library sets.
const MAX_ALIAS_COUNT: usize = 100;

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
        // Stored and hashed as `null`, which is what the TypeScript runner writes.
        return Ok(Value::Null);
    } else if !FLOAT.is_match(&text) {
        return Ok(Value::String(text));
    }
    finite(
        text.parse()
            .map_err(|_| "number is not finite".to_owned())?,
    )
}

/// The value of a tagged or untagged scalar, as the core schema resolves it.
/// A tag the schema does not know leaves the scalar as text.
fn scalar(text: String, style: TScalarStyle, tag: Option<&Tag>) -> Parsed<Value> {
    let Some(tag) = tag else {
        return if style == TScalarStyle::Plain {
            resolve(text)
        } else {
            Ok(Value::String(text))
        };
    };
    let resolved = if tag.handle == "tag:yaml.org,2002:" {
        resolve(text.clone()).ok().filter(|value| {
            matches!(
                (tag.suffix.as_str(), value),
                ("int" | "float", Value::Number(_))
                    | ("bool", Value::Bool(_))
                    | ("null", Value::Null)
            )
        })
    } else {
        None
    };
    Ok(resolved.unwrap_or(Value::String(text)))
}

/// How the TypeScript library prints a node that is used as a mapping key.
#[derive(Clone)]
enum Repr {
    Scalar(String),
    Seq(Vec<Repr>),
    Map(Vec<(Repr, Repr)>),
}

impl Repr {
    /// Flow style, wrapped as the library wraps it past 80 columns.
    fn flow(&self, indent: usize) -> String {
        let inner = indent + 2;
        let (open, close, lines): (char, char, Vec<String>) = match self {
            Self::Scalar(text) => return text.clone(),
            Self::Seq(items) => ('[', ']', items.iter().map(|i| i.flow(inner)).collect()),
            Self::Map(pairs) => (
                '{',
                '}',
                pairs
                    .iter()
                    .map(|(k, v)| format!("{}: {}", k.flow(inner), v.flow(inner)))
                    .collect(),
            ),
        };
        if lines.is_empty() {
            return format!("{open}{close}");
        }
        let last = lines.len() - 1;
        let lines: Vec<String> = lines
            .into_iter()
            .enumerate()
            .map(|(i, line)| if i < last { format!("{line},") } else { line })
            .collect();
        let width: usize = 2 + lines.iter().map(|l| l.len() + 2).sum::<usize>();
        if width > 80 || lines.iter().any(|l| l.contains('\n')) {
            let pad = " ".repeat(inner);
            let body: String = lines.iter().map(|l| format!("\n{pad}{l}")).collect();
            format!("{open}{body}\n{}{close}", " ".repeat(indent))
        } else {
            format!("{open} {} {close}", lines.join(" "))
        }
    }
}

fn scalar_repr(text: &str, style: TScalarStyle) -> Repr {
    Repr::Scalar(match style {
        TScalarStyle::DoubleQuoted => json::compact(&Value::from(text)),
        TScalarStyle::SingleQuoted => format!("'{}'", text.replace('\'', "''")),
        _ if text.is_empty() => "null".to_owned(),
        _ => text.to_owned(),
    })
}

/// What a node contributes to the alias count of an anchor holding it.
#[derive(Clone, Default)]
struct Holds {
    scalar: bool,
    aliases: Vec<usize>,
}

impl Holds {
    fn add(&mut self, other: Holds) {
        self.scalar |= other.scalar;
        for id in other.aliases {
            if !self.aliases.contains(&id) {
                self.aliases.push(id);
            }
        }
    }
}

struct Anchor {
    value: Value,
    repr: Repr,
    size: usize,
    holds: Holds,
    uses: usize,
    /// Fixed at the first alias, as the TypeScript library fixes it.
    weight: Option<usize>,
}

struct Builder<'a> {
    parser: Parser<std::str::Chars<'a>>,
    anchors: HashMap<usize, Anchor>,
    nodes: usize,
    expanded: usize,
    /// The scan failure of the last event, which carries where it happened.
    failed: Option<ScanError>,
}

impl Builder<'_> {
    fn next(&mut self) -> Parsed<Event> {
        match self.parser.next_token() {
            Ok((event, _)) => Ok(event),
            Err(e) => {
                let text = e.to_string();
                self.failed = Some(e);
                Err(text)
            }
        }
    }

    fn count(&mut self, nodes: usize) {
        self.nodes = self.nodes.saturating_add(nodes);
    }

    /// Counts values an alias repeats.
    fn expand(&mut self, nodes: usize) -> Parsed<()> {
        self.count(nodes);
        self.expanded = self.expanded.saturating_add(nodes);
        if self.expanded > MAX_NODES {
            return Err("document expands too far".to_owned());
        }
        Ok(())
    }

    fn weight(&self, holds: &Holds) -> usize {
        holds
            .aliases
            .iter()
            .filter_map(|id| self.anchors.get(id))
            .map(|a| a.uses.saturating_mul(a.weight.unwrap_or(0)))
            .fold(usize::from(holds.scalar), usize::max)
    }

    fn alias(&mut self, id: usize) -> Parsed<(Value, Repr)> {
        let anchor = self
            .anchors
            .get(&id)
            .ok_or("alias refers to its own anchor")?;
        let weight = anchor.weight.unwrap_or_else(|| self.weight(&anchor.holds));
        let anchor = self.anchors.get_mut(&id).ok_or("unknown alias")?;
        anchor.weight = Some(weight);
        anchor.uses += 1;
        if anchor.uses.saturating_mul(weight) > MAX_ALIAS_COUNT {
            return Err("excessive alias count".to_owned());
        }
        let (value, repr, size) = (anchor.value.clone(), anchor.repr.clone(), anchor.size);
        self.expand(size)?;
        Ok((value, repr))
    }

    /// Reads one node. `keyed` asks for its printed form, needed inside a key.
    fn node(&mut self, event: Event, depth: usize, keyed: bool) -> Parsed<(Value, Holds, Repr)> {
        if depth > MAX_DEPTH {
            return Err("nested too deeply".to_owned());
        }
        let before = self.nodes;
        self.count(1);
        let mut holds = Holds::default();
        let mut repr = Repr::Scalar(String::new());
        let (value, anchor) = match event {
            Event::Scalar(text, style, anchor, tag) => {
                if keyed || anchor > 0 {
                    repr = scalar_repr(&text, style);
                }
                holds.scalar = true;
                (scalar(text, style, tag.as_ref())?, anchor)
            }
            Event::SequenceStart(anchor, _) => {
                let mut items = Vec::new();
                let mut reprs = Vec::new();
                loop {
                    match self.next()? {
                        Event::SequenceEnd => break,
                        event => {
                            let (item, held, shown) = self.node(event, depth + 1, keyed)?;
                            holds.add(held);
                            items.push(item);
                            if keyed {
                                reprs.push(shown);
                            }
                        }
                    }
                }
                if keyed {
                    repr = Repr::Seq(reprs);
                }
                (Value::Array(items), anchor)
            }
            Event::MappingStart(anchor, _) => {
                let mut map = Map::new();
                let mut seen = HashSet::new();
                let mut reprs = Vec::new();
                loop {
                    let (key, key_repr) = match self.next()? {
                        Event::MappingEnd => break,
                        event => {
                            let collection =
                                matches!(event, Event::SequenceStart(..) | Event::MappingStart(..));
                            let (node, held, shown) =
                                self.node(event, depth + 1, keyed || collection)?;
                            holds.add(held);
                            (key(node, &shown, &mut seen)?, shown)
                        }
                    };
                    let event = self.next()?;
                    let (value, held, shown) = self.node(event, depth + 1, keyed)?;
                    holds.add(held);
                    if keyed {
                        reprs.push((key_repr, shown));
                    }
                    // Keys that differ in YAML and spell one property: the last wins.
                    map.insert(key, value);
                }
                if keyed {
                    repr = Repr::Map(reprs);
                }
                (Value::Object(map), anchor)
            }
            Event::Alias(id) => {
                let (value, repr) = self.alias(id)?;
                holds.aliases.push(id);
                return Ok((value, holds, repr));
            }
            _ => return Err("unexpected YAML event".to_owned()),
        };
        // Anchor 0 means none.
        if anchor > 0 {
            self.anchors.insert(
                anchor,
                Anchor {
                    value: value.clone(),
                    repr: repr.clone(),
                    size: self.nodes - before,
                    holds: holds.clone(),
                    uses: 1,
                    weight: None,
                },
            );
        }
        Ok((value, holds, repr))
    }
}

/// A mapping key, spelled as a JavaScript object spells it. The same scalar
/// written twice is refused, as the TypeScript library refuses it.
fn key(value: Value, repr: &Repr, seen: &mut HashSet<String>) -> Parsed<String> {
    let kind = std::mem::discriminant(&value);
    let key = match value {
        Value::Array(_) | Value::Object(_) => return Ok(repr.flow(0)),
        Value::String(s) => s,
        Value::Number(n) => json::number(&n),
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
    };
    if !seen.insert(format!("{kind:?}{key}")) {
        return Err("duplicate mapping key".to_owned());
    }
    if key == "__proto__" {
        return Err("the key '__proto__' is not allowed".to_owned());
    }
    Ok(key)
}

static SURROGATE_ESCAPE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\\u([dD][89a-fA-F][0-9a-fA-F]{2})"));
static RESERVED_ESCAPE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\\U0010([dD][89a-fA-F][0-9a-fA-F]{2}|[eE]000)"));
static MARKED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\\U0010[eE]000\\U0010([dD][89a-fA-F][0-9a-fA-F]{2}|[eE]000)|\\U0010([dD][89a-fA-F][0-9a-fA-F]{2})",
    )
});

/// The scanner refuses a `\u` surrogate escape, so each is respelled as the
/// escape of its sentinel; `true` when anything was respelled.
fn respell(text: &str) -> (String, bool) {
    if !SURROGATE_ESCAPE.is_match(text) && !RESERVED_ESCAPE.is_match(text) {
        return (text.to_owned(), false);
    }
    let marked = RESERVED_ESCAPE.replace_all(text, r"\U0010E000\U0010${1}");
    let respelled = SURROGATE_ESCAPE.replace_all(&marked, r"\U0010${1}");
    (respelled.into_owned(), true)
}

/// Restores respelled text where the scanner read it literally, and joins the
/// two halves of a surrogate pair.
fn restore(value: &mut Value, respelled: bool) {
    let fix = |text: &str| -> String {
        let literal = if respelled {
            MARKED
                .replace_all(text, |found: &regex::Captures<'_>| match found.get(1) {
                    Some(genuine) => format!(r"\U0010{}", genuine.as_str()),
                    None => format!(r"\u{}", &found[2]),
                })
                .into_owned()
        } else {
            text.to_owned()
        };
        join_pairs(&literal)
    };
    match value {
        Value::String(s) => *s = fix(s),
        Value::Array(items) => items.iter_mut().for_each(|v| restore(v, respelled)),
        Value::Object(map) => {
            *map = std::mem::take(map)
                .into_iter()
                .map(|(k, mut v)| {
                    restore(&mut v, respelled);
                    (fix(&k), v)
                })
                .collect();
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn join_pairs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == json::ESCAPE {
            out.push(c);
            out.extend(chars.next());
            continue;
        }
        let joined = json::surrogate(c).and_then(|high| {
            let low = json::surrogate(*chars.peek()?)?;
            char::decode_utf16([high, low]).next()?.ok()
        });
        match joined {
            Some(whole) => {
                chars.next();
                out.push_str(&json::shield(&whole.to_string()));
            }
            None => out.push(c),
        }
    }
    out
}

/// The scanner refuses a tab straight after a mapping colon. A space before the
/// tab says the same thing and it accepts that.
fn space_after_colon(text: &str, at: usize) -> Option<String> {
    let mut chars: Vec<char> = text.chars().collect();
    let mut index = at.min(chars.len());
    while index > 0 && matches!(chars.get(index - 1), Some('\t' | ' ')) {
        index -= 1;
    }
    (index > 0 && chars.get(index - 1) == Some(&':') && chars.get(index) == Some(&'\t')).then(
        || {
            chars.insert(index, ' ');
            chars.into_iter().collect()
        },
    )
}

fn document(builder: &mut Builder<'_>) -> Parsed<Value> {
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
                document = Some(builder.node(event, 0, false)?.0);
            }
            _ => return Err("unexpected YAML event".to_owned()),
        }
    }
}

/// Reads at most one document; an empty stream is null.
#[implements("FR-023-AC-1")]
pub(crate) fn parse(text: &str) -> Parsed<Value> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let (mut text, respelled) = respell(&json::shield(text));
    // Each retry mends one colon, so the tabs bound the retries.
    let mut retries = text.matches(":\t").count();
    loop {
        let mut builder = Builder {
            parser: Parser::new_from_str(&text),
            anchors: HashMap::new(),
            nodes: 0,
            expanded: 0,
            failed: None,
        };
        let read = document(&mut builder);
        let mended = builder
            .failed
            .as_ref()
            .filter(|e| {
                retries > 0
                    && e.info()
                        .contains("must be followed by a valid YAML whitespace")
            })
            .and_then(|e| space_after_colon(&text, e.marker().index()));
        if let Some(mended) = mended {
            text = mended;
            retries -= 1;
            continue;
        }
        return read.map(|mut value| {
            restore(&mut value, respelled);
            value
        });
    }
}
