//! Built-in transition conditions and interview rules.

use std::collections::{BTreeMap, HashSet};

use indexmap::IndexMap;
use ix_trace_rs::implements;
use serde_json::{json, Map, Value};

use crate::definition::{Definition, FollowUpIf, Interview, Question, QuestionType};
use crate::envelope::FollowUp;
use crate::error::{CoreError, ErrorCode, Result};
use crate::instance::Instance;
use crate::jsv;

/// Why a condition refused a transition.
#[derive(Debug, Clone)]
pub struct Failure {
    /// Stable code from the evaluator.
    pub code: String,
    /// Text of the refusal.
    pub message: String,
    /// Structured facts.
    pub details: Map<String, Value>,
}

impl Failure {
    /// A coded refusal. `details` must be an object.
    pub fn new(code: impl Into<String>, details: Value) -> Self {
        let code = code.into();
        Self {
            message: code.clone(),
            code,
            details: match details {
                Value::Object(map) => map,
                _ => Map::new(),
            },
        }
    }
}

/// `Ok` passes the transition.
pub type Verdict = std::result::Result<(), Failure>;

/// What an evaluator sees.
pub struct Context<'a> {
    /// The pinned definition.
    pub definition: &'a Definition,
    /// The run before the transition.
    pub instance: &'a Instance,
    /// Text after the first `:` of the reference.
    pub arg: &'a str,
}

/// A condition supplied by the host program.
pub type Evaluator = Box<dyn Fn(&Context<'_>) -> Verdict>;

/// Conditions a Rust host supplies, which win over every other of their name.
#[derive(Default)]
pub struct Evaluators {
    host: BTreeMap<String, Evaluator>,
}

impl Evaluators {
    /// Adds or replaces a host condition.
    pub fn register(&mut self, name: impl Into<String>, evaluator: Evaluator) {
        self.host.insert(name.into(), evaluator);
    }

    pub(crate) fn host(&self, key: &str) -> Option<&Evaluator> {
        self.host.get(key)
    }
}

/// What a built-in condition concluded.
pub(crate) enum Built {
    Verdict(Verdict),
    /// The named custom invariant decides.
    Delegate(String),
}

/// The names of the built-in conditions.
pub(crate) fn built_in(name: &str) -> Option<&'static str> {
    ["acyclic", "no_open_questions", "interview.complete"]
        .into_iter()
        .find(|known| *known == name)
}

/// What the built-in conditions read: fields of the run as it holds them.
pub(crate) struct Facts<'a> {
    pub(crate) links: Option<&'a Value>,
    pub(crate) open_questions: Option<&'a Value>,
    /// The interview `arg` names.
    pub(crate) interview: Option<&'a Interview>,
    pub(crate) items: Option<&'a Value>,
    pub(crate) arg: &'a str,
}

impl<'a> Facts<'a> {
    pub(crate) fn of(context: &Context<'a>) -> Self {
        Self {
            links: context.instance.get("links"),
            open_questions: context.instance.get("openQuestions"),
            interview: context
                .definition
                .interviews
                .as_ref()
                .and_then(|all| all.get(context.arg)),
            items: context.instance.get("items"),
            arg: context.arg,
        }
    }
}

/// Runs the built-in condition `name`; fails where reading the run throws.
#[implements("FR-015-AC-1", "FR-015-AC-3")]
pub(crate) fn run_built_in(name: &str, facts: &Facts<'_>) -> Result<Built> {
    Ok(match name {
        "acyclic" => Built::Verdict(acyclic(&jsv::elements(facts.links, "e.links")?)),
        "no_open_questions" => Built::Verdict(no_open_questions(facts.open_questions)?),
        _ => interview_complete(facts)?,
    })
}

#[implements("FR-007-AC-2", "FR-015-AC-4")]
fn interview_complete(facts: &Facts<'_>) -> Result<Built> {
    let arg = facts.arg;
    let refused = |code: &str, details: Value| Built::Verdict(Err(Failure::new(code, details)));
    if arg.is_empty() {
        return Ok(refused(
            "invariant_interview_unknown",
            json!({ "reason": "argument required: interview.complete:<interviewId>" }),
        ));
    }
    let Some(interview) = facts.interview else {
        return Ok(refused(
            "invariant_interview_unknown",
            json!({ "interviewId": arg }),
        ));
    };
    let Some(answers) = answers_of(facts.items, &interview.item_type, arg, "a")? else {
        return Ok(refused(
            "invariant_interview_no_answers",
            json!({ "interviewId": arg, "itemType": interview.item_type }),
        ));
    };
    if let Some(custom) = interview
        .completeness_rule
        .strip_prefix("custom_invariant:")
    {
        return Ok(Built::Delegate(custom.to_owned()));
    }
    Ok(Built::Verdict(completeness(interview, &answers).map_err(
        |(missing, observed, required)| {
            Failure::new(
                "invariant_interview_incomplete",
                json!({
                    "interviewId": arg,
                    "rule": interview.completeness_rule,
                    "missing": missing,
                    "observed": observed,
                    "required": required,
                }),
            )
        },
    )))
}

/// `openQuestions.length === 0`.
fn no_open_questions(open: Option<&Value>) -> Result<Verdict> {
    let count = jsv::read(open, "length")?;
    if count.as_deref().and_then(Value::as_f64) == Some(0.0) {
        return Ok(Ok(()));
    }
    Ok(Err(Failure::new(
        "open_questions_remain",
        jsv::object(&[("count", count.as_deref())]),
    )))
}

/// Iterative depth-first search, so a long chain of links cannot overflow.
#[implements("FR-015-AC-1")]
fn acyclic(links: &[Value]) -> Verdict {
    let mut adjacency: IndexMap<&str, Vec<&str>> = IndexMap::new();
    for link in links {
        let end = |first: &str, second: &str| {
            link.get(first)
                .filter(|v| !v.is_null())
                .or_else(|| link.get(second))
                .and_then(Value::as_str)
        };
        if let (Some(from), Some(to)) = (end("from", "source"), end("to", "target")) {
            adjacency.entry(from).or_default().push(to);
        }
    }
    let mut done = HashSet::new();
    let mut active = HashSet::new();
    for &root in adjacency.keys() {
        if done.contains(root) {
            continue;
        }
        let mut frames = vec![(root, 0_usize)];
        active.insert(root);
        while let Some(frame) = frames.last_mut() {
            let (node, child) = *frame;
            let Some(&next) = adjacency.get(node).and_then(|c| c.get(child)) else {
                active.remove(node);
                done.insert(node);
                frames.pop();
                continue;
            };
            frame.1 += 1;
            if active.contains(next) {
                return Err(Failure::new(
                    "dependency_cycle",
                    json!({ "from": node, "to": next }),
                ));
            }
            if !done.contains(next) {
                active.insert(next);
                frames.push((next, 0));
            }
        }
    }
    Ok(())
}

/// The answers `t.items[itemType] ?? []` holds for an interview; `callee` is
/// how the released code names that list.
fn answers_of(
    items: Option<&Value>,
    item_type: &str,
    interview_id: &str,
    callee: &str,
) -> Result<Option<Map<String, Value>>> {
    let list = jsv::member(items, item_type)?;
    let list = list.as_deref().filter(|list| !list.is_null());
    let list = match list {
        None => Vec::new(),
        some => jsv::elements(some, callee)?,
    };
    let item = list
        .iter()
        .find(|item| item.get("interviewId").and_then(Value::as_str) == Some(interview_id));
    Ok(item.and_then(Value::as_object).map(|item| {
        let mut answers = item.clone();
        for key in ["id", "interviewId", "answeredAt"] {
            answers.shift_remove(key);
        }
        answers
    }))
}

fn whole(value: &Value) -> bool {
    value.as_f64().is_some_and(|n| n.fract() == 0.0)
}

fn answered(value: Option<&Value>, kind: QuestionType) -> bool {
    let Some(value) = value else {
        return false;
    };
    match kind {
        QuestionType::Text | QuestionType::Enum => value.as_str().is_some_and(|s| !s.is_empty()),
        QuestionType::TextList => value.as_array().is_some_and(|a| !a.is_empty()),
        QuestionType::Bool => value.is_boolean(),
        QuestionType::Int => whole(value),
    }
}

/// `Err` carries the missing keys, the observed count and the required count.
fn completeness(
    interview: &Interview,
    answers: &Map<String, Value>,
) -> std::result::Result<(), (Vec<String>, u64, Value)> {
    let has = |q: &Question| answered(answers.get(&q.key), q.kind);
    if let Some(n) = interview.completeness_rule.strip_prefix("min_count:") {
        let required: f64 = n.parse().unwrap_or(f64::INFINITY);
        let observed = interview.questions.iter().filter(|q| has(q)).count();
        return if observed as f64 >= required {
            Ok(())
        } else {
            Err((Vec::new(), observed as u64, json!(required)))
        };
    }
    let missing: Vec<String> = interview
        .questions
        .iter()
        .filter(|q| q.required && !has(q))
        .map(|q| q.key.clone())
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        let required = interview.questions.iter().filter(|q| q.required).count();
        Err((missing, answers.len() as u64, json!(required)))
    }
}

fn describe(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Array(_) => "array",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Object(_) => "object",
    }
}

fn mismatch(value: &Value, kind: QuestionType) -> Option<&'static str> {
    let fits = match kind {
        QuestionType::Text | QuestionType::Enum => value.is_string(),
        QuestionType::TextList => match value.as_array() {
            Some(items) if items.iter().all(Value::is_string) => true,
            Some(_) => return Some("mixed-array"),
            None => false,
        },
        QuestionType::Bool => value.is_boolean(),
        QuestionType::Int => whole(value),
    };
    (!fits).then(|| describe(value))
}

/// Checks answers when they are recorded.
#[implements("FR-007-AC-3")]
pub fn validate_answers(interview: &Interview, answers: &Map<String, Value>) -> Result<()> {
    let question = |key: &str| interview.questions.iter().find(|q| q.key == key);
    let unknown: Vec<&String> = answers.keys().filter(|k| question(k).is_none()).collect();
    if !unknown.is_empty() {
        let names = unknown
            .iter()
            .map(|k| k.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(CoreError::new(
            ErrorCode::InterviewAnswerUnknownKey,
            format!("interview_answer_unknown_key: {names}"),
            json!({ "unknownKeys": unknown }),
        ));
    }
    let declared = || {
        answers
            .iter()
            .filter_map(|(key, value)| question(key).map(|q| (key, value, q)))
    };
    let fail = |code: ErrorCode, field: &str, violations: Vec<Value>| {
        if violations.is_empty() {
            return Ok(());
        }
        let mut details = Map::new();
        details.insert(field.to_owned(), Value::Array(violations));
        Err(CoreError::new(code, code.as_str(), Value::Object(details)))
    };
    fail(
        ErrorCode::InterviewAnswerTypeInvalid,
        "typeMismatches",
        declared()
            .filter_map(|(key, value, q)| {
                mismatch(value, q.kind).map(
                    |actual| json!({ "key": key, "expected": q.kind.as_str(), "actual": actual }),
                )
            })
            .collect(),
    )?;
    fail(
        ErrorCode::InterviewAnswerEnumInvalid,
        "enumViolations",
        declared()
            .filter_map(|(key, value, q)| {
                let options = q.options.as_ref()?;
                let text = value.as_str()?;
                (q.kind == QuestionType::Enum && !options.iter().any(|o| o == text))
                    .then(|| json!({ "key": key, "value": text, "options": options }))
            })
            .collect(),
    )?;
    fail(
        ErrorCode::InterviewAnswerMinItems,
        "minItemsViolations",
        declared()
            .filter_map(|(key, value, q)| {
                let min = q.min_items.as_ref()?;
                let observed = value.as_array().map_or(0, Vec::len);
                (q.kind == QuestionType::TextList && (observed as f64) < min.as_f64()?)
                    .then(|| json!({ "key": key, "observed": observed, "minItems": min }))
            })
            .collect(),
    )
}

/// Follow-up questions for interviews that gate a transition out of the
/// run's phase.
#[implements("FR-007-AC-5")]
pub fn follow_ups(definition: &Definition, instance: &Instance) -> Result<Vec<FollowUp>> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let Some(interviews) = &definition.interviews else {
        return Ok(out);
    };
    let phase = instance.get("phase").and_then(Value::as_str);
    let references = definition
        .transitions
        .iter()
        .filter(|t| Some(t.from.as_str()) == phase)
        .flat_map(|t| &t.invariants);
    for reference in references {
        let Some(id) = reference.strip_prefix("interview.complete:") else {
            continue;
        };
        if !seen.insert(id) {
            continue;
        }
        let Some(interview) = interviews.get(id) else {
            continue;
        };
        let items = instance.get("items");
        let Some(answers) = answers_of(items, &interview.item_type, id, "c")? else {
            continue;
        };
        for question in &interview.questions {
            let Some(rule) = question.follow_up_if else {
                continue;
            };
            if answered(answers.get(&question.key), question.kind) == (rule == FollowUpIf::NonEmpty)
            {
                out.push(FollowUp {
                    interview_id: id.to_owned(),
                    question_key: question.key.clone(),
                    prompt: question.prompt.clone(),
                });
            }
        }
    }
    Ok(out)
}
