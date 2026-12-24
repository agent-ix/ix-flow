//! The workflow operations behind the commands.

use std::borrow::Cow;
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
use crate::instance::{Gate, Instance, NewRun, SkillPathRef, TargetRef};
use crate::invariants::{
    built_in, follow_ups, run_built_in, validate_answers, Built, Context, Evaluator, Evaluators,
    Facts, Failure, Verdict,
};
use crate::js::{NodeHost, Peer};
use crate::json;
use crate::jsv;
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
    /// The run the summary is of.
    run: Instance,
    events: Vec<Event>,
    error: Option<ErrorBody>,
    recipe_steps: Option<Vec<RecipeStepRun>>,
    interview_followups: Option<Vec<FollowUp>>,
}

impl Outcome {
    fn new(data: Data, run: Instance, events: Vec<Event>) -> Self {
        Self {
            ok: true,
            state: "ok",
            data,
            run,
            events,
            error: None,
            recipe_steps: None,
            interview_followups: None,
        }
    }

    fn instance(instance: Instance, events: Vec<Event>) -> Self {
        let data = Data::Instance(Box::new(instance.clone()));
        Self::new(data, instance, events)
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

/// `t.items[type] ?? []`, which may be anything but a missing value.
fn items_of<'a>(run: &'a Instance, item_type: &str) -> Result<Cow<'a, Value>> {
    let found = jsv::member(run.get("items"), item_type)?;
    Ok(found
        .filter(|list| !list.is_null())
        .unwrap_or_else(|| Cow::Owned(Value::Array(Vec::new()))))
}

/// `{ ...run, field: value }`.
fn with(run: &Instance, field: &str, value: Value) -> Instance {
    let mut next = jsv::spread(Some(&run.0));
    next.insert(field.to_owned(), value);
    Instance(Value::Object(next))
}

/// `{ ...run, items: { ...run.items, type: list } }`.
fn with_items(run: &Instance, item_type: &str, list: Vec<Value>) -> Instance {
    let mut items = jsv::spread(run.get("items"));
    items.insert(item_type.to_owned(), Value::Array(list));
    with(run, "items", Value::Object(items))
}

/// `(run.field ?? [])`, as the array `method` is called on.
fn listed<'a>(run: &'a Instance, field: &str, callee: &str, method: &str) -> Result<&'a [Value]> {
    match run.get(field) {
        None | Some(Value::Null) => Ok(&[]),
        some => jsv::array(some, callee, method).map(Vec::as_slice),
    }
}

/// `[...run.field ?? []]`.
fn copied(run: &Instance, field: &str, callee: &str) -> Result<Vec<Value>> {
    match run.get(field) {
        None | Some(Value::Null) => Ok(Vec::new()),
        some => jsv::elements(some, callee),
    }
}

/// The first gate whose `key` is the string `wanted`.
fn gate_with<'a>(gates: &'a [Value], key: &str, wanted: &str) -> Result<Option<&'a Value>> {
    for gate in gates {
        if jsv::read(Some(gate), key)?
            .as_deref()
            .and_then(Value::as_str)
            == Some(wanted)
        {
            return Ok(Some(gate));
        }
    }
    Ok(None)
}

/// The gates whose `key` is not the string `unwanted`.
fn gates_without(gates: &[Value], key: &str, unwanted: &str) -> Result<Vec<Value>> {
    let mut kept = Vec::new();
    for gate in gates {
        if jsv::read(Some(gate), key)?
            .as_deref()
            .and_then(Value::as_str)
            != Some(unwanted)
        {
            kept.push(gate.clone());
        }
    }
    Ok(kept)
}

/// `run.events.at(-1)?.hash ?? GENESIS`; `callee` is how the released code
/// names the log.
fn last_hash(run: &Instance, callee: &str) -> Result<Value> {
    let last = match run.get("events") {
        Some(Value::Array(events)) => events.last().cloned(),
        Some(Value::String(text)) => text.chars().last().map(|c| Value::from(c.to_string())),
        other => {
            jsv::read(other, "at")?;
            return Err(CoreError::command_failed(format!(
                "{callee}.at is not a function"
            )));
        }
    };
    Ok(jsv::prop(last.as_ref(), "hash")
        .map(Cow::into_owned)
        .filter(|hash| !hash.is_null())
        .unwrap_or_else(|| Value::from(GENESIS_HASH)))
}

fn encode<T: serde::Serialize>(value: &T) -> Result<Value> {
    serde_json::to_value(value).map_err(|e| CoreError::command_failed(e.to_string()))
}

/// The own enumerable properties `Object.keys` finds in `value`.
fn object_keys(value: Option<&Value>) -> Result<Map<String, Value>> {
    jsv::entries(value)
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
fn adopt(instance: &mut Instance, reply: &Value) {
    if let Some(changed) = reply.get("instance") {
        *instance = Instance(changed.clone());
    }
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

    fn event(&self, ts: String, kind: &str, payload: Value, prev: Value) -> Result<Event> {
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
            self.store
                .read(id, "id")
                .map(|i| Outcome::instance(i, Vec::new())),
        )
    }

    /// Reports a run with its phase graph, without writing.
    #[implements("FR-023-AC-2")]
    pub fn progress(&self, id: &str) -> Envelope {
        let outcome = self.store.read(id, "skillPath").and_then(|instance| {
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
                run: {
                    let mut run = jsv::spread(Some(&instance.0));
                    run.shift_remove("phases");
                    run.shift_remove("transitions");
                    run
                },
            };
            let data = Data::Progress(Box::new(progress));
            Ok(Outcome::new(data, instance, Vec::new()))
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
        let outcome = self.mutate(id, "openGates", |current| {
            let open = listed(current, "openGates", "(t.openGates ?? [])", "find")?;
            let Some(gate) = gate_with(open, "token", &input.token)? else {
                return Err(CoreError::new(
                    ErrorCode::GateTokenInvalid,
                    format!(
                        "Workflow instance '{id}' has no open gate for token '{}'.",
                        input.token
                    ),
                    json!({ "id": id, "token": input.token }),
                ));
            };
            let mut ack = jsv::spread(Some(gate));
            let approver = input.reviewer.as_ref().unwrap_or(&self.actor.id);
            ack.insert("approver".to_owned(), Value::from(approver.as_str()));
            if let Some(note) = input.note.as_ref().filter(|n| !n.is_empty()) {
                ack.insert("note".to_owned(), Value::from(note.as_str()));
            }
            ack.insert("acknowledgedAt".to_owned(), Value::from(self.now()?));
            let ack = Value::Object(ack);
            let rest = gates_without(open, "token", &input.token)?;
            let mut done = copied(current, "satisfiedGates", "(t.satisfiedGates ?? [])")?;
            done.push(ack.clone());
            let next = with(current, "openGates", Value::Array(rest));
            let next = with(&next, "satisfiedGates", Value::Array(done));
            Ok((next, "gate.acknowledged", ack))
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
        let outcome = self.mutate(id, "skillPath", |current| {
            let workflow = self.resolve(current)?;
            // Only a host seeds these, even while the type is empty.
            if workflow.pinned.def.is_system_owned(item_type) {
                return Err(system_owned(id, item_type));
            }
            let existing = items_of(current, item_type)?;
            let new_id = item_id_required(id, item_type, item)?;
            let existing = jsv::array(Some(existing.as_ref()), "r", "some")?;
            if existing.iter().any(|c| item_id(c) == Some(new_id)) {
                return Err(CoreError::new(
                    ErrorCode::ItemAlreadyExists,
                    format!("Workflow item '{new_id}' already exists in '{item_type}'."),
                    json!({ "id": id, "type": item_type, "itemId": new_id }),
                ));
            }
            let mut list = existing.clone();
            list.push(item.clone());
            Ok((
                with_items(current, item_type, list),
                "item.added",
                json!({ "type": item_type, "itemId": new_id }),
            ))
        });
        self.envelope("add-item", outcome)
    }

    /// Seeds a system-owned item from a trusted host.
    #[implements("FR-022-AC-11")]
    pub fn seed_system_owned_item(&self, id: &str, item_type: &str, item: &Value) -> Envelope {
        let outcome = self.mutate(id, "skillPath", |current| {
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
            let existing = items_of(current, item_type)?;
            let length = jsv::prop(Some(existing.as_ref()), "length");
            if length.and_then(|n| n.as_f64()).is_some_and(|n| n > 0.0) {
                return Err(system_owned(id, item_type));
            }
            let new_id = item_id_required(id, item_type, item)?;
            Ok((
                with_items(current, item_type, vec![item.clone()]),
                "item.system_seeded",
                json!({ "type": item_type, "itemId": new_id }),
            ))
        });
        self.envelope("seed-system-owned-item", outcome)
    }

    /// Overwrites fields of an item.
    #[implements("FR-019-AC-1", "FR-019-AC-2", "FR-019-AC-3")]
    pub fn update_item(&self, id: &str, item_type: &str, target: &str, patch: &Value) -> Envelope {
        let outcome = self.mutate(id, "skillPath", |current| {
            let workflow = self.resolve(current)?;
            if workflow.pinned.def.is_system_owned(item_type) {
                return Err(system_owned(id, item_type));
            }
            let patch = require_object(patch, "patch")?;
            let existing = items_of(current, item_type)?;
            let existing = jsv::array(Some(existing.as_ref()), "i", "findIndex")?;
            let Some(at) = existing.iter().position(|c| item_id(c) == Some(target)) else {
                return Err(CoreError::new(
                    ErrorCode::ItemNotFound,
                    format!("Workflow item '{target}' was not found in '{item_type}'."),
                    json!({ "id": id, "type": item_type, "itemId": target }),
                ));
            };
            let mut list = existing.clone();
            let mut merged = require_object(&list[at], "existing item")?.clone();
            merged.extend(patch.clone());
            merged.insert("id".to_owned(), Value::from(target));
            list[at] = Value::Object(merged);
            Ok((
                with_items(current, item_type, list),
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
        let outcome = self.mutate(id, "links", |current| {
            let mut links = jsv::elements(current.get("links"), "t.links")?;
            links.push(link.cloned().unwrap_or(Value::Null));
            let payload = link.map_or_else(|| json!({}), |link| json!({ "link": link }));
            let next = with(current, "links", Value::Array(links));
            Ok((next, "items.linked", payload))
        });
        self.envelope("link-items", outcome)
    }

    /// Returns the log.
    #[implements("FR-018-AC-1", "FR-018-AC-2")]
    pub fn history(&self, id: &str) -> Envelope {
        let outcome = self.store.read(id, "events").map(|run| {
            let data = run.get("events").cloned().map_or(Data::Absent, Data::Log);
            Outcome::new(data, run, Vec::new())
        });
        self.envelope("history", outcome)
    }

    /// Checks the hash chain.
    #[implements("FR-013-AC-2", "FR-013-AC-3")]
    pub fn verify(&self, id: &str) -> Envelope {
        let outcome = self.store.read(id, "events").and_then(|run| {
            let chain = match run.get("events") {
                Some(Value::Array(events)) => verify_chain(events)?,
                other => {
                    jsv::read(other, "entries")?;
                    return Err(CoreError::command_failed(
                        "e.entries is not a function or its return value is not iterable",
                    ));
                }
            };
            Ok(Outcome::new(Data::Chain(chain), run, Vec::new()))
        });
        self.envelope("verify-chain", outcome)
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
            Value::from(GENESIS_HASH),
        )?;
        let new = NewRun {
            id,
            def_name: def.name.clone(),
            def_version: def.version.clone(),
            def_hash: workflow.pinned.content_hash.clone(),
            writer_version: WRITER_VERSION.to_owned(),
            name: input.name.clone().unwrap_or_else(|| def.name.clone()),
            targets: input.targets.clone(),
            phase: def.initial_phase.clone(),
            gate_config,
            open_gates: Vec::new(),
            satisfied_gates: Vec::new(),
            items: IndexMap::new(),
            links: Vec::new(),
            artifacts: Vec::new(),
            open_questions: Vec::new(),
            events: vec![created.clone()],
            state_version: 0,
            skill_path: skill_root.map(|root| self.record_skill_path(&root)),
        };
        let instance = Instance(encode(&new)?);
        self.store.create(&instance)?;
        Ok(Outcome::instance(instance, vec![created]))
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
        let name = instance.get("defName").and_then(Value::as_str);
        let reference = instance.get("skillPath");
        let found = if jsv::truthy(reference) {
            load_skill_with(&self.skill_root(reference)?, &self.js)?
                .into_iter()
                .find(|w| Some(w.pinned.def.name.as_str()) == name)
        } else {
            name.and_then(|name| self.registry.get(name))
                .map(|(_, w)| w.clone())
        };
        let hash = instance.get("defHash").and_then(Value::as_str);
        found
            .filter(|w| Some(w.pinned.content_hash.as_str()) == hash)
            .ok_or_else(|| {
                CoreError::new(
                    ErrorCode::DefinitionHashMismatch,
                    format!(
                        "Workflow definition '{}' does not match instance hash.",
                        instance.text("defName")
                    ),
                    jsv::object(&[
                        ("id", instance.get("id")),
                        ("defName", instance.get("defName")),
                    ]),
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
    fn skill_root(&self, reference: Option<&Value>) -> Result<PathBuf> {
        let not_a_path = |argument: u8, value: Option<&Value>| {
            CoreError::command_failed(format!(
                "The \"paths[{argument}]\" argument must be of type string. Received {}",
                jsv::received(value)
            ))
        };
        let relative = jsv::prop(reference, "relative");
        if let Some(parent) = &self.state_parent {
            if jsv::truthy(relative.as_deref()) {
                let Some(Value::String(relative)) = relative.as_deref() else {
                    return Err(not_a_path(1, relative.as_deref()));
                };
                let candidate = template::resolve(parent, Path::new(relative));
                if candidate.exists() {
                    return Ok(candidate);
                }
            }
        }
        match jsv::read(reference, "absolute")?.as_deref() {
            Some(Value::String(absolute)) => Ok(PathBuf::from(absolute)),
            other => Err(not_a_path(0, other)),
        }
    }

    /// Appends one event for a change and returns the saved run.
    /// `key` is what is read first from the saved run.
    fn commit(
        &self,
        current: &Instance,
        events: &[Event],
        next: Instance,
        key: &str,
    ) -> Result<Instance> {
        let events = events.iter().map(encode).collect::<Result<Vec<_>>>()?;
        self.store.append_and_save(
            current.get("id"),
            &events,
            next,
            current.get("stateVersion"),
        )?;
        self.store.read(&current.text("id"), key)
    }

    /// `key` is what is read first from the run.
    fn mutate(
        &self,
        id: &str,
        key: &str,
        apply: impl FnOnce(&Instance) -> Result<Mutation>,
    ) -> Result<Outcome> {
        let current = self.store.read(id, key)?;
        let (next, kind, payload) = apply(&current)?;
        let prev = last_hash(&current, "e.events")?;
        let event = self.event(self.now()?, kind, payload, prev)?;
        let events = vec![event];
        let saved = self.commit(&current, &events, next, "id")?;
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
            Found::Core(name) => match run_built_in(name, &Facts::of(&context))? {
                Built::Verdict(verdict) => Ok(verdict),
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
                adopt(instance, &reply);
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
        adopt(instance, &reply);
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
        let (id, from) = (instance.text("id"), instance.text("phase"));
        let phase = instance.get("phase").and_then(Value::as_str);
        let transition = def
            .transitions
            .iter()
            .find(|t| Some(t.from.as_str()) == phase && t.to == to)
            .ok_or_else(|| {
                let target = Value::from(to);
                CoreError::new(
                    ErrorCode::TransitionNotFound,
                    format!("Workflow instance '{id}' cannot transition from '{from}' to '{to}'."),
                    jsv::object(&[
                        ("id", instance.get("id")),
                        ("from", instance.get("phase")),
                        ("to", Some(&target)),
                    ]),
                )
            })?;
        let given_id = instance.get("id").cloned();
        // `{ id, from: transition.from, to: transition.to }`, without an absent id.
        let about = |mut details: Value| {
            if let (Some(given), Some(map)) = (&given_id, details.as_object_mut()) {
                map.shift_insert(0, "id".to_owned(), given.clone());
            }
            details
        };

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
                    about(json!({ "from": from, "to": to, "invariant": reference })),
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
                    about(json!({
                        "from": from,
                        "to": to,
                        "invariant": reference,
                        "invariantCode": failure.code,
                        "invariantDetails": failure.details,
                    })),
                ));
            }
        }
        Ok(transition)
    }

    #[implements("FR-006-AC-1", "FR-006-AC-4", "FR-023-AC-3")]
    fn try_advance(&self, id: &str, to: &str) -> Result<Outcome> {
        let mut current = self.store.read(id, "skillPath")?;
        let workflow = self.resolve(&current)?;
        let transition = self.check_transition(&workflow, &mut current, to)?;
        let key = transition.key();
        let chosen = jsv::read(current.get("gateConfig"), &key)?;
        let mode = match chosen.as_deref() {
            None | Some(Value::Null) => Some(transition.default_gate),
            Some(Value::String(mode)) => GateMode::deserialize(Value::from(mode.as_str())).ok(),
            Some(_) => None,
        };
        let satisfied = || -> Result<bool> {
            let done = listed(
                &current,
                "satisfiedGates",
                "(t.satisfiedGates ?? [])",
                "find",
            )?;
            Ok(gate_with(done, "transitionKey", &key)?.is_some())
        };
        if mode == Some(GateMode::Hitl) && !satisfied()? {
            let open = listed(&current, "openGates", "(t.openGates ?? [])", "find")?;
            let (saved, events) = if gate_with(open, "transitionKey", &key)?.is_some() {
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
                let gate = encode(&gate)?;
                let mut gates = open.to_vec();
                gates.push(gate.clone());
                let prev = last_hash(&current, "t.events")?;
                let event = self.event(self.now()?, "gate.deferred", gate, prev)?;
                let next = with(&current, "openGates", Value::Array(gates));
                let events = vec![event];
                (self.commit(&current, &events, next, "id")?, events)
            };
            let mut outcome = Outcome::instance(saved, events);
            outcome.ok = false;
            outcome.state = "gate_deferred";
            return Ok(outcome);
        }

        let mut next = with(&current, "phase", Value::from(to));
        for (field, callee) in [
            ("openGates", "(i.openGates ?? [])"),
            ("satisfiedGates", "(i.satisfiedGates ?? [])"),
        ] {
            let gates = listed(&next, field, callee, "filter")?;
            let rest = gates_without(gates, "transitionKey", &key)?;
            next = with(&next, field, Value::Array(rest));
        }
        if let Some(artifacts) = self.render_artifacts(&workflow, &next)? {
            next = with(&next, "artifacts", Value::Array(artifacts));
        }
        let mut events = Vec::new();
        let mut prev = last_hash(&current, "t.events")?;
        // The phase as the run holds it: a module may have rewritten it.
        let from = current.get("phase");
        let target = Value::from(to);
        // No person reviewed a gate the definition asked one for.
        if mode == Some(GateMode::FullAuto) && transition.default_gate == GateMode::Hitl {
            let event = self.event(
                self.now()?,
                "gate.auto_acked",
                jsv::object(&[
                    ("transitionKey", Some(&Value::from(key.as_str()))),
                    ("from", from),
                    ("to", Some(&target)),
                    ("defaultGate", Some(&encode(&transition.default_gate)?)),
                ]),
                prev,
            )?;
            prev = Value::from(event.hash.as_str());
            events.push(event);
        }
        events.push(self.event(
            self.now()?,
            "phase.advanced",
            jsv::object(&[("from", from), ("to", Some(&target))]),
            prev,
        )?);
        // The follow-ups of declared interviews read the phase before the id.
        let key = match workflow.pinned.def.interviews {
            Some(_) => "phase",
            None => "id",
        };
        let saved = self.commit(&current, &events, next, key)?;
        let followups = follow_ups(&workflow.pinned.def, &saved)?;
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
            .filter(|(_, t)| {
                let phase = advanced.get("phase").and_then(Value::as_str);
                t.phase.as_ref().is_none_or(|p| Some(p.as_str()) == phase)
            })
            .collect();
        if eligible.is_empty() {
            return Ok(None);
        }
        let reference = advanced.get("skillPath");
        let skill = if jsv::truthy(reference) {
            Some(self.skill_root(reference)?)
        } else {
            None
        };
        let skill = skill
            .filter(|path| !path.as_os_str().is_empty())
            .ok_or_else(|| {
                CoreError::new(
                    ErrorCode::TemplateSourceMissing,
                    "Workflows that declare artifactTemplates must be loaded via path-mode (skillPath).",
                    jsv::object(&[
                        ("defName", advanced.get("defName")),
                        ("phase", advanced.get("phase")),
                    ]),
                )
            })?;
        // A run written under an id that is no file name is refused before an
        // artifact of it is written.
        check_id(&advanced.text("id"))?;
        let scope = Scope {
            instance: jsv::object(&[
                ("id", advanced.get("id")),
                ("phase", advanced.get("phase")),
                ("defName", advanced.get("defName")),
            ]),
            items: template::index_items(advanced.get("items"))?,
            now: self.now()?,
            uuid: self.new_id()?,
        };
        // Records that do not have the record shape are dropped.
        let recorded = match advanced.get("artifacts") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(records)) => records.clone(),
            Some(Value::String(_)) => Vec::new(),
            Some(other) => {
                let kind = match other {
                    Value::Bool(b) => format!("boolean {b}"),
                    Value::Number(n) => format!("number {}", json::number(n)),
                    _ => "object".to_owned(),
                };
                return Err(CoreError::command_failed(format!(
                    "{kind} is not iterable (cannot read property Symbol(Symbol.iterator))"
                )));
            }
        };
        let mut prior: IndexMap<String, ArtifactRecord> = recorded
            .iter()
            .filter(|v| v.is_object())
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
        let current = self.store.read(id, "skillPath")?;
        let workflow = self.resolve(&current)?;
        let def = &workflow.pinned.def;
        let declared = def.interviews.as_ref();
        if declared.is_some_and(|all| !all.contains_key(interview_id))
            && jsv::inherited(interview_id).is_some()
        {
            // The inherited member is taken for an interview without questions.
            return Err(CoreError::command_failed("e.questions is not iterable"));
        }
        let interview = declared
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

        let list = items_of(&current, item_type)?;
        let list = jsv::array(Some(list.as_ref()), "o", "findIndex")?;
        let position = list.iter().position(|c| item_id(c) == Some(interview_id));
        let existing = position.and_then(|i| list[i].as_object());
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

        let mut list = list.clone();
        match position {
            Some(at) => list[at] = Value::Object(item),
            None => list.push(Value::Object(item)),
        }
        let next = with_items(&current, item_type, list);
        let event = self.event(
            answered_at,
            "interview.answers_recorded",
            json!({
                "interviewId": interview_id,
                "itemType": item_type,
                "itemId": interview_id,
                "merge": merge,
            }),
            last_hash(&current, "t.events")?,
        )?;
        let events = vec![event];
        let saved = self.commit(&current, &events, next, "id")?;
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
        let mut current = self.store.read(id, "skillPath")?;
        let workflow = self.resolve(&current)?;
        let def = &workflow.pinned.def;
        let declared = def.recipes.as_ref();
        if declared.is_some_and(|all| !all.contains_key(name)) && jsv::inherited(name).is_some() {
            // The inherited member is taken for a recipe without steps.
            return Err(CoreError::command_failed(
                "Cannot read properties of undefined (reading 'entries')",
            ));
        }
        let recipe = declared.and_then(|all| all.get(name)).ok_or_else(|| {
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
                let data = encode(&completed.data)?;
                if run_of(&data).is_some() {
                    current = Instance(data);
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
        match outcome.and_then(|outcome| complete(command, outcome)) {
            Ok(envelope) => envelope,
            Err(error) => failure(command, error),
        }
    }
}

/// The value as the envelope takes it for a run: an object with a string id
/// and phase.
fn run_of(data: &Value) -> Option<&Map<String, Value>> {
    let run = data.as_object()?;
    let text = |field: &str| run.get(field).is_some_and(Value::is_string);
    (text("id") && text("phase")).then_some(run)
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

/// A payload that is itself a run adds its gates, definition hash and
/// gate-aware next actions.
#[implements("FR-011-AC-3")]
fn complete(command: &'static str, outcome: Outcome) -> Result<Envelope> {
    let data = encode(&outcome.data)?;
    let run = run_of(&data);
    let summary = outcome.run.summary();
    // `run?.field ?? summary.field`.
    let field = |name: &str| {
        run.and_then(|r| r.get(name))
            .filter(|v| !v.is_null())
            .or_else(|| summary.get(name))
            .cloned()
    };
    let id = jsv::string(field("id").as_ref());
    let status = || NextAction {
        command: format!("ix-flow status {id}"),
        description: "Inspect current workflow state.",
        required_for: None,
    };
    let first = |name: &str| -> Option<Value> {
        let gates = run?.get(name);
        let gate = jsv::prop(gates, "0")?.into_owned();
        jsv::truthy(Some(&gate)).then_some(gate)
    };
    let of = |gate: &Value, name: &str| jsv::string(jsv::prop(Some(gate), name).as_deref());
    let retry = |to: String| NextAction {
        command: format!("ix-flow advance {id} {to}"),
        description: "Retry the deferred transition after acknowledgement.",
        required_for: None,
    };
    let next_actions = if let Some(gate) = first("openGates") {
        let to = of(&gate, "to");
        vec![
            NextAction {
                command: format!("ix-flow ack {id} {} --reviewer <user>", of(&gate, "token")),
                description: "Record human approval to complete the deferred transition.",
                required_for: Some(format!("advance to {to}")),
            },
            retry(to),
        ]
    } else if let Some(gate) = first("satisfiedGates").filter(|_| command == "ack") {
        vec![retry(of(&gate, "to"))]
    } else {
        vec![status()]
    };
    let open_gates = run
        .and_then(|r| r.get("openGates"))
        .filter(|v| !v.is_null())
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    let def_hash = run.and_then(|r| r.get("defHash")).cloned();
    let is_run = run.is_some();
    Ok(Envelope::Completed(Box::new(Completed {
        ok: outcome.ok,
        command,
        instance_id: field("id"),
        state: outcome.state,
        current_phase: field("phase"),
        state_version: field("stateVersion"),
        summary,
        data: outcome.data,
        events: outcome.events,
        error: outcome.error,
        recipe_steps: outcome.recipe_steps,
        interview_followups: outcome.interview_followups,
        transitions_available: is_run.then(Vec::new),
        open_gates,
        def_hash,
        cli_version: version(),
        next_action_commands: next_actions.iter().map(|a| a.command.clone()).collect(),
        next_actions,
    })))
}
