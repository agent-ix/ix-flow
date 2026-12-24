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

/// A number too large to hold is `Infinity` in JavaScript, which it stores and
/// hashes as `null`.
fn finite(value: f64) -> Value {
    Number::from_f64(value).map_or(Value::Null, Value::Number)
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
            let digits = text.get(2..).unwrap_or_default();
            return Ok(u64::from_str_radix(digits, radix).map_or_else(
                |_| {
                    finite(
                        digits
                            .chars()
                            .filter_map(|c| c.to_digit(radix))
                            .fold(0.0, |total, digit| {
                                total * f64::from(radix) + f64::from(digit)
                            }),
                    )
                },
                Value::from,
            ));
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
    text.parse()
        .map(finite)
        .map_err(|_| "invalid number".to_owned())
}

const CORE_TAG: &str = "tag:yaml.org,2002:";

static TIMESTAMP: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^([0-9]{4})-([0-9]{1,2})-([0-9]{1,2})(?:(?:t|T|[ \t]+)([0-9]{1,2}):([0-9]{1,2}):([0-9]{1,2}(?:\.[0-9]+)?)(?:[ \t]*(Z|[-+][012]?[0-9](?::[0-9]{2})?))?)?$",
    )
});

/// The instant of a `!!timestamp`, as `toISOString` writes it.
fn timestamp(text: &str) -> Parsed<Value> {
    let bad = || "!!timestamp expects a date, starting with yyyy-mm-dd".to_owned();
    let found = TIMESTAMP.captures(text).ok_or_else(bad)?;
    let part = |i: usize| {
        found
            .get(i)
            .and_then(|m| m.as_str().parse::<i64>().ok())
            .unwrap_or(0)
    };
    let seconds: f64 = found
        .get(6)
        .map_or(Ok(0.0), |m| m.as_str().parse())
        .map_err(|_| bad())?;
    let months = part(2) - 1;
    let first = chrono::NaiveDate::from_ymd_opt(
        i32::try_from(part(1) + months.div_euclid(12)).map_err(|_| bad())?,
        u32::try_from(months.rem_euclid(12) + 1).map_err(|_| bad())?,
        1,
    )
    .and_then(|date| date.and_hms_opt(0, 0, 0))
    .ok_or_else(bad)?;
    let mut offset = 0;
    if let Some(zone) = found.get(7).map(|m| m.as_str()).filter(|z| *z != "Z") {
        let (hours, minutes) = zone
            .get(1..)
            .unwrap_or_default()
            .split_once(':')
            .unwrap_or((zone.get(1..).unwrap_or_default(), "0"));
        let number = |t: &str| t.parse::<i64>().map_err(|_| bad());
        let mut total = number(hours)? * 60 + number(minutes)?;
        // A bare hour below 30 is what the library reads as hours.
        if !zone.contains(':') && total < 30 * 60 {
            total = number(hours)? * 60;
        }
        offset = if zone.starts_with('-') { -total } else { total };
    }
    // `Date.UTC` carries each part that is past its range into the next.
    let millis = ((part(3) - 1) * 86_400 + part(4) * 3600 + (part(5) - offset) * 60) * 1000
        + (seconds * 1000.0).floor() as i64;
    let at = first
        .checked_add_signed(chrono::TimeDelta::milliseconds(millis))
        .ok_or_else(bad)?;
    let iso = at.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
    Ok(marked(json::DATE, Value::from(iso)))
}

fn marked(key: &str, value: Value) -> Value {
    let mut map = Map::new();
    map.insert(key.to_owned(), value);
    Value::Object(map)
}

/// The bytes of a `!!binary`, ignoring what is not base64 as Node does.
fn binary(text: &str) -> Value {
    let mut bytes = Vec::new();
    let (mut held, mut bits) = (0_u32, 0_u32);
    for c in text.chars().take_while(|c| *c != '=') {
        let digit = match c {
            'A'..='Z' => u32::from(c) - u32::from('A'),
            'a'..='z' => u32::from(c) - u32::from('a') + 26,
            '0'..='9' => u32::from(c) - u32::from('0') + 52,
            '+' | '-' => 62,
            '/' | '_' => 63,
            _ => continue,
        };
        held = ((held << 6) | digit) & 0x3F_FFFF;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push(Value::from((held >> bits) & 0xFF));
        }
    }
    marked(json::BYTES, Value::Array(bytes))
}

/// The value of a tagged or untagged scalar, as the TypeScript library
/// resolves it. A tag that does not fit leaves the scalar as text.
fn scalar(text: String, style: TScalarStyle, tag: Option<&Tag>) -> Parsed<Value> {
    let Some(tag) = tag else {
        return if style == TScalarStyle::Plain {
            resolve(text)
        } else {
            Ok(Value::String(text))
        };
    };
    if tag.handle != CORE_TAG {
        return Ok(Value::String(text));
    }
    let fits = match tag.suffix.as_str() {
        "timestamp" => return timestamp(&text),
        "binary" => return Ok(binary(&text)),
        "int" => [&INTEGER, &OCTAL, &HEX].iter().any(|f| f.is_match(&text)),
        "float" => FLOAT.is_match(&text) || NOT_FINITE.is_match(&text),
        "bool" => TRUE.is_match(&text) || FALSE.is_match(&text),
        "null" => NULL.is_match(&text),
        _ => false,
    };
    if fits {
        resolve(text)
    } else {
        Ok(Value::String(text))
    }
}

/// What a `!!set`, `!!omap` or `!!pairs` tag makes of its collection.
fn collection(value: Value, tag: Option<&Tag>) -> Parsed<Value> {
    let Some(suffix) = tag
        .filter(|t| t.handle == CORE_TAG)
        .map(|t| t.suffix.as_str())
    else {
        return Ok(value);
    };
    // A `Set` and a `Map` have no own keys, so both write as `{}`.
    let empty = || Value::Object(Map::new());
    match (suffix, value) {
        ("set", Value::Object(map)) if map.values().all(Value::is_null) => Ok(empty()),
        ("set", Value::Object(_)) => Err("Set items must all have null values".to_owned()),
        ("omap", Value::Array(_)) => Ok(empty()),
        ("pairs", Value::Array(items)) => items
            .into_iter()
            .map(|item| match item {
                Value::Object(map) if map.len() > 1 => {
                    Err("Each pair must have its own sequence indicator".to_owned())
                }
                Value::Object(map) => Ok(Value::Object(map)),
                other => Ok(marked(
                    &match other {
                        Value::String(s) => s,
                        Value::Number(n) => json::number(&n),
                        Value::Bool(b) => b.to_string(),
                        _ => String::new(),
                    },
                    Value::Null,
                )),
            })
            .collect::<Parsed<Vec<_>>>()
            .map(Value::Array),
        (_, value) => Ok(value),
    }
}

/// How the TypeScript library prints a node that is used as a mapping key.
#[derive(Clone)]
enum Repr {
    Scalar(String),
    Seq(Vec<Repr>),
    Map(Vec<(Repr, Repr)>),
    /// An item with the comment lines before it and the one after it.
    Noted(Vec<String>, Box<Repr>, Option<String>),
}

impl Repr {
    /// Flow style, wrapped as the library wraps it past 80 columns.
    fn flow(&self, indent: usize) -> String {
        let inner = indent + 2;
        let (open, close, lines): (char, char, Vec<String>) = match self {
            Self::Scalar(text) => return text.clone(),
            Self::Noted(_, inside, _) => return inside.flow(indent),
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
        let notes: Vec<(&[String], Option<&String>)> = match self {
            Self::Seq(items) => items.iter().map(Self::notes).collect(),
            Self::Map(pairs) => pairs.iter().map(|(k, _)| k.notes()).collect(),
            _ => Vec::new(),
        };
        let pad = " ".repeat(inner);
        let commented = notes.iter().any(|(b, a)| !b.is_empty() || a.is_some());
        let lines: Vec<String> = lines
            .into_iter()
            .zip(notes)
            .enumerate()
            .map(|(i, (line, (before, after)))| {
                let comma = if i < last { "," } else { "" };
                let lead: String = before.iter().map(|c| format!("{c}\n{pad}")).collect();
                let tail = after.map(|c| format!(" {c}")).unwrap_or_default();
                format!("{lead}{line}{comma}{tail}")
            })
            .collect();
        let width: usize = 2 + lines.iter().map(|l| l.len() + 2).sum::<usize>();
        if commented || width > 80 || lines.iter().any(|l| l.contains('\n')) {
            let body: String = lines.iter().map(|l| format!("\n{pad}{l}")).collect();
            format!("{open}{body}\n{}{close}", " ".repeat(indent))
        } else {
            format!("{open} {} {close}", lines.join(" "))
        }
    }
}

impl Repr {
    fn notes(&self) -> (&[String], Option<&String>) {
        match self {
            Self::Noted(before, _, after) => (before, after.as_ref()),
            _ => (&[], None),
        }
    }
}

/// The comments of `text`, each with whether something precedes it on its line.
fn comments(text: &[char]) -> Vec<(bool, String)> {
    let mut found = Vec::new();
    let (mut quote, mut content, mut at) = (None, false, 0);
    while let Some(&c) = text.get(at) {
        match (quote, c) {
            (_, '\n') => content = false,
            (Some('"'), '\\') => at += 1,
            (Some(open), c) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => (quote, content) = (Some(c), true),
            (None, '#')
                if at
                    .checked_sub(1)
                    .and_then(|i| text.get(i))
                    .is_none_or(|p| p.is_whitespace()) =>
            {
                let line: String = text.iter().skip(at).take_while(|c| **c != '\n').collect();
                at += line.chars().count();
                found.push((content, line.trim_end().to_owned()));
                continue;
            }
            (None, c) => content |= !c.is_whitespace(),
        }
        at += 1;
    }
    found
}

/// Attaches the comments between consecutive item starts to their items.
/// `marks` holds the start of each item and then the end of the collection.
fn annotate(items: &mut [&mut Repr], source: &[char], start: usize, marks: &[usize]) {
    let mut before: Vec<Vec<String>> = vec![Vec::new(); items.len()];
    let mut after: Vec<Option<String>> = vec![None; items.len()];
    let mut from = start;
    for (index, &to) in marks.iter().enumerate() {
        let gap = source.get(from..to.min(source.len())).unwrap_or_default();
        for (trailing, comment) in comments(gap) {
            match index.checked_sub(1) {
                Some(previous) if trailing => after[previous] = Some(comment),
                _ => {
                    if let Some(lines) = before.get_mut(index) {
                        lines.push(comment);
                    }
                }
            }
        }
        from = to;
    }
    for ((item, before), after) in items.iter_mut().zip(before).zip(after) {
        if !before.is_empty() || after.is_some() {
            let inside = std::mem::replace(*item, Repr::Scalar(String::new()));
            **item = Repr::Noted(before, Box::new(inside), after);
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
    /// The text, for the comments a printed key keeps.
    source: Vec<char>,
    /// Where the last event started.
    at: usize,
    /// The scan failure of the last event, which carries where it happened.
    failed: Option<ScanError>,
}

impl Builder<'_> {
    fn next(&mut self) -> Parsed<Event> {
        match self.parser.next_token() {
            Ok((event, marker)) => {
                self.at = marker.index();
                Ok(event)
            }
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
            Event::SequenceStart(anchor, tag) => {
                let start = self.at;
                let mut marks = Vec::new();
                let mut items = Vec::new();
                let mut reprs = Vec::new();
                loop {
                    match self.next()? {
                        Event::SequenceEnd => break,
                        event => {
                            marks.push(self.at);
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
                    marks.push(self.at);
                    annotate(
                        &mut reprs.iter_mut().collect::<Vec<_>>(),
                        &self.source,
                        start,
                        &marks,
                    );
                    repr = Repr::Seq(reprs);
                }
                (collection(Value::Array(items), tag.as_ref())?, anchor)
            }
            Event::MappingStart(anchor, tag) => {
                let start = self.at;
                let mut marks = Vec::new();
                let mut map = Map::new();
                let mut seen = HashSet::new();
                let mut reprs = Vec::new();
                loop {
                    let (key, key_repr) = match self.next()? {
                        Event::MappingEnd => break,
                        event => {
                            marks.push(self.at);
                            let nested =
                                matches!(event, Event::SequenceStart(..) | Event::MappingStart(..));
                            let (node, held, shown) =
                                self.node(event, depth + 1, keyed || nested)?;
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
                    marks.push(self.at);
                    annotate(
                        &mut reprs.iter_mut().map(|(k, _)| k).collect::<Vec<_>>(),
                        &self.source,
                        start,
                        &marks,
                    );
                    repr = Repr::Map(reprs);
                }
                (collection(Value::Object(map), tag.as_ref())?, anchor)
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
            source: text.chars().collect(),
            at: 0,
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
