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
    RecipeStepRun, RunState,
};
use crate::error::{CoreError, ErrorCode, Result};
use crate::event::{
    check_state, verify_chain, Actor, ActorKind, Event, EventKind, StateCheck, GENESIS_HASH,
};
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

mod advance;
mod create;
mod gates;
mod items;
mod recipe;
mod reply;
mod values;

use values::*;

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
    state: RunState,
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
            state: RunState::Ok,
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
type Mutation = (Instance, EventKind, Value);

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

    fn event(&self, ts: String, kind: EventKind, payload: Value, prev: Value) -> Result<Event> {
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
            let open = listed(current, "openGates")?;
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
            let mut done = copied(current, "satisfiedGates")?;
            done.push(ack.clone());
            let next = with(current, "openGates", Value::Array(rest));
            let next = with(&next, "satisfiedGates", Value::Array(done));
            Ok((next, EventKind::GateAcknowledged, ack))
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

    /// Returns the log.
    #[implements("FR-018-AC-1", "FR-018-AC-2")]
    pub fn history(&self, id: &str) -> Envelope {
        let outcome = self.store.read(id, "events").map(|run| {
            let data = run.get("events").cloned().map_or(Data::Absent, Data::Log);
            Outcome::new(data, run, Vec::new())
        });
        self.envelope("history", outcome)
    }

    /// Checks the hash chain, and the run against its last event.
    #[implements(
        "FR-013-AC-2",
        "FR-013-AC-3",
        "FR-013-AC-5",
        "FR-013-AC-6",
        "FR-013-AC-7"
    )]
    pub fn verify(&self, id: &str) -> Envelope {
        let outcome = self.store.read(id, "events").and_then(|run| {
            let chain = match run.get("events") {
                Some(Value::Array(events)) => {
                    let mut chain = verify_chain(events)?;
                    chain.check_run(&run.0, events);
                    chain
                }
                _ => {
                    return Err(CoreError::command_failed(
                        "'events' in the run file is not a list",
                    ));
                }
            };
            Ok(Outcome::new(Data::Chain(chain), run, Vec::new()))
        });
        self.envelope("verify-chain", outcome)
    }

    /// Appends the events of one change and returns the saved run. The last one
    /// records the digest of that run. `key` is what is read first from it.
    fn commit(
        &self,
        current: &Instance,
        events: &mut Vec<Event>,
        next: Instance,
        key: &str,
    ) -> Result<Instance> {
        // The run as the store holds it: a skill's module may have rewritten
        // `current`, which is no change outside ix-flow.
        let stored = self.store.get(&jsv::string(current.get("id")));
        if let Ok(stored) = stored {
            let log = stored.get("events").and_then(Value::as_array);
            let changed = log.is_some_and(|log| check_state(&stored.0, log) == StateCheck::Changed);
            if changed && !events.is_empty() {
                if events[0].has_closed_payload() {
                    let first = events[0].prev_hash.clone();
                    events.insert(0, self.run_recorded(&events[0], first)?);
                }
                events[0].mark_changed_outside();
                let mut prev = events[0].hash.clone();
                for event in &mut events[1..] {
                    event.follow(&prev);
                    prev.clone_from(&event.hash);
                }
            }
        }
        if let Some(gate) = events.last().filter(|last| last.has_closed_payload()) {
            let record = self.run_recorded(gate, Value::from(gate.hash.as_str()))?;
            events.push(record);
        }
        if let Some(last) = events.last_mut() {
            let mut saved = jsv::spread(Some(&next.0));
            if let Some(id) = current.get("id") {
                saved.insert("id".to_owned(), id.clone());
            }
            let version = jsv::plus_one(current.get("stateVersion"));
            saved.insert("stateVersion".to_owned(), version);
            last.seal(&Value::Object(saved));
        }
        let events = events.iter().map(encode).collect::<Result<Vec<_>>>()?;
        self.store.append_and_save(
            current.get("id"),
            &events,
            next,
            current.get("stateVersion"),
        )?;
        self.store.read(&current.text("id"), key)
    }

    /// The event beside `gate` that says of the run what the gate event cannot.
    #[implements("FR-013-AC-8")]
    fn run_recorded(&self, gate: &Event, prev: Value) -> Result<Event> {
        self.event(gate.ts.clone(), EventKind::RunRecorded, json!({}), prev)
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
        let prev = last_hash(&current)?;
        let event = self.event(self.now()?, kind, payload, prev)?;
        let mut events = vec![event];
        let saved = self.commit(&current, &mut events, next, "id")?;
        Ok(Outcome::instance(saved, events))
    }
}
