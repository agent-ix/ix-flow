//! The workflow operations behind the commands.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::LazyLock;

use indexmap::IndexMap;
use ix_trace_rs::implements;
use serde::Deserialize as _;
use serde_json::{json, Map, Value};

use crate::definition::{GateMode, Pinned, RecipeStep, Transition};
use crate::envelope::{
    Completed, Data, Edge, Envelope, ErrorBody, Failed, FollowUp, NextAction, Progress,
    RecipeStepRun,
};
use crate::error::{CoreError, ErrorCode, Result};
use crate::event::{verify_chain, Actor, ActorKind, Event, GENESIS_HASH};
use crate::instance::{Gate, GateAck, Instance, SkillPathRef, TargetRef};
use crate::invariants::{
    built_in, follow_ups, run_built_in, validate_answers, Built, Context, Evaluator, Evaluators,
    Facts, Failure, Verdict,
};
use crate::js::{NodeHost, Peer};
use crate::json;
use crate::shapes;
use crate::skill::{load_skill_with, Workflow};
use crate::store::{check_id, Runs, Store};
use crate::template::{self, ArtifactRecord, Roots, Scope};

/// Version of this program.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The version reported: the npm package's when its launcher names it, since a
/// release moves only `package.json`.
pub fn version() -> &'static str {
    static REPORTED: LazyLock<String> = LazyLock::new(|| {
        std::env::var("IX_FLOW_VERSION")
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| VERSION.to_owned())
    });
    &REPORTED
}

const WRITER_VERSION: &str = "0.1.0";

/// What a new run is made from.
#[derive(Debug, Clone, Default)]
pub struct CreateInput {
    /// Run id; random when absent.
    pub id: Option<String>,
    /// Workflow name.
    pub definition_name: Option<String>,
    /// Display name; the workflow name when absent.
    pub name: Option<String>,
    /// What the run is about.
    pub targets: Vec<TargetRef>,
    /// Skill directory; name mode when absent.
    pub skill_path: Option<PathBuf>,
    /// Gate mode for every transition of this run.
    pub gate_mode: Option<GateMode>,
    /// Gate mode per transition key, applied after `gate_mode`.
    pub gates: Vec<(String, GateMode)>,
}

/// An approval.
#[derive(Debug, Clone, Default)]
pub struct AckInput {
    /// Gate token.
    pub token: String,
    /// Approver; the runner's actor when absent.
    pub reviewer: Option<String>,
    /// Note.
    pub note: Option<String>,
}

/// What an operation produced, before it becomes an envelope.
struct Outcome {
    ok: bool,
    state: &'static str,
    data: Data,
    events: Vec<Event>,
    error: Option<ErrorBody>,
    recipe_steps: Option<Vec<RecipeStepRun>>,
    interview_followups: Option<Vec<FollowUp>>,
}

impl Outcome {
    fn new(data: Data, events: Vec<Event>) -> Self {
        Self {
            ok: true,
            state: "ok",
            data,
            events,
            error: None,
            recipe_steps: None,
            interview_followups: None,
        }
    }

    fn instance(instance: Instance, events: Vec<Event>) -> Self {
        Self::new(Data::Instance(Box::new(instance)), events)
    }
}

/// A change to a run: the next state, the event kind and its payload.
type Mutation = (Instance, &'static str, Value);

/// Runs workflow operations against one state directory.
pub struct Runner {
    store: Box<dyn Runs>,
    /// Where relative skill paths and artifacts are rooted; unknown for a
    /// host's own store.
    state_parent: Option<PathBuf>,
    cwd: PathBuf,
    actor: Actor,
    evaluators: Evaluators,
    registry: IndexMap<String, (String, Workflow)>,
    clock: Source,
    ids: Source,
    js: Rc<dyn Peer>,
    /// Names of the conditions a JavaScript caller supplies.
    caller: Vec<String>,
}

/// A supplier of instants or ids, which a host may replace.
pub type Source = Box<dyn Fn() -> Result<String>>;

/// The evaluator that owns a reference.
enum Found<'a> {
    Host(&'a Evaluator),
    Core(&'static str),
    Script(Rc<dyn Peer>, Option<u64>),
}

/// The current instant as an RFC 3339 string with milliseconds.
fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn item_id(item: &Value) -> Option<&str> {
    item.get("id")?.as_str()
}

fn require_object<'a>(value: &'a Value, label: &str) -> Result<&'a Map<String, Value>> {
    value.as_object().ok_or_else(|| {
        CoreError::new(
            ErrorCode::JsonObjectRequired,
            format!("Workflow {label} must be a JSON object."),
            json!({ "label": label }),
        )
    })
}

fn system_owned(id: &str, item_type: &str) -> CoreError {
    CoreError::new(
        ErrorCode::ItemSystemOwned,
        format!("Workflow item type '{item_type}' is system-owned."),
        json!({ "id": id, "type": item_type }),
    )
}

fn item_id_required<'a>(id: &str, item_type: &str, item: &'a Value) -> Result<&'a str> {
    require_object(item, "item")?;
    item_id(item).filter(|s| !s.is_empty()).ok_or_else(|| {
        CoreError::new(
            ErrorCode::ItemIdRequired,
            "Workflow item must include a non-empty string id.",
            json!({ "id": id, "type": item_type }),
        )
    })
}

/// The items of one type; none when the run holds no list for it.
fn items_of<'a>(instance: &'a Instance, item_type: &str) -> &'a [Value] {
    instance
        .items
        .get(item_type)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// The list to add an item of one type to.
fn list_of<'a>(instance: &'a mut Instance, item_type: &str) -> Result<&'a mut Vec<Value>> {
    shapes::spread(&mut instance.items);
    instance
        .items
        .entry(item_type.to_owned())
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or_else(|| CoreError::command_failed(format!("items '{item_type}' is not a list")))
}

fn last_hash(instance: &Instance) -> String {
    instance
        .events
        .last()
        // An array has no hash, so the TypeScript runner chains onto the start.
        .filter(|event| !shapes::is_array(&event.extra))
        .map_or_else(|| GENESIS_HASH.to_owned(), |e| e.hash.clone())
}

fn encode<T: serde::Serialize>(value: &T) -> Result<Value> {
    serde_json::to_value(value).map_err(|e| CoreError::command_failed(e.to_string()))
}

/// The own enumerable properties `Object.keys` finds in `value`.
fn object_keys(value: Option<&Value>) -> Result<Map<String, Value>> {
    let indexed = |items: Vec<Value>| {
        items
            .into_iter()
            .enumerate()
            .map(|(index, item)| (index.to_string(), item))
            .collect()
    };
    Ok(match value {
        None | Some(Value::Null) => {
            return Err(CoreError::command_failed(
                "Cannot convert undefined or null to object",
            ))
        }
        Some(Value::Object(map)) => map.clone(),
        Some(Value::Array(items)) => indexed(items.clone()),
        Some(Value::String(text)) => indexed(
            text.encode_utf16()
                .map(|unit| Value::from(String::from_utf16_lossy(&[unit])))
                .collect(),
        ),
        Some(Value::Bool(_) | Value::Number(_)) => Map::new(),
    })
}

/// The definition as a JavaScript evaluator sees it.
fn shown_definition(pinned: &Pinned) -> Result<Value> {
    if let Some(given) = &pinned.source {
        return Ok(given.clone());
    }
    let mut definition = encode(&pinned.def)?;
    definition["contentHash"] = Value::from(pinned.content_hash.as_str());
    Ok(definition)
}

/// Takes the changes an evaluator made to the run it was shown.
fn adopt(instance: &mut Instance, reply: &Value) -> Result<()> {
    if let Some(changed) = reply.get("instance") {
        *instance = json::typed(changed.clone()).map_err(CoreError::command_failed)?;
    }
    Ok(())
}

/// `null` passes; an object refuses; anything else holds the gate.
fn verdict(failure: Option<&Value>) -> Result<Verdict> {
    let unreadable = || CoreError::command_failed("unreadable invariant result");
    match failure {
        Some(Value::Null) => Ok(Ok(())),
        Some(Value::Object(failure)) => {
            let text = |key: &str| {
                failure
                    .get(key)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(unreadable)
            };
            Ok(Err(Failure {
                code: text("code")?,
                message: text("message")?,
                details: failure
                    .get("details")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default(),
            }))
        }
        _ => Err(unreadable()),
    }
}

#[implements("FR-023-AC-3")]
fn gate_config(pinned: &Pinned, input: &CreateInput) -> Result<IndexMap<String, GateMode>> {
    let mut config: IndexMap<String, GateMode> = pinned
        .def
        .transitions
        .iter()
        .map(|t| (t.key(), input.gate_mode.unwrap_or(t.default_gate)))
        .collect();
    for (key, mode) in &input.gates {
        let known: Vec<String> = config.keys().cloned().collect();
        let Some(slot) = config.get_mut(key) else {
            return Err(CoreError::new(
                ErrorCode::GateOverrideUnknownTransition,
                format!(
                    "Gate override '{key}' does not match any transition in '{}'.",
                    pinned.def.name
                ),
                json!({ "transition": key, "known": known }),
            ));
        };
        *slot = *mode;
    }
    Ok(config)
}

impl Runner {
    /// A runner over `state_dir`, resolved against `cwd`. The actor is the
    /// CLI's agent actor.
    pub fn new(cwd: PathBuf, state_dir: &Path) -> Self {
        let root = template::resolve(&cwd, state_dir);
        let state_parent = root.parent().map_or_else(|| root.clone(), Path::to_owned);
        Self {
            store: Box::new(Store::new(root)),
            state_parent: Some(state_parent),
            cwd,
            actor: Actor {
                kind: ActorKind::Agent,
                id: "ix-flow".to_owned(),
                ack_token: None,
                extra: Map::new(),
            },
            evaluators: Evaluators::default(),
            registry: IndexMap::new(),
            clock: Box::new(|| Ok(now())),
            ids: Box::new(|| Ok(uuid::Uuid::new_v4().to_string())),
            js: Rc::new(NodeHost::default()),
            caller: Vec::new(),
        }
    }

    /// Records events as `actor`. A `service` actor may seed system-owned
    /// items.
    pub fn with_actor(mut self, actor: Actor) -> Self {
        self.actor = actor;
        self
    }

    /// Host conditions, which win over built-ins of the same name.
    pub fn with_evaluators(mut self, evaluators: Evaluators) -> Self {
        self.evaluators = evaluators;
        self
    }

    /// Fixes the clock and id source, for reproducible runs.
    pub fn with_sources(mut self, clock: Source, ids: Source) -> Self {
        self.clock = clock;
        self.ids = ids;
        self
    }

    /// Keeps runs in `store` instead of the state directory.
    pub fn with_store(mut self, store: Box<dyn Runs>) -> Self {
        self.store = store;
        self.state_parent = None;
        self
    }

    /// Asks `js` for JavaScript conditions; `caller` names those it holds
    /// itself, which win over built-ins and skills.
    pub(crate) fn with_peer(mut self, js: Rc<dyn Peer>, caller: Vec<String>) -> Self {
        self.js = js;
        self.caller = caller;
        self
    }

    /// Makes workflows resolvable by name, attributed to `source`.
    #[implements("FR-003-AC-2")]
    pub fn register(&mut self, source: &str, workflows: Vec<Workflow>) -> Result<()> {
        for workflow in &workflows {
            let name = &workflow.pinned.def.name;
            if let Some((prior, _)) = self.registry.get(name) {
                return Err(CoreError::new(
                    ErrorCode::WorkflowNameConflict,
                    format!("Workflow '{name}' is contributed by multiple plugins."),
                    json!({ "name": name, "sources": [prior, source] }),
                ));
            }
        }
        for workflow in workflows {
            self.registry.insert(
                workflow.pinned.def.name.clone(),
                (source.to_owned(), workflow),
            );
        }
        Ok(())
    }

    fn now(&self) -> Result<String> {
        (self.clock)()
    }

    fn new_id(&self) -> Result<String> {
        (self.ids)()
    }

    fn event(&self, ts: String, kind: &str, payload: Value, prev: String) -> Result<Event> {
        Ok(Event::new(
            format!("evt_{}", self.new_id()?),
            ts,
            self.actor.clone(),
            kind,
            payload,
            prev,
        ))
    }

    /// Creates a run at the definition's initial phase.
    #[implements("FR-003-AC-1", "FR-003-AC-3")]
    pub fn create(&self, input: &CreateInput) -> Envelope {
        self.envelope("create", self.try_create(input))
    }

    /// Reports a run.
    #[implements("FR-004-AC-1", "FR-004-AC-2")]
    pub fn status(&self, id: &str) -> Envelope {
        self.envelope(
            "status",
            self.store.get(id).map(|i| Outcome::instance(i, Vec::new())),
        )
    }

    /// Reports a run with its phase graph, without writing.
    #[implements("FR-023-AC-2")]
    pub fn progress(&self, id: &str) -> Envelope {
        let outcome = self.store.get(id).and_then(|instance| {
            let workflow = self.resolve(&instance)?;
            let def = &workflow.pinned.def;
            let progress = Progress {
                phases: match workflow.pinned.source.as_ref().map(|s| &s["phases"]) {
                    Some(given) => given.clone(),
                    None => encode(&def.phases)?,
                },
                transitions: def
                    .transitions
                    .iter()
                    .map(|t| Edge {
                        from: t.from.clone(),
                        to: t.to.clone(),
                    })
                    .collect(),
                instance,
            };
            Ok(Outcome::new(Data::Progress(Box::new(progress)), Vec::new()))
        });
        self.envelope("progress", outcome)
    }

    /// Moves a run along a transition, or opens its human gate.
    pub fn advance(&self, id: &str, to: &str) -> Envelope {
        self.envelope("advance", self.try_advance(id, to))
    }

    /// Approves an open gate.
    #[implements("FR-006-AC-2", "FR-006-AC-3")]
    pub fn ack(&self, id: &str, input: &AckInput) -> Envelope {
        let outcome = self.mutate(id, |current| {
            let mut next = current.clone();
            let open = next.open_gates.take().unwrap_or_default();
            let (matching, rest): (Vec<Gate>, Vec<Gate>) =
                // An array has no token to match.
                open.into_iter()
                    .partition(|g| !shapes::is_array(&g.extra) && g.token == input.token);
            let Some(gate) = matching.into_iter().next() else {
                return Err(CoreError::new(
                    ErrorCode::GateTokenInvalid,
                    format!(
                        "Workflow instance '{id}' has no open gate for token '{}'.",
                        input.token
                    ),
                    json!({ "id": id, "token": input.token }),
                ));
            };
            let ack = GateAck {
                extra: Map::new(),
                token: gate.token,
                transition_key: gate.transition_key,
                from: gate.from,
                to: gate.to,
                kind: gate.kind,
                issued_at: gate.issued_at,
                approver: input
                    .reviewer
                    .clone()
                    .unwrap_or_else(|| self.actor.id.clone()),
                note: input.note.clone().filter(|n| !n.is_empty()),
                acknowledged_at: self.now()?,
            };
            let payload = encode(&ack)?;
            next.open_gates = Some(rest);
            next.satisfied_gates.get_or_insert_with(Vec::new).push(ack);
            Ok((next, "gate.acknowledged", payload))
        });
        self.envelope("ack", outcome)
    }

    /// Records interview answers as one item.
    pub fn record_answers(
        &self,
        id: &str,
        interview_id: &str,
        answers: &Map<String, Value>,
        merge: bool,
    ) -> Envelope {
        self.envelope(
            "record-answers",
            self.try_record_answers(
                id,
                interview_id,
                Some(&Value::Object(answers.clone())),
                merge,
            ),
        )
    }

    /// [`Runner::record_answers`] for whatever a JavaScript caller passed.
    pub(crate) fn record_answers_value(
        &self,
        id: &str,
        interview_id: &str,
        answers: Option<&Value>,
        merge: bool,
    ) -> Envelope {
        self.envelope(
            "record-answers",
            self.try_record_answers(id, interview_id, answers, merge),
        )
    }

    /// Runs a recipe's steps until one does not succeed.
    pub fn run_recipe(&self, id: &str, name: &str) -> Envelope {
        self.envelope("recipe run", self.try_recipe(id, name))
    }

    /// Adds an item.
    #[implements("FR-009-AC-1", "FR-009-AC-2")]
    pub fn add_item(&self, id: &str, item_type: &str, item: &Value) -> Envelope {
        let outcome = self.mutate(id, |current| {
            let workflow = self.resolve(current)?;
            let existing = items_of(current, item_type);
            // Only a host seeds these, even while the type is empty.
            if workflow.pinned.def.is_system_owned(item_type) {
                return Err(system_owned(id, item_type));
            }
            let new_id = item_id_required(id, item_type, item)?;
            if existing.iter().any(|c| item_id(c) == Some(new_id)) {
                return Err(CoreError::new(
                    ErrorCode::ItemAlreadyExists,
                    format!("Workflow item '{new_id}' already exists in '{item_type}'."),
                    json!({ "id": id, "type": item_type, "itemId": new_id }),
                ));
            }
            let mut next = current.clone();
            list_of(&mut next, item_type)?.push(item.clone());
            Ok((
                next,
                "item.added",
                json!({ "type": item_type, "itemId": new_id }),
            ))
        });
        self.envelope("add-item", outcome)
    }

    /// Seeds a system-owned item from a trusted host.
    #[implements("FR-022-AC-11")]
    pub fn seed_system_owned_item(&self, id: &str, item_type: &str, item: &Value) -> Envelope {
        let outcome = self.mutate(id, |current| {
            let workflow = self.resolve(current)?;
            let details = json!({ "id": id, "type": item_type });
            if self.actor.kind != ActorKind::Service {
                return Err(CoreError::new(
                    ErrorCode::SystemOwnedItemHostRequired,
                    "Only a trusted host runner can seed a system-owned item.",
                    details,
                ));
            }
            if !workflow.pinned.def.is_system_owned(item_type) {
                return Err(CoreError::new(
                    ErrorCode::ItemTypeNotSystemOwned,
                    format!("Workflow item type '{item_type}' is not system-owned."),
                    details,
                ));
            }
            if !items_of(current, item_type).is_empty() {
                return Err(system_owned(id, item_type));
            }
            let new_id = item_id_required(id, item_type, item)?;
            let mut next = current.clone();
            shapes::spread(&mut next.items);
            next.items
                .insert(item_type.to_owned(), Value::Array(vec![item.clone()]));
            Ok((
                next,
                "item.system_seeded",
                json!({ "type": item_type, "itemId": new_id }),
            ))
        });
        self.envelope("seed-system-owned-item", outcome)
    }

    /// Overwrites fields of an item.
    #[implements("FR-019-AC-1", "FR-019-AC-2", "FR-019-AC-3")]
    pub fn update_item(&self, id: &str, item_type: &str, target: &str, patch: &Value) -> Envelope {
        let outcome = self.mutate(id, |current| {
            let workflow = self.resolve(current)?;
            if workflow.pinned.def.is_system_owned(item_type) {
                return Err(system_owned(id, item_type));
            }
            let patch = require_object(patch, "patch")?;
            let mut next = current.clone();
            let item = next
                .items
                .get_mut(item_type)
                .and_then(Value::as_array_mut)
                .and_then(|list| list.iter_mut().find(|c| item_id(c) == Some(target)))
                .ok_or_else(|| {
                    CoreError::new(
                        ErrorCode::ItemNotFound,
                        format!("Workflow item '{target}' was not found in '{item_type}'."),
                        json!({ "id": id, "type": item_type, "itemId": target }),
                    )
                })?;
            let mut merged = require_object(item, "existing item")?.clone();
            merged.extend(patch.clone());
            merged.insert("id".to_owned(), Value::from(target));
            *item = Value::Object(merged);
            Ok((
                next,
                "item.updated",
                json!({ "type": item_type, "itemId": target }),
            ))
        });
        self.envelope("update-item", outcome)
    }

    /// Records a link.
    #[implements("FR-020-AC-1")]
    pub fn link_items(&self, id: &str, link: &Value) -> Envelope {
        self.link(id, Some(link))
    }

    /// A host may name no link, which the TypeScript runner records as
    /// `null` with an empty payload.
    pub(crate) fn link(&self, id: &str, link: Option<&Value>) -> Envelope {
        let outcome = self.mutate(id, |current| {
            if shapes::is_array(&current.extra) {
                // The message the TypeScript runner's minified code throws.
                return Err(CoreError::command_failed("t.links is not iterable"));
            }
            let mut next = current.clone();
            next.links.push(link.cloned().unwrap_or(Value::Null));
            let payload = link.map_or_else(|| json!({}), |link| json!({ "link": link }));
            Ok((next, "items.linked", payload))
        });
        self.envelope("link-items", outcome)
    }

    /// Returns the log.
    #[implements("FR-018-AC-1", "FR-018-AC-2")]
    pub fn history(&self, id: &str) -> Envelope {
        let outcome = self.store.get(id).map(|instance| {
            let summary_source = instance.clone();
            let data = if shapes::is_array(&instance.extra) {
                Data::Absent
            } else {
                Data::Events(instance.events)
            };
            (Outcome::new(data, Vec::new()), summary_source)
        });
        self.summarized("history", outcome)
    }

    /// Checks the hash chain.
    #[implements("FR-013-AC-2", "FR-013-AC-3")]
    pub fn verify(&self, id: &str) -> Envelope {
        let outcome = self.store.get(id).and_then(|instance| {
            if shapes::is_array(&instance.extra) {
                return Err(CoreError::command_failed(
                    "Cannot read properties of undefined (reading 'entries')",
                ));
            }
            let chain = Data::Chain(verify_chain(&instance.events));
            Ok((Outcome::new(chain, Vec::new()), instance))
        });
        self.summarized("verify-chain", outcome)
    }

    fn try_create(&self, input: &CreateInput) -> Result<Outcome> {
        let (workflow, skill_root) = self.resolve_for_create(input)?;
        let def = &workflow.pinned.def;
        let gate_config = gate_config(&workflow.pinned, input)?;
        let id = match &input.id {
            Some(id) => id.clone(),
            None => self.new_id()?,
        };
        let created = self.event(
            self.now()?,
            "workflow.created",
            json!({ "definitionName": def.name }),
            GENESIS_HASH.to_owned(),
        )?;
        let instance = Instance {
            extra: Map::new(),
            id,
            def_name: def.name.clone(),
            def_version: def.version.clone(),
            def_hash: workflow.pinned.content_hash.clone(),
            writer_version: WRITER_VERSION.to_owned(),
            name: input.name.clone().unwrap_or_else(|| def.name.clone()),
            targets: input.targets.clone(),
            phase: def.initial_phase.clone(),
            gate_config: gate_config
                .into_iter()
                .map(|(key, mode)| Ok((key, encode(&mode)?)))
                .collect::<Result<_>>()?,
            open_gates: Some(Vec::new()),
            satisfied_gates: Some(Vec::new()),
            items: IndexMap::new(),
            links: Vec::new(),
            artifacts: Vec::new(),
            open_questions: Vec::new(),
            events: vec![created],
            state_version: 0,
            skill_path: skill_root.map(|root| self.record_skill_path(&root)),
        };
        self.store.create(&instance)?;
        let events = instance.events.clone();
        Ok(Outcome::instance(instance, events))
    }

    fn resolve_for_create(&self, input: &CreateInput) -> Result<(Workflow, Option<PathBuf>)> {
        let not_found = |name: &str, message: String, path: Option<&Path>| {
            let mut details = json!({ "definitionName": name });
            if let Some(path) = path {
                details["path"] = Value::from(path.to_string_lossy());
            }
            CoreError::new(ErrorCode::DefinitionNotFound, message, details)
        };
        let Some(skill) = &input.skill_path else {
            let name = input.definition_name.as_deref().unwrap_or("workflow");
            let (_, workflow) = self.registry.get(name).ok_or_else(|| {
                not_found(
                    name,
                    format!("Workflow definition '{name}' was not found."),
                    None,
                )
            })?;
            return Ok((workflow.clone(), None));
        };
        let root = template::resolve(&self.cwd, skill);
        let mut workflows = load_skill_with(&root, &self.js)?;
        let shown = root.to_string_lossy().into_owned();
        if workflows.is_empty() {
            return Err(CoreError::new(
                ErrorCode::SkillFormatInvalid,
                format!("Skill at {shown} contains no workflows."),
                json!({ "path": shown }),
            ));
        }
        let index = match &input.definition_name {
            Some(name) => workflows
                .iter()
                .position(|w| &w.pinned.def.name == name)
                .ok_or_else(|| {
                    not_found(
                        name,
                        format!("Workflow '{name}' was not found in skill at {shown}."),
                        Some(&root),
                    )
                })?,
            None if workflows.len() == 1 => 0,
            None => {
                let available: Vec<&str> = workflows
                    .iter()
                    .map(|w| w.pinned.def.name.as_str())
                    .collect();
                return Err(CoreError::new(
                    ErrorCode::WorkflowAmbiguous,
                    format!("Skill at {shown} contains multiple workflows; specify one by name."),
                    json!({ "path": shown, "available": available }),
                ));
            }
        };
        Ok((workflows.swap_remove(index), Some(root)))
    }

    /// Loads the definition a run is pinned to.
    #[implements("FR-003-AC-5")]
    fn resolve(&self, instance: &Instance) -> Result<Workflow> {
        if let Some(reference) = &instance.skill_path {
            if shapes::is_array(&reference.extra) {
                return Err(CoreError::command_failed(
                    "The \"paths[0]\" argument must be of type string. Received undefined",
                ));
            }
        }
        let found = match &instance.skill_path {
            Some(reference) => load_skill_with(&self.skill_root(reference), &self.js)?
                .into_iter()
                .find(|w| w.pinned.def.name == instance.def_name),
            None => self
                .registry
                .get(&instance.def_name)
                .map(|(_, w)| w.clone()),
        };
        found
            .filter(|w| w.pinned.content_hash == instance.def_hash)
            .ok_or_else(|| {
                CoreError::new(
                    ErrorCode::DefinitionHashMismatch,
                    format!(
                        "Workflow definition '{}' does not match instance hash.",
                        instance.def_name
                    ),
                    if shapes::is_array(&instance.extra) {
                        json!({})
                    } else {
                        json!({ "id": instance.id, "defName": instance.def_name })
                    },
                )
            })
    }

    #[implements("FR-003-AC-4")]
    fn record_skill_path(&self, absolute: &Path) -> SkillPathRef {
        let relative = self
            .state_parent
            .as_ref()
            .and_then(|parent| absolute.strip_prefix(parent).ok())
            .filter(|r| !r.as_os_str().is_empty())
            .map(|r| r.to_string_lossy().into_owned());
        SkillPathRef {
            extra: Map::new(),
            relative,
            absolute: absolute.to_string_lossy().into_owned(),
        }
    }

    /// Prefers the relative form, so a moved project still loads.
    fn skill_root(&self, reference: &SkillPathRef) -> PathBuf {
        let relative = reference.relative.as_deref().filter(|r| !r.is_empty());
        if let (Some(relative), Some(parent)) = (relative, &self.state_parent) {
            let candidate = template::resolve(parent, Path::new(relative));
            if candidate.exists() {
                return candidate;
            }
        }
        PathBuf::from(&reference.absolute)
    }

    /// Appends one event for a change and returns the saved run.
    fn commit(&self, current: &Instance, events: &[Event], next: Instance) -> Result<Instance> {
        self.store
            .append_and_save(&current.id, events, next, current.state_version)?;
        self.store.get(&current.id)
    }

    fn mutate(
        &self,
        id: &str,
        apply: impl FnOnce(&Instance) -> Result<Mutation>,
    ) -> Result<Outcome> {
        let current = self.store.get(id)?;
        let (next, kind, payload) = apply(&current)?;
        let event = self.event(self.now()?, kind, payload, last_hash(&current))?;
        let events = vec![event];
        let saved = self.commit(&current, &events, next)?;
        Ok(Outcome::instance(saved, events))
    }

    /// The evaluator registered under exactly `key`: a host's, then a
    /// caller's, then a built-in, then the skill's.
    fn find(&self, workflow: &Workflow, key: &str) -> Option<Found<'_>> {
        let module = workflow.script.as_ref();
        if let Some(evaluator) = self.evaluators.host(key) {
            return Some(Found::Host(evaluator));
        }
        if self.caller.iter().any(|name| name == key) {
            return Some(Found::Script(
                Rc::clone(&self.js),
                module.map(|script| script.module),
            ));
        }
        if let Some(name) = built_in(key) {
            return Some(Found::Core(name));
        }
        module
            .filter(|script| script.names.iter().any(|name| name == key))
            .map(|script| Found::Script(Rc::clone(&script.peer), Some(script.module)))
    }

    /// The evaluator of a reference: of the whole reference, else of its name.
    #[implements("FR-015-AC-2", "FR-015-AC-3")]
    fn owner(&self, workflow: &Workflow, reference: &str) -> Option<Found<'_>> {
        let name = reference.split(':').next().unwrap_or(reference);
        self.find(workflow, reference)
            .or_else(|| self.find(workflow, name))
    }

    fn evaluate(
        &self,
        workflow: &Workflow,
        found: Found<'_>,
        reference: &str,
        transition: &Transition,
        arg: &str,
        instance: &mut Instance,
    ) -> Result<Verdict> {
        let def = &workflow.pinned.def;
        let context = Context {
            definition: def,
            instance,
            arg,
        };
        match found {
            Found::Host(evaluator) => Ok(evaluator(&context)),
            Found::Core(name) => match run_built_in(name, &Facts::of(&context)) {
                Built::Verdict(verdict) => Ok(verdict),
                Built::Broken(why) => Err(CoreError::command_failed(why)),
                Built::Delegate(custom) => match self.find(workflow, &custom) {
                    None => Ok(Err(Failure::new(
                        "invariant_custom_unknown",
                        json!({ "interviewId": arg, "customInvariant": custom }),
                    ))),
                    Some(Found::Core("interview.complete")) => Err(CoreError::command_failed(
                        "Maximum call stack size exceeded",
                    )),
                    Some(next) => {
                        let none = Transition {
                            from: String::new(),
                            to: String::new(),
                            invariants: Vec::new(),
                            default_gate: GateMode::Auto,
                        };
                        self.evaluate(workflow, next, &custom, &none, arg, instance)
                    }
                },
            },
            Found::Script(peer, module) => {
                let reply = peer.call(
                    "evaluate",
                    json!({
                        "module": module,
                        "reference": reference,
                        "definition": shown_definition(&workflow.pinned)?,
                        "instance": encode(instance)?,
                        "transition": encode(transition)?,
                        "arg": arg,
                    }),
                )?;
                adopt(instance, &reply)?;
                verdict(reply.get("failure"))
            }
        }
    }

    /// The verdicts of a batch provider on `batch`, in order.
    fn ask(
        &self,
        workflow: &Workflow,
        transition: &Transition,
        instance: &mut Instance,
        batch: &[String],
    ) -> Result<Vec<Verdict>> {
        if let Some(provider) = &workflow.provider {
            return provider.evaluate(instance, &transition.key(), batch, &self.now()?);
        }
        let Some(host) = &workflow.batch else {
            return Ok(Vec::new());
        };
        let reply = host.peer.call(
            "batch",
            json!({
                "provider": host.provider,
                "module": workflow.script.as_ref().map(|s| s.module),
                "definition": shown_definition(&workflow.pinned)?,
                "instance": encode(instance)?,
                "transition": encode(transition)?,
                "evaluatedAt": self.now()?,
                "references": batch,
            }),
        )?;
        adopt(instance, &reply)?;
        reply["failures"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|failure| verdict(Some(failure)))
            .collect()
    }

    fn owned_by_provider(&self, workflow: &Workflow, reference: &str) -> Result<bool> {
        if let Some(provider) = &workflow.provider {
            return Ok(provider.owns(reference));
        }
        let Some(host) = &workflow.batch else {
            return Ok(false);
        };
        let reply = host.peer.call(
            "owns",
            json!({ "provider": host.provider, "reference": reference }),
        )?;
        Ok(reply.as_bool() == Some(true))
    }

    #[implements("FR-005-AC-1", "FR-005-AC-2", "FR-005-AC-3")]
    fn check_transition<'a>(
        &self,
        workflow: &'a Workflow,
        instance: &mut Instance,
        to: &str,
    ) -> Result<&'a Transition> {
        let def = &workflow.pinned.def;
        let (id, from) = (instance.id.clone(), instance.phase.clone());
        let transition = def
            .transitions
            .iter()
            .find(|t| t.from == from && t.to == to)
            .ok_or_else(|| {
                CoreError::new(
                    ErrorCode::TransitionNotFound,
                    format!("Workflow instance '{id}' cannot transition from '{from}' to '{to}'."),
                    json!({ "id": id, "from": from, "to": to }),
                )
            })?;

        // Every reference needs an owner before anything is evaluated or run.
        let mut batch: Vec<String> = Vec::new();
        for reference in &transition.invariants {
            if self.owner(workflow, reference).is_some() {
                continue;
            }
            if !self.owned_by_provider(workflow, reference)? {
                return Err(CoreError::new(
                    ErrorCode::TransitionInvariantUnregistered,
                    format!(
                        "Workflow instance '{id}' cannot transition from '{from}' to '{to}': invariant '{reference}' is not registered."
                    ),
                    json!({ "id": id, "from": from, "to": to, "invariant": reference }),
                ));
            }
            if !batch.contains(reference) {
                batch.push(reference.clone());
            }
        }

        let mut external: Option<Vec<Verdict>> = None;
        for reference in &transition.invariants {
            let judged = if let Some(found) = self.owner(workflow, reference) {
                let arg = reference.split_once(':').map_or("", |(_, arg)| arg);
                self.evaluate(workflow, found, reference, transition, arg, instance)?
            } else {
                let verdicts = match &external {
                    Some(verdicts) => verdicts,
                    None => external.insert(self.ask(workflow, transition, instance, &batch)?),
                };
                batch
                    .iter()
                    .position(|b| b == reference)
                    .and_then(|i| verdicts.get(i))
                    .cloned()
                    .ok_or_else(|| {
                        CoreError::new(
                            ErrorCode::InvariantProviderOutputMalformed,
                            format!("External invariant provider omitted '{reference}'."),
                            json!({ "invariant": reference }),
                        )
                    })?
            };
            if let Err(failure) = judged {
                return Err(CoreError::new(
                    ErrorCode::TransitionInvariantFailed,
                    format!(
                        "Workflow instance '{id}' cannot transition from '{from}' to '{to}': {}",
                        failure.message
                    ),
                    json!({
                        "id": id,
                        "from": from,
                        "to": to,
                        "invariant": reference,
                        "invariantCode": failure.code,
                        "invariantDetails": failure.details,
                    }),
                ));
            }
        }
        Ok(transition)
    }

    #[implements("FR-006-AC-1", "FR-006-AC-4", "FR-023-AC-3")]
    fn try_advance(&self, id: &str, to: &str) -> Result<Outcome> {
        let mut current = self.store.get(id)?;
        let workflow = self.resolve(&current)?;
        let transition = self.check_transition(&workflow, &mut current, to)?;
        let key = transition.key();
        let mode = current
            .gate_config
            .get(&key)
            .and_then(|mode| GateMode::deserialize(mode).ok())
            .unwrap_or(transition.default_gate);
        let satisfied = current
            .satisfied_gates
            .iter()
            .flatten()
            .any(|g| g.transition_key == key);
        if mode == GateMode::Hitl && !satisfied {
            let open = current.open_gates.iter().flatten();
            let (saved, events) = if open.clone().any(|g| g.transition_key == key) {
                (current, Vec::new())
            } else {
                let gate = Gate {
                    extra: Map::new(),
                    token: format!("ack_{}", self.new_id()?),
                    transition_key: key.clone(),
                    from: transition.from.clone(),
                    to: transition.to.clone(),
                    kind: key,
                    issued_at: self.now()?,
                };
                let event = self.event(
                    self.now()?,
                    "gate.deferred",
                    encode(&gate)?,
                    last_hash(&current),
                )?;
                let mut next = current.clone();
                next.open_gates.get_or_insert_with(Vec::new).push(gate);
                let events = vec![event];
                (self.commit(&current, &events, next)?, events)
            };
            let mut outcome = Outcome::instance(saved, events);
            outcome.ok = false;
            outcome.state = "gate_deferred";
            return Ok(outcome);
        }

        let mut next = current.clone();
        next.phase = to.to_owned();
        let open = next.open_gates.get_or_insert_with(Vec::new);
        open.retain(|g| g.transition_key != key);
        let done = next.satisfied_gates.get_or_insert_with(Vec::new);
        done.retain(|g| g.transition_key != key);
        if let Some(artifacts) = self.render_artifacts(&workflow, &next)? {
            next.artifacts = artifacts;
        }
        let mut events = Vec::new();
        let mut prev = last_hash(&current);
        // No person reviewed a gate the definition asked one for.
        if mode == GateMode::FullAuto && transition.default_gate == GateMode::Hitl {
            let event = self.event(
                self.now()?,
                "gate.auto_acked",
                json!({
                    "transitionKey": key,
                    "from": current.phase,
                    "to": to,
                    "defaultGate": transition.default_gate,
                }),
                prev,
            )?;
            prev = event.hash.clone();
            events.push(event);
        }
        events.push(self.event(
            self.now()?,
            "phase.advanced",
            json!({ "from": current.phase, "to": to }),
            prev,
        )?);
        let saved = self.commit(&current, &events, next)?;
        let followups = follow_ups(&workflow.pinned.def, &saved);
        let mut outcome = Outcome::instance(saved, events);
        outcome.interview_followups = Some(followups);
        Ok(outcome)
    }

    fn render_artifacts(
        &self,
        workflow: &Workflow,
        advanced: &Instance,
    ) -> Result<Option<Vec<Value>>> {
        let eligible: Vec<_> = workflow
            .pinned
            .def
            .artifact_templates
            .iter()
            .flatten()
            .filter(|(_, t)| t.phase.as_ref().is_none_or(|p| p == &advanced.phase))
            .collect();
        if eligible.is_empty() {
            return Ok(None);
        }
        // A run written under an id that is no file name is refused before an
        // artifact of it is written.
        check_id(&advanced.id)?;
        let skill = advanced
            .skill_path
            .as_ref()
            .map(|r| self.skill_root(r))
            .ok_or_else(|| {
                CoreError::new(
                    ErrorCode::TemplateSourceMissing,
                    "Workflows that declare artifactTemplates must be loaded via path-mode (skillPath).",
                    json!({ "defName": advanced.def_name, "phase": advanced.phase }),
                )
            })?;
        let scope = Scope {
            instance: json!({
                "id": advanced.id,
                "phase": advanced.phase,
                "defName": advanced.def_name,
            }),
            items: template::index_items(&advanced.items),
            now: self.now()?,
            uuid: self.new_id()?,
        };
        // Records that do not have the record shape are dropped.
        let mut prior: IndexMap<String, ArtifactRecord> = advanced
            .artifacts
            .iter()
            .filter_map(|v| json::typed::<ArtifactRecord>(v.clone()).ok())
            .map(|r| (r.template_id.clone(), r))
            .collect();
        let roots = Roots {
            skill: &skill,
            project: self.state_parent.as_deref().unwrap_or(&self.cwd),
        };
        let mut records = Vec::new();
        for (template_id, definition) in eligible {
            let record = template::render(
                template_id,
                definition,
                roots,
                &scope,
                prior.get(template_id),
            )
            .map_err(|mut e| {
                e.details
                    .insert("templateId".to_owned(), Value::from(template_id.as_str()));
                e
            })?;
            prior.shift_remove(template_id);
            records.push(record);
        }
        records.extend(prior.into_values());
        records.iter().map(encode).collect::<Result<_>>().map(Some)
    }

    #[implements("FR-007-AC-1", "FR-007-AC-3")]
    fn try_record_answers(
        &self,
        id: &str,
        interview_id: &str,
        answers: Option<&Value>,
        merge: bool,
    ) -> Result<Outcome> {
        let current = self.store.get(id)?;
        let workflow = self.resolve(&current)?;
        let def = &workflow.pinned.def;
        let interview = def
            .interviews
            .as_ref()
            .and_then(|all| all.get(interview_id))
            .ok_or_else(|| {
                CoreError::new(
                    ErrorCode::InterviewIdUnknown,
                    format!(
                        "Interview '{interview_id}' is not declared on workflow '{}'.",
                        def.name
                    ),
                    json!({ "id": id, "interviewId": interview_id }),
                )
            })?;
        let item_type = &interview.item_type;
        if def.is_system_owned(item_type) {
            return Err(system_owned(id, item_type));
        }
        let answers = &object_keys(answers)?;
        validate_answers(interview, answers)?;

        let position = current
            .items
            .get(item_type)
            .and_then(Value::as_array)
            .and_then(|list| list.iter().position(|c| item_id(c) == Some(interview_id)));
        let existing = position
            .and_then(|i| items_of(&current, item_type).get(i))
            .and_then(Value::as_object);
        let answered_at = self.now()?;
        let mut item = match existing {
            Some(existing) if merge => existing.clone(),
            _ => Map::new(),
        };
        item.extend(answers.clone());
        item.insert("id".to_owned(), Value::from(interview_id));
        item.insert("interviewId".to_owned(), Value::from(interview_id));
        item.insert("answeredAt".to_owned(), Value::from(answered_at.as_str()));

        // The same answers again append nothing.
        let content = |map: &Map<String, Value>| {
            let mut entries: Vec<(String, String)> = map
                .iter()
                .filter(|(k, _)| *k != "answeredAt")
                .map(|(k, v)| (k.clone(), json::compact(v)))
                .collect();
            entries.sort_unstable();
            entries
        };
        if existing.is_some_and(|e| content(e) == content(&item)) {
            return Ok(Outcome::instance(current, Vec::new()));
        }

        let mut next = current.clone();
        let list = list_of(&mut next, item_type)?;
        match position.and_then(|i| list.get_mut(i)) {
            Some(slot) => *slot = Value::Object(item),
            None => list.push(Value::Object(item)),
        }
        let event = self.event(
            answered_at,
            "interview.answers_recorded",
            json!({
                "interviewId": interview_id,
                "itemType": item_type,
                "itemId": interview_id,
                "merge": merge,
            }),
            last_hash(&current),
        )?;
        let events = vec![event];
        let saved = self.commit(&current, &events, next)?;
        Ok(Outcome::instance(saved, events))
    }

    fn run_step(&self, id: &str, step: &RecipeStep) -> Envelope {
        match step {
            RecipeStep::Advance { to } => self.advance(id, to),
            RecipeStep::AddItem { item_type, item } => self.add_item(id, item_type, item),
            RecipeStep::UpdateItem {
                item_type,
                item_id,
                patch,
            } => self.update_item(id, item_type, item_id, patch),
            RecipeStep::LinkItems { link } => self.link_items(id, link),
            RecipeStep::RecordAnswers {
                interview_id,
                answers,
                merge,
            } => self.record_answers(id, interview_id, answers, merge.unwrap_or(false)),
        }
    }

    #[implements("FR-008-AC-1", "FR-008-AC-2", "FR-008-AC-3")]
    fn try_recipe(&self, id: &str, name: &str) -> Result<Outcome> {
        let mut current = self.store.get(id)?;
        let workflow = self.resolve(&current)?;
        let def = &workflow.pinned.def;
        let recipe = def
            .recipes
            .as_ref()
            .and_then(|all| all.get(name))
            .ok_or_else(|| {
                let available: Vec<&String> = def.recipes.iter().flat_map(IndexMap::keys).collect();
                CoreError::new(
                    ErrorCode::RecipeNotFound,
                    format!("Workflow recipe '{name}' was not found on '{}'.", def.name),
                    json!({ "id": id, "recipe": name, "available": available }),
                )
            })?;
        let mut events = Vec::new();
        let mut steps = Vec::new();
        let mut followups = None;
        for (index, step) in recipe.steps.iter().enumerate() {
            let result = self.run_step(id, step);
            steps.push(RecipeStepRun {
                index,
                command: step.command(),
                ok: result.ok(),
                state: result.state(),
            });
            let ok = result.ok();
            let state = result.state();
            let mut error = result.error().cloned();
            if let Envelope::Completed(completed) = result {
                events.extend(completed.events);
                followups = completed.interview_followups.or(followups);
                if let Some(instance) = completed.data.instance() {
                    current = instance.clone();
                }
            }
            if !ok {
                if let Some(error) = &mut error {
                    error.details.insert("recipe".to_owned(), Value::from(name));
                    error.details.insert("step".to_owned(), Value::from(index));
                    error
                        .details
                        .insert("stepCommand".to_owned(), Value::from(step.command()));
                }
                let mut outcome = Outcome::instance(current, events);
                outcome.ok = false;
                outcome.state = state;
                outcome.error = error;
                outcome.recipe_steps = Some(steps);
                return Ok(outcome);
            }
        }
        let mut outcome = Outcome::instance(current, events);
        outcome.recipe_steps = Some(steps);
        outcome.interview_followups = followups;
        Ok(outcome)
    }

    fn envelope(&self, command: &'static str, outcome: Result<Outcome>) -> Envelope {
        match outcome {
            Ok(outcome) => match outcome.data.instance().cloned() {
                Some(instance) => complete(command, outcome, &instance, true),
                None => failure(
                    command,
                    CoreError::command_failed("command produced no run"),
                ),
            },
            Err(error) => failure(command, error),
        }
    }

    /// An envelope whose payload is about a run without being one.
    fn summarized(&self, command: &'static str, outcome: Result<(Outcome, Instance)>) -> Envelope {
        match outcome {
            Ok((outcome, instance)) => complete(command, outcome, &instance, false),
            Err(error) => failure(command, error),
        }
    }
}

#[implements("FR-011-AC-2", "FR-011-AC-4")]
fn failure(command: &'static str, error: CoreError) -> Envelope {
    let state = match error.code {
        ErrorCode::TransitionInvariantFailed => "invariant_failed",
        ErrorCode::StateVersionMismatch => "concurrency_conflict",
        ErrorCode::DefinitionHashMismatch => "definition_mismatch",
        _ => "error",
    };
    Envelope::Failed(Box::new(Failed {
        ok: false,
        command,
        state,
        error: ErrorBody {
            code: error.code.as_str(),
            message: error.message,
            details: error.details,
        },
        events: Vec::new(),
        next_actions: Vec::new(),
        next_action_commands: Vec::new(),
    }))
}

/// `is_run` says the payload is the run itself, which adds its gates,
/// definition hash and gate-aware next actions.
#[implements("FR-011-AC-3")]
fn complete(
    command: &'static str,
    outcome: Outcome,
    instance: &Instance,
    is_run: bool,
) -> Envelope {
    let id = &instance.id;
    let open = instance
        .open_gates
        .iter()
        .flatten()
        .next()
        .filter(|_| is_run);
    let satisfied = instance
        .satisfied_gates
        .iter()
        .flatten()
        .next()
        .filter(|_| is_run && command == "ack");
    let status = || NextAction {
        command: format!("ix-flow status {id}"),
        description: "Inspect current workflow state.",
        required_for: None,
    };
    let retry = |to: &str| NextAction {
        command: format!("ix-flow advance {id} {to}"),
        description: "Retry the deferred transition after acknowledgement.",
        required_for: None,
    };
    let next_actions = if let Some(gate) = open {
        vec![
            NextAction {
                command: format!("ix-flow ack {id} {} --reviewer <user>", gate.token),
                description: "Record human approval to complete the deferred transition.",
                required_for: Some(format!("advance to {}", gate.to)),
            },
            retry(&gate.to),
        ]
    } else if let Some(gate) = satisfied {
        vec![retry(&gate.to)]
    } else {
        vec![status()]
    };
    // A run that is an array has none of the fields reported about a run.
    let run = (!shapes::is_array(&instance.extra)).then_some(instance);
    Envelope::Completed(Box::new(Completed {
        ok: outcome.ok,
        command,
        instance_id: run.map(|r| r.id.clone()),
        state: outcome.state,
        summary: run.map(Instance::summary),
        data: outcome.data,
        events: outcome.events,
        error: outcome.error,
        recipe_steps: outcome.recipe_steps,
        interview_followups: outcome.interview_followups,
        current_phase: run.map(|r| r.phase.clone()),
        transitions_available: run.filter(|_| is_run).map(|_| Vec::new()),
        open_gates: if is_run {
            instance.open_gates.clone().unwrap_or_default()
        } else {
            Vec::new()
        },
        state_version: run.map(|r| r.state_version),
        def_hash: run.filter(|_| is_run).map(|r| r.def_hash.clone()),
        cli_version: version(),
        next_action_commands: next_actions.iter().map(|a| a.command.clone()).collect(),
        next_actions,
    }))
}
