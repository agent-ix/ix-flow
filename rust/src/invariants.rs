//! Built-in transition conditions and interview rules.

use std::collections::{BTreeMap, HashSet};

use indexmap::IndexMap;
use ix_trace_rs::implements;
use serde_json::{json, Map, Value};

use crate::definition::{Definition, FollowUpIf, Interview, Question, QuestionType};
use crate::envelope::FollowUp;
use crate::error::{CoreError, ErrorCode, Result};
use crate::instance::Instance;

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

/// The conditions available without an external provider.
#[derive(Default)]
pub struct Evaluators {
    host: BTreeMap<String, Evaluator>,
}

#[derive(Clone, Copy)]
enum Core {
    Acyclic,
    NoOpenQuestions,
    InterviewComplete,
}

fn core(name: &str) -> Option<Core> {
    match name {
        "acyclic" => Some(Core::Acyclic),
        "no_open_questions" => Some(Core::NoOpenQuestions),
        "interview.complete" => Some(Core::InterviewComplete),
        _ => None,
    }
}

/// An evaluator found for a reference.
#[derive(Clone, Copy)]
pub enum Resolved<'a> {
    /// Built in.
    #[doc(hidden)]
    Core(CoreInvariant),
    /// Supplied by the host.
    #[doc(hidden)]
    Host(&'a Evaluator),
}

/// Opaque handle of a built-in condition.
#[derive(Clone, Copy)]
pub struct CoreInvariant(Core);

impl Evaluators {
    /// Adds or replaces a host condition.
    pub fn register(&mut self, name: impl Into<String>, evaluator: Evaluator) {
        self.host.insert(name.into(), evaluator);
    }

    /// Finds the evaluator for `reference`: the whole reference first, then
    /// its name; a host evaluator wins over a built-in of the same key.
    #[implements("FR-015-AC-1", "FR-015-AC-3")]
    pub fn resolve(&self, reference: &str) -> Option<Resolved<'_>> {
        let name = reference.split(':').next().unwrap_or(reference);
        [reference, name].into_iter().find_map(|key| {
            self.host
                .get(key)
                .map(Resolved::Host)
                .or_else(|| core(key).map(|c| Resolved::Core(CoreInvariant(c))))
        })
    }

    /// Runs a resolved evaluator.
    pub fn run(&self, resolved: Resolved<'_>, context: &Context<'_>) -> Verdict {
        match resolved {
            Resolved::Host(evaluator) => evaluator(context),
            Resolved::Core(CoreInvariant(Core::Acyclic)) => acyclic(context.instance),
            Resolved::Core(CoreInvariant(Core::NoOpenQuestions)) => {
                no_open_questions(context.instance)
            }
            Resolved::Core(CoreInvariant(Core::InterviewComplete)) => {
                self.interview_complete(context)
            }
        }
    }

    #[implements("FR-007-AC-2", "FR-015-AC-4")]
    fn interview_complete(&self, context: &Context<'_>) -> Verdict {
        let arg = context.arg;
        if arg.is_empty() {
            return Err(Failure::new(
                "invariant_interview_unknown",
                json!({ "reason": "argument required: interview.complete:<interviewId>" }),
            ));
        }
        let Some(interview) = context
            .definition
            .interviews
            .as_ref()
            .and_then(|all| all.get(arg))
        else {
            return Err(Failure::new(
                "invariant_interview_unknown",
                json!({ "interviewId": arg }),
            ));
        };
        let Some(answers) = answers_of(context.instance, &interview.item_type, arg) else {
            return Err(Failure::new(
                "invariant_interview_no_answers",
                json!({ "interviewId": arg, "itemType": interview.item_type }),
            ));
        };
        if let Some(custom) = interview
            .completeness_rule
            .strip_prefix("custom_invariant:")
        {
            // Delegating to itself would never return.
            let resolved = (!custom.starts_with("interview.complete"))
                .then(|| {
                    self.host
                        .get(custom)
                        .map(Resolved::Host)
                        .or_else(|| core(custom).map(|c| Resolved::Core(CoreInvariant(c))))
                })
                .flatten();
            return match resolved {
                Some(resolved) => self.run(resolved, context),
                None => Err(Failure::new(
                    "invariant_custom_unknown",
                    json!({ "interviewId": arg, "customInvariant": custom }),
                )),
            };
        }
        completeness(interview, &answers).map_err(|(missing, observed, required)| {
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
        })
    }
}

fn no_open_questions(instance: &Instance) -> Verdict {
    match instance.open_questions.len() {
        0 => Ok(()),
        count => Err(Failure::new(
            "open_questions_remain",
            json!({ "count": count }),
        )),
    }
}

/// Iterative depth-first search, so a long chain of links cannot overflow.
#[implements("FR-015-AC-1")]
fn acyclic(instance: &Instance) -> Verdict {
    let mut adjacency: IndexMap<&str, Vec<&str>> = IndexMap::new();
    for link in &instance.links {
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

fn answers_of(
    instance: &Instance,
    item_type: &str,
    interview_id: &str,
) -> Option<Map<String, Value>> {
    let item = instance
        .items
        .get(item_type)?
        .iter()
        .find(|item| item.get("interviewId").and_then(Value::as_str) == Some(interview_id))?;
    let mut answers = item.as_object()?.clone();
    for key in ["id", "interviewId", "answeredAt"] {
        answers.shift_remove(key);
    }
    Some(answers)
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
pub fn follow_ups(definition: &Definition, instance: &Instance) -> Vec<FollowUp> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let Some(interviews) = &definition.interviews else {
        return out;
    };
    let references = definition
        .transitions
        .iter()
        .filter(|t| t.from == instance.phase)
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
        let Some(answers) = answers_of(instance, &interview.item_type, id) else {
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
    out
}
