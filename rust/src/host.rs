//! The hidden commands the JavaScript package calls. Each reads one request
//! line from stdin; only JSON lines go to stdout.

use std::cell::RefCell;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ix_trace_rs::implements;
use serde_json::{json, Map, Value};

use crate::definition::{Definition, Interview, Pinned};
use crate::envelope::Envelope;
use crate::error::{CoreError, Result};
use crate::event::{Actor, Event};
use crate::instance::{Instance, TargetRef};
use crate::invariants::{built_in, run_built_in, Built, Facts};
use crate::js::{answer, request, Peer};
use crate::json;
use crate::package;
use crate::runner::{AckInput, CreateInput, Runner, Source};
use crate::schema;
use crate::shapes;
use crate::skill::{Batch, Script, Workflow};
use crate::store::{Runs, Store};
use crate::template;

struct Streams {
    input: Box<dyn BufRead>,
    output: Box<dyn Write>,
}

impl Streams {
    fn line(&mut self) -> Result<String> {
        let mut line = String::new();
        match self.input.read_line(&mut line) {
            Ok(read) if read > 0 => Ok(line),
            _ => Err(CoreError::command_failed("the calling program went away")),
        }
    }

    fn say(&mut self, line: &str) -> Result<()> {
        self.output
            .write_all(line.as_bytes())
            .and_then(|()| self.output.flush())
            .map_err(|e| CoreError::command_failed(e.to_string()))
    }
}

/// The JavaScript program that started this process.
struct Parent(RefCell<Streams>);

impl Peer for Parent {
    fn call(&self, method: &str, params: Value) -> Result<Value> {
        let mut params = match params {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        params.insert("call".to_owned(), Value::from(method));
        let mut streams = self.0.borrow_mut();
        streams.say(&request(method, Value::Object(params)))?;
        answer(&streams.line()?)
    }
}

/// A host's own run store.
struct HostStore(Rc<dyn Peer>);

impl Runs for HostStore {
    fn create(&self, instance: &Instance) -> Result<()> {
        self.0
            .call("store.create", json!({ "instance": encode(instance)? }))
            .map(drop)
    }

    fn get(&self, id: &str) -> Result<Instance> {
        let mut run = self.0.call("store.get", json!({ "id": id }))?;
        shapes::read_run(&mut run).map_err(CoreError::command_failed)?;
        decode(run)
    }

    fn append_and_save(
        &self,
        id: &str,
        events: &[Event],
        next: Instance,
        expected: u64,
    ) -> Result<()> {
        self.0
            .call(
                "store.appendAndSave",
                json!({
                    "id": id,
                    "events": encode(&events)?,
                    "state": encode(&next)?,
                    "expectedVersion": expected,
                }),
            )
            .map(drop)
    }
}

fn encode<T: serde::Serialize>(value: &T) -> Result<Value> {
    serde_json::to_value(value).map_err(|e| CoreError::command_failed(e.to_string()))
}

fn decode<T: serde::de::DeserializeOwned + serde::Serialize>(value: Value) -> Result<T> {
    json::typed(value).map_err(CoreError::command_failed)
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn optional(value: &Value, key: &str) -> Option<String> {
    value[key].as_str().map(str::to_owned)
}

fn gate_mode(value: &Value) -> Result<crate::definition::GateMode> {
    decode(value.clone())
}

fn create_input(input: &Value) -> Result<CreateInput> {
    let targets: Vec<TargetRef> = match &input["targets"] {
        Value::Null => Vec::new(),
        targets => decode(targets.clone())?,
    };
    let gate = match &input["gateMode"] {
        Value::Null => None,
        mode => Some(gate_mode(mode)?),
    };
    let gates = input["gates"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, mode)| Ok((key.clone(), gate_mode(mode)?)))
        .collect::<Result<_>>()?;
    Ok(CreateInput {
        id: optional(input, "id"),
        definition_name: optional(input, "definitionName"),
        name: optional(input, "name"),
        targets,
        skill_path: optional(input, "skillPath")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from),
        gate_mode: gate,
        gates,
    })
}

/// A plugin's workflow. A host's definitions are taken as given, hash and all
/// the properties the runner does not read included.
#[implements("FR-023-AC-10")]
fn workflow(entry: &Value, js: &Rc<dyn Peer>) -> Result<Workflow> {
    let given = &entry["definition"];
    let content_hash = text(given, "contentHash").to_owned();
    let mut read = schema::readable(given.clone());
    if let Some(map) = read.as_object_mut() {
        map.shift_remove("contentHash");
    }
    let def: Definition = decode(read)?;
    let names = entry["names"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| n.as_str().map(str::to_owned))
        .collect();
    Ok(Workflow {
        pinned: Pinned {
            def,
            content_hash,
            source: Some(given.clone()),
        },
        provider: None,
        script: entry["module"].as_u64().map(|module| Script {
            peer: Rc::clone(js),
            module,
            names,
        }),
        batch: entry["provider"].as_u64().map(|provider| Batch {
            peer: Rc::clone(js),
            provider,
        }),
    })
}

fn source(js: &Rc<dyn Peer>, method: &'static str) -> Source {
    let js = Rc::clone(js);
    Box::new(move || {
        js.call(method, json!({}))?
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| CoreError::command_failed(format!("{method} returned no string")))
    })
}

fn runner(options: &Value, js: &Rc<dyn Peer>) -> Result<Runner> {
    let cwd = PathBuf::from(text(options, "cwd"));
    let callers = options["callers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| n.as_str().map(str::to_owned))
        .collect();
    let actor: Actor = decode(options["actor"].clone())?;
    let mut runner = Runner::new(cwd, Path::new(text(options, "stateDir")))
        .with_actor(actor)
        .with_peer(Rc::clone(js), callers);
    if options["store"] == true {
        runner = runner.with_store(Box::new(HostStore(Rc::clone(js))));
    }
    if options["sources"] == true {
        runner = runner.with_sources(source(js, "now"), source(js, "uuid"));
    }
    for plugin in options["plugins"].as_array().into_iter().flatten() {
        let workflows = plugin["workflows"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|entry| workflow(entry, js))
            .collect::<Result<_>>()?;
        runner.register(text(plugin, "source"), workflows)?;
    }
    Ok(runner)
}

fn operate(runner: &Runner, method: &str, input: &Value) -> Result<Envelope> {
    let id = text(input, "id");
    let item_type = text(input, "type");
    Ok(match method {
        "create" => runner.create(&create_input(input)?),
        "status" => runner.status(id),
        "progress" => runner.progress(id),
        "history" => runner.history(id),
        "verifyChain" => runner.verify(id),
        "advance" => runner.advance(id, text(input, "to")),
        "ack" => runner.ack(
            id,
            &AckInput {
                token: text(input, "token").to_owned(),
                reviewer: optional(input, "reviewer"),
                note: optional(input, "note"),
            },
        ),
        "recordAnswers" => runner.record_answers_value(
            id,
            text(input, "interviewId"),
            input.get("answers"),
            truthy(&input["merge"]),
        ),
        "runRecipe" => runner.run_recipe(id, text(input, "name")),
        "addItem" => runner.add_item(id, item_type, &input["item"]),
        "seedSystemOwnedItem" => runner.seed_system_owned_item(id, item_type, &input["item"]),
        "updateItem" => runner.update_item(id, item_type, text(input, "itemId"), &input["patch"]),
        "linkItems" => runner.link(id, input.get("link")),
        other => {
            return Err(CoreError::command_failed(format!("unknown method {other}")));
        }
    })
}

/// One method of the host's runner: `{method, input, options}` in, then any
/// number of `{call}` lines answered by the host, then `{result}`.
#[implements("FR-023-AC-10")]
fn serve(streams: Streams) -> Result<()> {
    let parent = Rc::new(Parent(RefCell::new(streams)));
    let asked = {
        let line = parent.0.borrow_mut().line()?;
        json::parse_stored(&line).map_err(|e| CoreError::command_failed(e.to_string()))?
    };
    let js: Rc<dyn Peer> = parent.clone();
    let done = runner(&asked["options"], &js)
        .and_then(|runner| operate(&runner, text(&asked, "method"), &asked["input"]))
        .and_then(|envelope| encode(&envelope));
    let reply = match done {
        Ok(envelope) => json!({ "result": envelope }),
        Err(error) => json!({ "failure": failure(&error) }),
    };
    let result = parent
        .0
        .borrow_mut()
        .say(&format!("{}\n", json::compact(&reply)));
    result
}

fn failure(error: &CoreError) -> Value {
    json!({
        "code": error.code.as_str(),
        "message": error.message,
        "details": error.details,
    })
}

/// Whether JavaScript takes `value` for true.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// One field of a run, read as a run file's is.
fn decode_run<T: serde::de::DeserializeOwned + serde::Serialize>(
    mut run: Value,
    field: &str,
) -> Result<T> {
    shapes::read_run(&mut run).map_err(CoreError::command_failed)?;
    decode(run[field].take())
}

/// A built-in condition, for JavaScript code that calls one. It decodes only
/// what the condition reads, as the TypeScript condition does.
fn invariant(asked: &Value) -> Result<Value> {
    let name = built_in(text(asked, "name"))
        .ok_or_else(|| CoreError::command_failed("unknown built-in invariant"))?;
    let arg = text(asked, "arg");
    let instance = &asked["instance"];
    let list = |key: &str| {
        instance[key]
            .as_array()
            .ok_or_else(|| CoreError::command_failed(format!("the run has no {key} list")))
    };
    let mut links: &[Value] = &[];
    let mut open_questions = 0;
    let mut interview: Option<Interview> = None;
    let mut items = Default::default();
    match name {
        "acyclic" => links = list("links")?,
        "no_open_questions" => open_questions = list("openQuestions")?.len(),
        _ => {
            if let Some(given) = asked["definition"]["interviews"].get(arg) {
                let wrapped = json!({ "interviews": { "asked": given } });
                let mut read = schema::readable(wrapped);
                interview = Some(decode(read["interviews"]["asked"].take())?);
                items = decode_run(json!({ "items": instance["items"] }), "items")?;
            }
        }
    }
    let facts = Facts {
        links,
        open_questions,
        interview: interview.as_ref(),
        items: &items,
        arg,
    };
    match run_built_in(name, &facts) {
        Built::Verdict(Ok(())) => Ok(json!({ "result": true })),
        Built::Verdict(Err(refused)) => Ok(json!({
            "result": { "ok": false, "code": refused.code, "details": refused.details },
        })),
        Built::Delegate(custom) => Ok(json!({ "delegate": custom })),
        Built::Broken(why) => Err(CoreError::command_failed(why)),
    }
}

/// The TypeScript store's write: check and write under the writer lock.
#[implements("FR-023-AC-12", "FR-023-AC-8")]
fn commit(asked: &Value, cwd: &Path) -> Result<()> {
    let root = template::resolve(cwd, Path::new(text(asked, "stateDir")));
    let store = Store::new(root);
    if text(asked, "operation") == "create" {
        let mut run = asked["instance"].clone();
        shapes::read_run(&mut run).map_err(CoreError::command_failed)?;
        return store.create(&decode(run)?);
    }
    let events: Vec<Event> = decode_run(json!({ "events": asked["events"] }), "events")?;
    let mut state = asked["state"].clone();
    shapes::read_run(&mut state).map_err(CoreError::command_failed)?;
    let next: Instance = decode(state)?;
    let expected = asked["expectedVersion"]
        .as_u64()
        .ok_or_else(|| CoreError::command_failed("expectedVersion is required"))?;
    store.append_and_save(text(asked, "id"), &events, next, expected)
}

/// Runs a hidden command; `None` when `command` is not one.
pub(crate) fn run(command: &str, argument: Option<&std::ffi::OsStr>, cwd: &Path) -> Option<u8> {
    let mut streams = Streams {
        input: Box::new(std::io::stdin().lock()),
        output: Box::new(std::io::stdout()),
    };
    let done = match command {
        "__host" => serve(streams),
        "__invariant" => {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut streams.input, &mut text)
                .map_err(|e| CoreError::command_failed(e.to_string()))
                .and_then(|_| {
                    json::parse_stored(&text).map_err(|e| CoreError::command_failed(e.to_string()))
                })
                .and_then(|asked| invariant(&asked))
                .and_then(|reply| streams.say(&format!("{}\n", json::compact(&reply))))
        }
        "__commit" => {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut streams.input, &mut text)
                .map_err(|e| CoreError::command_failed(e.to_string()))
                .and_then(|_| {
                    json::parse_stored(&text).map_err(|e| CoreError::command_failed(e.to_string()))
                })
                .and_then(|asked| {
                    let reply = match commit(&asked, cwd) {
                        Ok(()) => json!({ "ok": null }),
                        Err(error) => json!({ "error": failure(&error) }),
                    };
                    streams.say(&format!("{}\n", json::compact(&reply)))
                })
        }
        "__package-check" => {
            let missing = package::missing(&template::resolve(cwd, Path::new(argument?)));
            if missing.is_empty() {
                Ok(())
            } else {
                Err(CoreError::command_failed(format!(
                    "no ix-flow binary for {}; a release carries all six",
                    missing.join(", ")
                )))
            }
        }
        _ => return None,
    };
    Some(match done {
        Ok(()) => 0,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "{}", error.message);
            1
        }
    })
}
