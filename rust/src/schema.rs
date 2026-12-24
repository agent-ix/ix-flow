//! The definition schema, reporting what it finds in the form the TypeScript
//! runner's `zod` reports it: every issue, with its path.

use std::sync::LazyLock;

use ix_trace_rs::implements;
use regex::Regex;
use serde_json::{json, Map, Value};

use crate::json;

const PROTO: &str = "__proto__";
const SAFE_INTEGER: i64 = 9_007_199_254_740_991;
const RULE: &str = r"/^(all_required|min_count:\d+|custom_invariant:.+)$/";

static COMPLETENESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("^(all_required|min_count:[0-9]+|custom_invariant:[^\n\r\u{2028}\u{2029}]+)$")
        .unwrap_or_else(|e| unreachable!("constant pattern: {e}"))
});

const GATES: &[&str] = &["auto", "hitl", "full-auto"];
const KINDS: &[&str] = &["text", "list<text>", "enum", "bool", "int"];
const FOLLOW: &[&str] = &["nonEmpty", "empty"];
const COMMANDS: &[&str] = &[
    "advance",
    "add-item",
    "update-item",
    "link-items",
    "record-answers",
];

/// The keys of an object in the order JavaScript lists them.
fn js_entries(map: &Map<String, Value>) -> Vec<(&String, &Value)> {
    json::ordered(map, false)
}

fn received(value: Option<&Value>) -> &'static str {
    match value {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    }
}

#[derive(Clone)]
enum Step<'a> {
    Key(&'a str),
    Index(usize),
}

type Path<'a> = Vec<Step<'a>>;

fn join<'a>(path: &Path<'a>, step: Step<'a>) -> Path<'a> {
    let mut path = path.clone();
    path.push(step);
    path
}

fn shown(path: &Path<'_>) -> Value {
    path.iter()
        .map(|step| match step {
            Step::Key(key) => Value::from(*key),
            Step::Index(index) => Value::from(*index),
        })
        .collect()
}

#[derive(Default)]
struct Issues {
    list: Vec<Value>,
    /// Issues that keep the surrounding refinements from running.
    aborted: usize,
}

impl Issues {
    fn abort(&mut self, issue: Value) {
        self.aborted += 1;
        self.list.push(issue);
    }

    fn wrong(&mut self, expected: &str, path: &Path<'_>, value: Option<&Value>) {
        self.abort(json!({
            "expected": expected,
            "code": "invalid_type",
            "path": shown(path),
            "message": format!(
                "Invalid input: expected {expected}, received {}",
                received(value)
            ),
        }));
    }

    fn custom(&mut self, path: &Path<'_>, message: &str) {
        self.list
            .push(json!({ "code": "custom", "path": shown(path), "message": message }));
    }

    /// The length check, which runs on whatever has a length.
    fn non_empty(&mut self, path: &Path<'_>, value: &Value) {
        let (origin, size) = match value {
            Value::String(s) => ("string", s.len()),
            Value::Array(a) => ("array", a.len()),
            Value::Object(o) if o.get("length").and_then(Value::as_f64) == Some(0.0) => {
                ("unknown", 0)
            }
            _ => return,
        };
        if size > 0 {
            return;
        }
        let expected = match origin {
            "string" => "to have >=1 characters",
            "array" => "to have >=1 items",
            _ => "to be >=1",
        };
        self.list.push(json!({
            "origin": origin,
            "code": "too_small",
            "minimum": 1,
            "inclusive": true,
            "path": shown(path),
            "message": format!("Too small: expected {origin} {expected}"),
        }));
    }

    /// A string; `filled` also requires a character.
    fn string(&mut self, path: &Path<'_>, value: Option<&Value>, filled: bool) {
        if !matches!(value, Some(Value::String(_))) {
            self.wrong("string", path, value);
        }
        if let (true, Some(value)) = (filled, value) {
            self.non_empty(path, value);
        }
    }

    fn boolean(&mut self, path: &Path<'_>, value: Option<&Value>) {
        if !matches!(value, Some(Value::Bool(_))) {
            self.wrong("boolean", path, value);
        }
    }

    fn choice(&mut self, path: &Path<'_>, value: Option<&Value>, options: &[&str]) {
        if value
            .and_then(Value::as_str)
            .is_some_and(|v| options.contains(&v))
        {
            return;
        }
        let quoted: Vec<String> = options.iter().map(|o| format!("\"{o}\"")).collect();
        self.abort(json!({
            "code": "invalid_value",
            "values": options,
            "path": shown(path),
            "message": format!("Invalid option: expected one of {}", quoted.join("|")),
        }));
    }

    fn array<'a>(
        &mut self,
        path: &Path<'a>,
        value: Option<&'a Value>,
        filled: bool,
        mut each: impl FnMut(&mut Self, Path<'a>, &'a Value),
    ) {
        match value {
            Some(Value::Array(items)) => {
                for (index, item) in items.iter().enumerate() {
                    each(self, join(path, Step::Index(index)), item);
                }
            }
            _ => self.wrong("array", path, value),
        }
        if let (true, Some(value)) = (filled, value) {
            self.non_empty(path, value);
        }
    }

    fn record<'a>(
        &mut self,
        path: &Path<'a>,
        value: Option<&'a Value>,
        mut each: impl FnMut(&mut Self, Path<'a>, &'a str, &'a Value),
    ) {
        match value {
            Some(Value::Object(map)) => {
                for (key, item) in js_entries(map) {
                    each(self, join(path, Step::Key(key)), key, item);
                }
            }
            _ => self.wrong("record", path, value),
        }
    }

    /// A strict object: its fields in `shape` order, then the unknown keys,
    /// then `refine` unless a field made the object unusable.
    fn object<'a>(
        &mut self,
        path: &Path<'a>,
        value: &'a Value,
        shape: &[&'static str],
        mut field: impl FnMut(&mut Self, Path<'a>, &'static str, Option<&'a Value>),
        refine: impl FnOnce(&mut Self, &'a Map<String, Value>),
    ) {
        let Value::Object(map) = value else {
            self.wrong("object", path, Some(value));
            return;
        };
        let before = self.aborted;
        for name in shape {
            field(self, join(path, Step::Key(name)), name, map.get(*name));
        }
        let unknown: Vec<&String> = js_entries(map)
            .into_iter()
            .map(|(key, _)| key)
            .filter(|key| !shape.contains(&key.as_str()))
            .collect();
        if !unknown.is_empty() {
            let named: Vec<String> = unknown.iter().map(|k| format!("\"{k}\"")).collect();
            let plural = if unknown.len() > 1 { "s" } else { "" };
            self.list.push(json!({
                "code": "unrecognized_keys",
                "keys": unknown,
                "path": shown(path),
                "message": format!("Unrecognized key{plural}: {}", named.join(", ")),
            }));
        }
        if self.aborted == before {
            refine(self, map);
        }
    }

    fn min_items(&mut self, path: &Path<'_>, value: &Value) {
        let Some(number) = value.as_f64() else {
            self.wrong("number", path, Some(value));
            return;
        };
        if number.fract() != 0.0 {
            self.abort(json!({
                "expected": "int",
                "format": "safeint",
                "code": "invalid_type",
                "path": shown(path),
                "message": "Invalid input: expected int, received number",
            }));
            return;
        }
        let range = |code: &str, bound: &str, limit: i64, message: String| {
            let mut issue = Map::new();
            issue.insert("code".to_owned(), code.into());
            issue.insert(bound.to_owned(), limit.into());
            issue.insert(
                "note".to_owned(),
                "Integers must be within the safe integer range.".into(),
            );
            issue.insert("origin".to_owned(), "int".into());
            issue.insert("inclusive".to_owned(), true.into());
            issue.insert("path".to_owned(), shown(path));
            issue.insert("message".to_owned(), message.into());
            Value::Object(issue)
        };
        if number > SAFE_INTEGER as f64 {
            let message = format!("Too big: expected int to be <={SAFE_INTEGER}");
            self.list
                .push(range("too_big", "maximum", SAFE_INTEGER, message));
        }
        if number < -(SAFE_INTEGER as f64) {
            let message = format!("Too small: expected int to be >=-{SAFE_INTEGER}");
            self.list
                .push(range("too_small", "minimum", -SAFE_INTEGER, message));
        }
        if number < 0.0 {
            self.list.push(json!({
                "origin": "number",
                "code": "too_small",
                "minimum": 0,
                "inclusive": true,
                "path": shown(path),
                "message": "Too small: expected number to be >=0",
            }));
        }
    }
}

fn phase<'a>(issues: &mut Issues, path: Path<'a>, value: &'a Value) {
    issues.object(
        &path,
        value,
        &["name", "terminal", "hint"],
        |issues, path, name, value| match name {
            "name" => issues.string(&path, value, true),
            "terminal" if value.is_some() => issues.boolean(&path, value),
            "hint" if value.is_some() => issues.string(&path, value, false),
            _ => {}
        },
        |_, _| {},
    );
}

fn transition<'a>(issues: &mut Issues, path: Path<'a>, value: &'a Value) {
    issues.object(
        &path,
        value,
        &["from", "to", "invariants", "defaultGate"],
        |issues, path, name, value| match name {
            "from" | "to" => issues.string(&path, value, true),
            "invariants" if value.is_some() => {
                issues.array(&path, value, false, |issues, path, item| {
                    issues.string(&path, Some(item), true);
                });
            }
            "defaultGate" if value.is_some() => issues.choice(&path, value, GATES),
            _ => {}
        },
        |_, _| {},
    );
}

fn question<'a>(issues: &mut Issues, path: Path<'a>, value: &'a Value) {
    let shape = [
        "key",
        "prompt",
        "type",
        "required",
        "options",
        "minItems",
        "guidance",
        "followUpIf",
    ];
    let at = path.clone();
    issues.object(
        &path,
        value,
        &shape,
        |issues, path, name, value| match (name, value) {
            ("key" | "prompt", _) => issues.string(&path, value, true),
            ("type", _) => issues.choice(&path, value, KINDS),
            ("required", _) => issues.boolean(&path, value),
            ("options", Some(_)) => {
                issues.array(&path, value, false, |issues, path, item| {
                    issues.string(&path, Some(item), true);
                });
            }
            ("minItems", Some(value)) => issues.min_items(&path, value),
            ("guidance", Some(_)) => issues.string(&path, value, false),
            ("followUpIf", Some(_)) => issues.choice(&path, value, FOLLOW),
            _ => {}
        },
        |issues, map| {
            let options = map.get("options").and_then(Value::as_array);
            if map.get("type").and_then(Value::as_str) == Some("enum")
                && options.is_none_or(Vec::is_empty)
            {
                issues.custom(
                    &join(&at, Step::Key("options")),
                    "interview_enum_options_missing",
                );
            }
        },
    );
}

fn interview<'a>(issues: &mut Issues, path: Path<'a>, value: &'a Value) {
    let at = path.clone();
    issues.object(
        &path,
        value,
        &["itemType", "completenessRule", "questions"],
        |issues, path, name, value| match name {
            "itemType" => issues.string(&path, value, true),
            "completenessRule" if value.is_some() => match value.and_then(Value::as_str) {
                Some(rule) if !COMPLETENESS.is_match(rule) => {
                    issues.list.push(json!({
                        "origin": "string",
                        "code": "invalid_format",
                        "format": "regex",
                        "pattern": RULE,
                        "path": shown(&path),
                        "message": format!("Invalid string: must match pattern {RULE}"),
                    }));
                }
                Some(_) => {}
                None => issues.wrong("string", &path, value),
            },
            "questions" => issues.array(&path, value, true, question),
            _ => {}
        },
        |issues, map| {
            let mut seen = Vec::new();
            let questions = map.get("questions").and_then(Value::as_array);
            for (index, question) in questions.into_iter().flatten().enumerate() {
                let key = question.get("key");
                if seen.contains(&key) {
                    let mut path = join(&at, Step::Key("questions"));
                    path.extend([Step::Index(index), Step::Key("key")]);
                    issues.custom(&path, "interview_key_duplicate");
                }
                seen.push(key);
            }
        },
    );
}

fn safe_relative(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\0')
        && !path.split('/').any(|segment| segment == "..")
}

fn template<'a>(issues: &mut Issues, path: Path<'a>, value: &'a Value) {
    let at = path.clone();
    issues.object(
        &path,
        value,
        &["source", "target", "variant", "frontmatterSchema", "phase"],
        |issues, path, name, value| {
            if value.is_some() || name == "source" || name == "target" {
                issues.string(&path, value, true);
            }
        },
        |issues, map| {
            for field in ["source", "target"] {
                if !map
                    .get(field)
                    .and_then(Value::as_str)
                    .is_some_and(safe_relative)
                {
                    issues.custom(&join(&at, Step::Key(field)), "template_path_invalid");
                }
            }
        },
    );
}

fn step<'a>(issues: &mut Issues, path: Path<'a>, value: &'a Value) {
    let Value::Object(map) = value else {
        issues.abort(json!({
            "code": "invalid_type",
            "expected": "object",
            "path": shown(&path),
            "message": format!(
                "Invalid input: expected object, received {}",
                received(Some(value))
            ),
        }));
        return;
    };
    let shape: &[&str] = match map.get("command").and_then(Value::as_str) {
        Some("advance") => &["command", "to"],
        Some("add-item") => &["command", "type", "item"],
        Some("update-item") => &["command", "type", "itemId", "patch"],
        Some("link-items") => &["command", "link"],
        Some("record-answers") => &["command", "interviewId", "answers", "merge"],
        _ => {
            let quoted: Vec<String> = COMMANDS.iter().map(|c| format!("'{c}'")).collect();
            issues.abort(json!({
                "code": "invalid_union",
                "errors": [],
                "note": "No matching discriminator",
                "discriminator": "command",
                "options": COMMANDS,
                "path": shown(&join(&path, Step::Key("command"))),
                "message": format!(
                    "Invalid discriminator value. Expected {}",
                    quoted.join(" | ")
                ),
            }));
            return;
        }
    };
    issues.object(
        &path,
        value,
        shape,
        |issues, path, name, value| match name {
            "to" | "type" | "itemId" | "interviewId" => issues.string(&path, value, true),
            "item" | "patch" | "link" if value.is_none() => {
                issues.abort(json!({
                    "code": "invalid_type",
                    "expected": "nonoptional",
                    "path": shown(&path),
                    "message": "Invalid input: expected nonoptional, received undefined",
                }));
            }
            "answers" => issues.record(&path, value, |_, _, _, _| {}),
            "merge" if value.is_some() => issues.boolean(&path, value),
            _ => {}
        },
        |_, _| {},
    );
}

fn recipe<'a>(issues: &mut Issues, path: Path<'a>, key: &'a str, value: &'a Value) {
    if key.is_empty() {
        issues.abort(json!({
            "code": "invalid_key",
            "origin": "record",
            "issues": [{
                "origin": "string",
                "code": "too_small",
                "minimum": 1,
                "inclusive": true,
                "path": [],
                "message": "Too small: expected string to have >=1 characters",
            }],
            "path": shown(&path),
            "message": "Invalid key in record",
        }));
        return;
    }
    issues.object(
        &path,
        value,
        &["description", "steps"],
        |issues, path, name, value| match name {
            "description" if value.is_some() => issues.string(&path, value, false),
            "steps" => issues.array(&path, value, true, step),
            _ => {}
        },
        |_, _| {},
    );
}

fn refine_definition(issues: &mut Issues, def: &Map<String, Value>) {
    let text = |value: Option<&Value>| value.and_then(Value::as_str).map(str::to_owned);
    let list = |name: &str| {
        def.get(name)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    };
    let table = |name: &str| {
        def.get(name)
            .and_then(Value::as_object)
            .map(js_entries)
            .unwrap_or_default()
    };
    let phases: Vec<String> = list("phases").filter_map(|p| text(p.get("name"))).collect();
    let declared = |value: Option<&Value>| text(value).is_some_and(|name| phases.contains(&name));
    let top = |name: &'static str| vec![Step::Key(name)];
    if !declared(def.get("initialPhase")) {
        issues.custom(
            &top("initialPhase"),
            "initialPhase must reference a declared phase",
        );
    }
    for (index, transition) in list("transitions").enumerate() {
        for end in ["from", "to"] {
            if !declared(transition.get(end)) {
                let path = vec![Step::Key("transitions"), Step::Index(index), Step::Key(end)];
                issues.custom(
                    &path,
                    &format!("transition.{end} must reference a declared phase"),
                );
            }
        }
    }
    let item_schemas = def.get("itemSchemas").and_then(Value::as_object);
    let declares = |name: &str| item_schemas.is_some_and(|map| map.contains_key(name));
    let mut seen = Vec::new();
    for (index, item_type) in list("systemOwnedItemTypes").enumerate() {
        let name = item_type.as_str().unwrap_or_default();
        let path = vec![Step::Key("systemOwnedItemTypes"), Step::Index(index)];
        if seen.contains(&name) {
            issues.custom(&path, "system_owned_item_type_duplicate");
        }
        seen.push(name);
        if !declares(name) {
            issues.custom(&path, &format!("system_owned_item_type_unknown: {name}"));
        }
    }
    for (id, interview) in table("interviews") {
        let name = text(interview.get("itemType")).unwrap_or_default();
        // `in` also finds what every JavaScript object inherits.
        let inherited = [
            PROTO,
            "constructor",
            "hasOwnProperty",
            "isPrototypeOf",
            "propertyIsEnumerable",
            "toLocaleString",
            "toString",
            "valueOf",
        ];
        if !declares(&name) && !inherited.contains(&name.as_str()) {
            let path = vec![
                Step::Key("interviews"),
                Step::Key(id),
                Step::Key("itemType"),
            ];
            issues.custom(&path, &format!("interview_item_type_unknown: {name}"));
        }
    }
    let mut targets: Vec<(String, &str)> = Vec::new();
    for (id, template) in table("artifactTemplates") {
        let at = |field: &'static str| {
            vec![
                Step::Key("artifactTemplates"),
                Step::Key(id),
                Step::Key(field),
            ]
        };
        let phase = text(template.get("phase")).filter(|p| !p.is_empty());
        if phase.is_some_and(|p| !phases.contains(&p)) {
            issues.custom(
                &at("phase"),
                "artifactTemplates.phase must reference a declared phase",
            );
        }
        let target = text(template.get("target")).unwrap_or_default();
        if target.contains("${") {
            continue;
        }
        match targets.iter().find(|(seen, _)| *seen == target) {
            Some((_, prior)) => issues.custom(
                &at("target"),
                &format!("template_target_duplicate: shares target with {prior}"),
            ),
            None => targets.push((target, id)),
        }
    }
}

fn definition(issues: &mut Issues, value: &Value) {
    let shape = [
        "name",
        "version",
        "description",
        "initialPhase",
        "phases",
        "transitions",
        "itemSchemas",
        "systemOwnedItemTypes",
        "linkSchemas",
        "artifactTemplates",
        "interviews",
        "recipes",
    ];
    issues.object(
        &Vec::new(),
        value,
        &shape,
        |issues, path, name, value| match name {
            "name" | "version" | "initialPhase" => issues.string(&path, value, true),
            "phases" => issues.array(&path, value, true, phase),
            _ if value.is_none() => {}
            "description" => issues.string(&path, value, false),
            "transitions" => issues.array(&path, value, false, transition),
            "itemSchemas" | "linkSchemas" => issues.record(&path, value, |_, _, _, _| {}),
            "systemOwnedItemTypes" => {
                issues.array(&path, value, false, |issues, path, item| {
                    issues.string(&path, Some(item), true);
                });
            }
            "artifactTemplates" => {
                issues.record(&path, value, |issues, path, _, item| {
                    template(issues, path, item);
                });
            }
            "interviews" => {
                issues.record(&path, value, |issues, path, _, item| {
                    interview(issues, path, item);
                });
            }
            "recipes" => issues.record(&path, value, recipe),
            _ => {}
        },
        refine_definition,
    );
}

/// Removes the `__proto__` entry of every record of a definition, as `zod`
/// leaves it out of what it parses: it is neither checked, run nor hashed.
#[implements("FR-014-AC-1")]
pub(crate) fn drop_proto_entries(value: &mut Value) {
    let drop = |record: Option<&mut Value>| {
        if let Some(Value::Object(map)) = record {
            map.shift_remove(PROTO);
        }
    };
    for name in [
        "itemSchemas",
        "linkSchemas",
        "artifactTemplates",
        "interviews",
        "recipes",
    ] {
        drop(value.get_mut(name));
    }
    let recipes = value.get_mut("recipes").and_then(Value::as_object_mut);
    for (_, recipe) in recipes.into_iter().flatten() {
        let steps = recipe.get_mut("steps").and_then(Value::as_array_mut);
        for step in steps.into_iter().flatten() {
            drop(step.get_mut("answers"));
        }
    }
}

/// The message of the TypeScript runner's error for an invalid definition.
#[implements("FR-014-AC-2", "FR-014-AC-3", "FR-014-AC-4", "FR-014-AC-5")]
pub(crate) fn check(value: &Value) -> Result<(), String> {
    let mut issues = Issues::default();
    definition(&mut issues, value);
    if issues.list.is_empty() {
        Ok(())
    } else {
        Err(json::pretty(&Value::Array(issues.list)))
    }
}

fn keep(value: &mut Value, fields: &[&str]) {
    if let Value::Object(map) = value {
        map.retain(|key, _| fields.contains(&key.as_str()));
    }
}

fn each(value: Option<&mut Value>, apply: impl Fn(&mut Value)) {
    match value {
        Some(Value::Array(items)) => items.iter_mut().for_each(apply),
        Some(Value::Object(map)) => map.values_mut().for_each(apply),
        _ => {}
    }
}

/// A host's definition without the properties the runner does not read. The
/// TypeScript runner does not validate these, so they must not stop a run.
pub(crate) fn readable(mut value: Value) -> Value {
    keep(
        &mut value,
        &[
            "name",
            "version",
            "description",
            "initialPhase",
            "phases",
            "transitions",
            "itemSchemas",
            "systemOwnedItemTypes",
            "linkSchemas",
            "artifactTemplates",
            "interviews",
            "recipes",
        ],
    );
    each(value.get_mut("phases"), |phase| {
        keep(phase, &["name", "terminal", "hint"]);
    });
    each(value.get_mut("transitions"), |transition| {
        keep(transition, &["from", "to", "invariants", "defaultGate"]);
    });
    each(value.get_mut("artifactTemplates"), |template| {
        keep(
            template,
            &["source", "target", "variant", "frontmatterSchema", "phase"],
        );
    });
    each(value.get_mut("interviews"), |interview| {
        keep(interview, &["itemType", "completenessRule", "questions"]);
        each(interview.get_mut("questions"), |question| {
            keep(
                question,
                &[
                    "key",
                    "prompt",
                    "type",
                    "required",
                    "options",
                    "minItems",
                    "guidance",
                    "followUpIf",
                ],
            );
            if let Value::Object(map) = question {
                map.entry("required").or_insert(Value::Bool(false));
            }
        });
    });
    each(value.get_mut("recipes"), |recipe| {
        keep(recipe, &["description", "steps"]);
        each(recipe.get_mut("steps"), |step| {
            let fields: &[&str] = match step.get("command").and_then(Value::as_str) {
                Some("advance") => &["command", "to"],
                Some("add-item") => &["command", "type", "item"],
                Some("update-item") => &["command", "type", "itemId", "patch"],
                Some("link-items") => &["command", "link"],
                _ => &["command", "interviewId", "answers", "merge"],
            };
            keep(step, fields);
        });
    });
    value
}
