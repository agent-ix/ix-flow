//! Independent interface oracle from the published operating contract and
//! Markdown state tables. Fixtures supply facts, never a selected row.
use super::*;
use crate::definition::parse_definition;
use crate::event::{ActorKind, GENESIS_HASH};
use crate::store::Store;
use ix_trace_rs::trace;
use selection::{Binding, Eligibility};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

mod accounting;
mod boundaries;
mod oracle;

const M71: &str = include_str!("../../../spec/machines/workflow-run/machine.md");
const M72: &str = include_str!("../../../spec/machines/workflow-gate/machine.md");
const BEFORE: &str = "2026-12-30T00:00:00.001Z";
const DEADLINE: &str = "2026-12-30T00:00:00.002Z";
const IMPLEMENTATION: &str = env!("IX_FLOW_SOURCE_REVISION");
fn contract(s: &str) -> Value {
    let header = s.split("---").nth(1).unwrap();
    crate::yaml::parse(header).unwrap()["operating_contract"].clone()
}
fn tail(s: &Value) -> &str {
    s.as_str().unwrap().rsplit('/').next().unwrap()
}
fn definition() -> Value {
    json!({
        "name":"review","version":"1","initialPhase":"draft",
        "phases":[{"name":"draft"},{"name":"publish","terminal":true},{"name":"revise"}],
        "transitions":[{"from":"draft","to":"publish","defaultGate":"hitl"},{"from":"draft","to":"revise","defaultGate":"auto"}],
        "itemSchemas":{"note":{},"system":{},"responses":{}},
        "systemOwnedItemTypes":["system"],"linkSchemas":{"rel":{}},
        "interviews":{"form":{"itemType":"responses","questions":[{"key":"name","type":"text","prompt":"Name","required":true},{"key":"title","type":"text","prompt":"Title","required":true}]}},
        "governance":{"format":1,"revision":"method/1","participants":[{"issuer":"lab","id":"actor"}],"edges":{"draft->publish":{"human":{"issuer":"lab","id":"person"},"deadline":DEADLINE},"draft->revise":{"automatic":"automatic/1"}}}
    })
}
fn facts() -> BTreeMap<String, Proof> {
    let mut all = BTreeMap::new();
    for spec in [M71, M72] {
        for guard in contract(spec)["guards"].as_array().unwrap() {
            for e in guard["evidence"].as_array().unwrap() {
                let name = tail(&e["fact"]);
                all.insert(
                    name.into(),
                    Proof {
                        authority: tail(&e["authority"]).into(),
                        reference: format!("record/{name}"),
                    },
                );
            }
        }
    }
    all
}

fn request(command: Command) -> Request {
    Request {
        run: "demo".into(),
        key: "input".into(),
        revision: 0,
        gate: None,
        command,
    }
}
fn principal(id: &str) -> Principal {
    Principal {
        issuer: "lab".into(),
        id: id.into(),
    }
}
fn cut(q: Request, pin: &Pinned, role: &str) -> Cut {
    let human = role == "permitted_human";
    let owner = match q.command {
        Command::Create => "Board",
        Command::Due | Command::Arm | Command::Close => "M72-DeadlineClockAuthority",
        Command::Observe
        | Command::Decide
        | Command::Approve { .. }
        | Command::Refuse { .. }
        | Command::Present { .. } => "M72",
        _ => "M71",
    };
    Cut {
        root: Default::default(),
        authorization: Proof {
            authority: "lab".into(),
            reference: format!("grant/{}", q.key),
        },
        cause: Proof {
            authority: owner.into(),
            reference: format!("input/{}", q.key),
        },
        original: q,
        principal: if human { "person" } else { "actor" }.into(),
        actor: if human {
            ActorKind::Human
        } else {
            ActorKind::Service
        },
        issuer: "lab".into(),
        role: role.into(),
        invocation: "Board/intent".into(),
        definition_hash: pin.content_hash.clone(),
        assignment: None,
        current_assignment: None,
        consumer: None,
        contracts: ["M71", "M72"]
            .into_iter()
            .map(|k| {
                (
                    k.into(),
                    (
                        "ix://agent-ix/dev-team/FR-020".into(),
                        "aba3ce767b18eb268c1bbbb18876d9297d0da7a9".into(),
                    ),
                )
            })
            .collect(),
        facts: facts(),
        permitted: Some(true),
        read: true,
        read_token: true,
        human: human.then(|| principal("person")),
        presentation: Some((
            principal("person"),
            "app-ref".into(),
            vec!["approve".into(), "refuse".into()],
        )),
        automatic: Some("automatic/1".into()),
        capability: Some(Capability::Enabled {
            implementation: IMPLEMENTATION.into(),
            approval: "deployed".into(),
        }),
        cleared: Some("ready".into()),
        delegate_for: None,
        custody: Some(Custody::Settled("checked".into())),
        clock: Some(("lab/runner".into(), "1".into())),
        verdicts: BTreeMap::new(),
        wait: None,
    }
}
fn context<'a>(p: &'a Pinned, c: &'a Cut, now: &'a str) -> Context<'a> {
    Context {
        request: &c.original,
        cut: c,
        pinned: p,
        policy: p.def.governance.as_ref().unwrap(),
        now,
        id: "evt_local",
        gate_reference: "application-reference",
        previous: GENESIS_HASH,
    }
}
fn item(id: &str) -> Map<String, Value> {
    json!({"id":id}).as_object().unwrap().clone()
}
fn link() -> Prerequisite {
    Prerequisite::Link {
        kind: "rel".into(),
        source: "a".into(),
        target: "b".into(),
    }
}
fn input(number: u8, gate: bool) -> Command {
    use Command::*;
    if gate {
        return match number {
            1..=7 => Evaluate,
            8 | 9 => Decide,
            10 => Present {
                token: "app-ref".into(),
            },
            11 | 14 => Approve {
                token: "app-ref".into(),
            },
            12 | 15 => Refuse {
                token: "app-ref".into(),
                reason: "changes".into(),
            },
            13 | 16 => Due,
            17..=21 | 23 | 25 | 26 => Account,
            _ => unreachable!(),
        };
    }
    match number {
        1 | 37 => Seed {
            kind: "system".into(),
            item: item("first"),
        },
        2 | 4 | 7 => Add {
            kind: "note".into(),
            item: item("first"),
        },
        3 => Activate,
        5 | 8 => Update {
            kind: "note".into(),
            id: "a".into(),
            patch: item("ignored"),
        },
        6 | 9 | 38 => Link {
            kind: "rel".into(),
            source: "a".into(),
            target: "b".into(),
        },
        10 | 11 => Advance {
            to: "publish".into(),
        },
        12 | 13 | 39 => Answer {
            interview: "form".into(),
            answers: if number == 13 {
                json!({"name":"A"})
            } else {
                json!({"name":"A","title":"B"})
            }
            .as_object()
            .unwrap()
            .clone(),
        },
        14 | 17..=20 => Observe,
        15 | 16 => Commit,
        21..=23 => Hold {
            cause: "pause".into(),
            condition: "ready".into(),
        },
        24 => Resume {
            hold: "hold".into(),
        },
        25..=29 | 44 => Cancel {
            reason: "stop".into(),
        },
        30..=36 | 40..=43 => Recover,
        _ => unreachable!(),
    }
}
fn fixture(n: u8, gate: bool, from: &str, role: &str) -> (Pinned, Cut, Run) {
    if gate && matches!(n, 17..=21 | 23) {
        let (s, c) = accounting::staged_account(n);
        let journal: Value =
            serde_json::from_slice(&std::fs::read(s.dir.path().join("governed.json")).unwrap())
                .unwrap();
        let records = journal["records"].as_array().unwrap();
        let mut r: Run = serde_json::from_value(records.last().unwrap()["run"].clone()).unwrap();
        let original = records
            .iter()
            .find(|entry| entry["original"] == c.facts["M72-GateBinding"].reference)
            .unwrap();
        r.gate = serde_json::from_value(original["run"]["gate"].clone()).unwrap();
        assert_eq!(json!(r.gate().unwrap().state), from);
        assert_eq!(c.role, role);
        return (s.pin, c, r);
    }
    let mut d = definition();
    let rule = &mut d["governance"]["edges"]["draft->publish"];
    let needs = match (gate, n) {
        (true, 3 | 5 | 7) | (false, 37 | 44) => vec![Prerequisite::Seed("system".into())],
        (false, 38) => vec![link()],
        (false, 39) => vec![Prerequisite::Interview("form".into())],
        _ => vec![],
    };
    rule["prerequisites"] = json!(needs);
    if !gate && n == 1 {
        d["governance"]["bootstrap"] = json!("system")
    }
    if !gate && matches!(n, 11..=13) {
        d["transitions"][0]["invariants"] = json!(["interview.complete:form"]);
        d["governance"]["edges"]["draft->publish"]["evaluators"] =
            json!({"interview.complete:form":"ix-flow/interview.complete@1"});
    }
    let pin = parse_definition(d).unwrap();
    let mut c = cut(request(input(n, gate)), &pin, role);
    let original = cut(request(Command::Create), &pin, "run_owner");
    let mut r = run::admit(&context(&pin, &original, BEFORE)).unwrap().run;
    r.revision = 6;
    r.state = if gate {
        State::Advancing
    } else {
        serde_json::from_value(json!(from)).unwrap()
    };
    if r.state == State::Held {
        r.hold = Some(("hold".into(), principal("actor"), "ready".into()))
    }
    if r.state == State::AwaitingInput {
        r.obligation = Some("publish".into());
        r.missing = vec!["form:name".into(), "form:title".into()]
    }
    r.items.insert(
        "note".into(),
        [("a".into(), item("a")), ("b".into(), item("b"))]
            .into_iter()
            .collect(),
    );
    if gate || matches!(n,14..=20|23|28|30..=44) {
        let auto = if gate {
            n == 8 || n == 26
        } else {
            matches!(n, 14 | 15 | 33)
        };
        let mut p = Reservation {
            key: "advance".into(),
            from: "draft".into(),
            to: if auto { "revise" } else { "publish" }.into(),
            predecessor: 3,
            e505: "reserve".into(),
            generation: 1,
            observed: None,
            supplemental: None,
        };
        if gate && matches!(n, 2..=7) {
            p.supplemental = Some((
                match n {
                    2 | 3 => "item.system_seeded",
                    4 | 5 => "items.linked",
                    _ => "interview.answers_recorded",
                }
                .into(),
                "supplement".into(),
            ))
        }
        let state = if gate {
            serde_json::from_value(json!(from)).unwrap()
        } else {
            match n {
                14 | 15 | 33 => GateState::AutoAcknowledged,
                16 | 18 | 32 | 34 | 36 => GateState::Acknowledged,
                19 | 40 | 42 => GateState::Refused,
                20 | 41 | 43 => GateState::Expired,
                37..=39 | 44 => GateState::Proposed,
                _ => GateState::Deferred,
            }
        };
        if matches!((gate, n), (false, 15 | 16 | 33 | 34) | (true, 25 | 26)) {
            p.observed = Some("result".into())
        }
        let issued = matches!(
            state,
            GateState::Deferred
                | GateState::AwaitingAcknowledgement
                | GateState::Acknowledged
                | GateState::Refused
                | GateState::Expired
        );
        let g = Gate {
            compare: Compare {
                advance: p.key.clone(),
                generation: 1,
                revision: 2,
            },
            state,
            original: p.clone(),
            token: (issued && state != GateState::Expired).then(|| "app-ref".into()),
            deferred: issued.then(|| "deferral".into()),
            presented: (state == GateState::AwaitingAcknowledgement).then(|| "presentation".into()),
            outcome: matches!(
                state,
                GateState::Acknowledged
                    | GateState::AutoAcknowledged
                    | GateState::Refused
                    | GateState::Expired
            )
            .then(|| "result".into()),
            deadline: issued.then(|| DEADLINE.into()),
            clock: issued.then(|| c.clock.clone().unwrap()),
            registration: issued.then(|| "armed".into()),
            closed: None,
            evaluated: None,
            missing: needs.into_iter().collect(),
        };
        r.generation = 1;
        r.pending = Some(p.clone());
        r.gate = Some(g);
        if matches!((gate, n), (false, 33 | 34) | (true, 25 | 26)) {
            if gate {
                r.phase = p.to.clone();
                r.pending = None
            }
            r.committed = Some((p, "committed".into()))
        }
        if !gate && n == 30 {
            r.gate = None;
            c.custody = Some(Custody::NeverApplied(
                c.facts["M71-AdvanceReadback"].reference.clone(),
            ))
        }
    }
    c.original.revision = r.revision;
    c.original.gate = r.gate.as_ref().map(|g| g.compare.clone());
    for (fact, id) in [
        ("E285", "committed"),
        ("E286", "deferral"),
        ("E287", "result"),
        ("E288", "result"),
        ("E507", "result"),
        ("E504", "cancel"),
    ] {
        c.facts.get_mut(fact).unwrap().reference = id.into();
    }
    (pin, c, r)
}
fn cols(line: &str) -> Vec<&str> {
    line.trim_matches('|').split('|').map(str::trim).collect()
}

fn assert_input(input: &Value, trigger: &str) {
    assert_eq!(input["kind"], trigger);
    let owner = if trigger.starts_with("M71") {
        "workflow-run"
    } else {
        "workflow-gate"
    };
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../spec/machines/{owner}/{trigger}.md"));
    let doc = std::fs::read_to_string(path).unwrap();
    let schema: Value = serde_json::from_str(
        doc.split("```json")
            .nth(1)
            .unwrap()
            .split("```")
            .next()
            .unwrap(),
    )
    .unwrap();
    let body = input["payload"].as_object().unwrap();
    for name in schema["required"].as_array().unwrap() {
        assert!(
            body.contains_key(name.as_str().unwrap()),
            "{trigger} {name}"
        );
    }
    for (key, value) in body {
        let field = &schema["properties"][key];
        if let Some(choices) = field["enum"].as_array() {
            assert!(choices.contains(value), "{trigger} {key} {value}");
            continue;
        }
        assert!(
            match field["type"].as_str().unwrap() {
                "string" => value.is_string(),
                "array" => value
                    .as_array()
                    .is_some_and(|xs| !xs.is_empty() && xs.iter().all(Value::is_object)),
                "object" => value.as_object().is_some_and(|v| !v.is_empty()),
                _ => false,
            },
            "{trigger} {key}"
        );
    }
}

#[trace(
    "FR-026-AC-1",
    "FR-026-AC-2",
    "FR-026-AC-3",
    "FR-026-AC-4",
    "FR-026-AC-5"
)]
#[test]
fn published_rows_select_exact_moves_and_require_every_declared_owner() {
    for (spec, gate, count) in [(M71, false, 44), (M72, true, 24)] {
        let table = contract(spec);
        assert_eq!(table["common_contract"], selection::CONTRACT);
        assert_eq!(table["common_revision"], selection::COMMON);
        let mut seen = BTreeSet::new();
        let transitions = spec
            .split("## Transitions")
            .nth(1)
            .unwrap()
            .split("## State diagram")
            .next()
            .unwrap();
        for row in table["transitions"].as_array().unwrap() {
            let id = row["id"].as_str().unwrap();
            assert!(seen.insert(id));
            let n = id.split("-B").nth(1).unwrap().parse::<u8>().unwrap();
            let op = row["operation"].as_str().unwrap();
            let line = transitions.lines().find(|s| s.contains(op)).unwrap();
            let [from, to, operation, guard, _] = cols(line)[..] else {
                panic!("{id}")
            };
            assert_eq!(op, operation);
            let concordance = cols(
                spec.lines()
                    .find(|s| s.starts_with(&format!("| {id} |")))
                    .unwrap(),
            );
            assert_eq!(
                (concordance[2], concordance[3], concordance[4]),
                (from, tail(&row["event"]), to)
            );
            let actor = row["actor"].as_str().unwrap();
            let binding = if gate {
                Binding::gate(n)
            } else {
                Binding::run(n)
            }
            .unwrap();
            assert_eq!((binding.guard, binding.actor), (guard, actor), "{id}");
            let (pin, c, r) = fixture(n, gate, from, actor);
            let apply = |cut: &Cut| {
                let ctx = context(
                    &pin,
                    cut,
                    if gate && matches!(n, 13 | 16) {
                        DEADLINE
                    } else {
                        BEFORE
                    },
                );
                if gate {
                    gate::transition(&ctx, &r)
                } else {
                    run::transition(&ctx, &r)
                }
            };
            let m = apply(&c).unwrap_or_else(|e| panic!("{id}: {e:?}"));
            assert_eq!(m.row, id);
            let expected = oracle::result(&r, n, gate, to);
            assert_eq!(m.run, expected, "{id}");
            assert_eq!(
                m.projection,
                if gate { n >= 25 } else { matches!(n, 33 | 34) },
                "{id}"
            );
            let trigger = tail(&row["event"]);
            let local = super::input::qualify(
                &context(
                    &pin,
                    &c,
                    if trigger == "M72-GateDeadlineDue" {
                        DEADLINE
                    } else {
                        BEFORE
                    },
                ),
                Some(&r),
                &m,
            )
            .unwrap();
            if trigger.starts_with('M') {
                assert_input(&encode(&local.unwrap()).unwrap(), trigger);
            } else if gate && n <= 7 {
                let expected = match r
                    .pending()
                    .unwrap()
                    .supplemental
                    .as_ref()
                    .map(|(name, _)| name.as_str())
                {
                    None => "E505",
                    Some("item.system_seeded") => "E292",
                    Some("items.linked") => "E293",
                    Some("interview.answers_recorded") => "E289",
                    _ => unreachable!(),
                };
                assert_eq!(trigger, expected);
                assert_eq!(
                    encode(&local.unwrap()).unwrap()["kind"],
                    "M72-GatePrerequisiteEvidence"
                );
            } else {
                assert!(local.is_none());
                assert!(m.evidence.contains_key(trigger), "{id}");
            }
            let next = if gate {
                json!(m.run.gate().unwrap().state)
            } else {
                json!(m.run.state)
            };
            assert_eq!(next, to, "{id}");
            assert_eq!(
                m.run.revision,
                r.revision + u64::from(!gate && !matches!(n, 33 | 34)),
                "{id}"
            );
            if gate {
                assert_eq!(
                    m.run.gate().unwrap().compare.revision,
                    r.gate().unwrap().compare.revision + u64::from(n < 25)
                );
                assert_eq!(m.run.phase, r.phase)
            }
            assert_eq!(m.run.phase, expected.phase, "{id}");
            assert_eq!(
                m.effects.len(),
                row["permitted_effects"].as_array().unwrap().len()
            );
            let events = row["emitted_events"].as_array().unwrap();
            assert_eq!(events.len(), usize::from(m.event.is_some()), "{id}");
            let clause = table["guards"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["clause"] == guard)
                .unwrap();
            let evidence = clause["evidence"].as_array().unwrap();
            let expected_evidence = evidence
                .iter()
                .map(|entry| {
                    let name = tail(&entry["fact"]);
                    (
                        name.to_owned(),
                        Proof {
                            authority: tail(&entry["authority"]).into(),
                            reference: c.facts[name].reference.clone(),
                        },
                    )
                })
                .collect::<BTreeMap<_, _>>();
            assert_eq!(json!(m.evidence), json!(expected_evidence), "{id}");
            if let Some(e) = m.event {
                let output = tail(&events[0]);
                assert_eq!(
                    e.payload,
                    oracle::event(output, n, &expected, &c, &expected_evidence),
                    "{id}"
                );
                assert_eq!(e.id, "evt_local");
                assert_eq!(e.actor.kind, c.actor);
                assert_eq!(e.actor.id, c.principal);
                assert!(
                    e.actor.ack_token.is_none() && e.extra.is_empty() && e.actor.extra.is_empty()
                );
                assert_eq!(e.prev_hash, GENESIS_HASH);
                assert_eq!(e.ts, if output == "E507" { DEADLINE } else { BEFORE });
                assert_eq!(e.payload["event_kind"], tail(&events[0]));
                assert_eq!(e.payload["payload"]["occurred_at"], e.ts);
                assert_eq!(e.hash, e.expected_hash());
                assert_eq!(e.payload["producer_identity"]["issued_id"], c.principal);
                let schema = std::fs::read_to_string(
                    Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join(format!("../spec/events/{}.md", tail(&events[0]))),
                )
                .unwrap();
                let title = schema
                    .lines()
                    .find_map(|s| s.strip_prefix("title: "))
                    .unwrap();
                assert_eq!(e.kind, title.trim_matches('"'), "{id}");
                let schema: Value = serde_json::from_str(
                    schema
                        .split("```json")
                        .nth(1)
                        .unwrap()
                        .split("```")
                        .next()
                        .unwrap(),
                )
                .unwrap();
                let payload = e.payload["payload"].as_object().unwrap();
                assert_eq!(
                    payload.len(),
                    schema["required"].as_array().unwrap().len(),
                    "{id}"
                );
                for (key, value) in payload {
                    assert!(
                        match schema["properties"][key]["type"].as_str().unwrap() {
                            "string" => value.is_string(),
                            "object" => value.as_object().is_some_and(|v| !v.is_empty()),
                            "array" => value.is_array(),
                            _ => false,
                        },
                        "{id} {key}"
                    )
                }
            }
            assert_eq!(binding.facts.len(), evidence.len());
            assert_eq!(m.evidence.len(), evidence.len());
            for entry in evidence {
                let fact = tail(&entry["fact"]);
                assert_eq!(m.evidence[fact].reference, c.facts[fact].reference);
                if fact.starts_with('E') {
                    let mut unrelated = c.clone();
                    unrelated.facts.get_mut(fact).unwrap().reference = "different".into();
                    assert_eq!(
                        apply(&unrelated).unwrap_err().code,
                        ErrorCode::EvidenceUnknown
                    );
                }
                for cause in ["missing", "wrong_owner"] {
                    let mut bad = c.clone();
                    if cause == "missing" {
                        bad.facts.remove(fact);
                    } else {
                        bad.facts.get_mut(fact).unwrap().authority = "other".into()
                    }
                    let failure = apply(&bad).expect_err(id);
                    assert_eq!(failure.code, ErrorCode::EvidenceUnknown, "{id}");
                    let gap = json!({"clause":guard,"fact":fact,"authority":tail(&entry["authority"]),"cause":cause,"on_unknown":clause["on_unknown"]});
                    let gaps = failure.details["gaps"].as_array().unwrap();
                    assert!(gaps.contains(&gap), "{id}: {gaps:?}");
                    for reported in gaps {
                        let clause = table["guards"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .find(|cl| cl["clause"] == reported["clause"])
                            .unwrap();
                        assert!(clause["evidence"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|e| e == entry));
                        assert_eq!(reported["cause"], cause);
                        assert_eq!(reported["fact"], fact);
                        assert_eq!(reported["authority"], tail(&entry["authority"]));
                        assert_eq!(reported["on_unknown"], clause["on_unknown"]);
                    }
                }
            }
            let mut wrong = c;
            wrong.role = "unrelated".into();
            assert!(apply(&wrong).is_err(), "{id}");
        }
        assert_eq!(seen.len(), count);
        if gate {
            for n in 1..=26 {
                let retained = !matches!(n, 22 | 24);
                assert_eq!(seen.contains(format!("M72-B{n:02}").as_str()), retained);
                assert_eq!(Binding::gate(n).is_ok(), retained);
            }
        }
    }
}

#[trace("FR-026-AC-1")]
#[test]
fn selection_reports_all_competitors_and_unknown_precedes_a_positive() {
    let pin = parse_definition(definition()).unwrap();
    let mut c = cut(
        request(Command::Advance {
            to: "publish".into(),
        }),
        &pin,
        "run_owner",
    );
    let a = Binding::run(10).unwrap();
    let b = Binding::run(15).unwrap();
    let applicable = [(a, true), (b, true)];
    let classify =
        |cut: &Cut| selection::select(cut, &applicable, Eligibility::Open(None)).unwrap_err();
    assert_eq!(
        classify(&c).details["divergence"],
        json!(["M71-B10", "M71-B15"])
    );
    assert_eq!(
        selection::select(&c, &[(a, false)], Eligibility::Open(None))
            .unwrap_err()
            .details["selection"],
        "blocked"
    );
    let wait = Wait {
        event: "event".into(),
        owner: "owner".into(),
        case: "case".into(),
        generation: 1,
    };
    for (eligibility, name) in [
        (Eligibility::Terminal, "terminal"),
        (Eligibility::Open(Some(&wait)), "waiting"),
        (Eligibility::Open(None), "no_applicable_transition"),
    ] {
        assert_eq!(
            selection::select(&c, &[], eligibility).unwrap_err().details["selection"],
            name
        )
    }
    assert_eq!(
        selection::select(&c, &[], Eligibility::Unknown)
            .unwrap_err()
            .code,
        ErrorCode::EvidenceUnknown
    );
    c.facts.remove("M72-GateBinding");
    assert_eq!(classify(&c).details["gaps"][0]["fact"], "M72-GateBinding");
    c.contracts.remove("M71");
    assert_eq!(classify(&c).details["fact"], selection::CONTRACT);
    c.contracts
        .insert("M71".into(), (selection::CONTRACT.into(), "main".into()));
    assert_eq!(classify(&c).details["fact"], selection::CONTRACT);
}

#[derive(Clone, Default)]
pub(crate) struct Lab(Arc<Mutex<BTreeMap<String, (Cut, String)>>>);
struct Guard<'a> {
    map: MutexGuard<'a, BTreeMap<String, (Cut, String)>>,
    key: String,
}
impl Fence for Guard<'_> {
    fn cut(&self) -> &Cut {
        &self.map[&self.key].0
    }
    fn now(&self) -> Result<String> {
        Ok(self.map[&self.key].1.clone())
    }
}
impl Authority for Lab {
    fn acquire(&self, run: &str, key: &str) -> Result<Box<dyn Fence + '_>> {
        let map = self.0.lock().unwrap();
        if map.get(key).is_none_or(|(c, _)| c.original.run != run) {
            return Err(unknown("fence"));
        }
        Ok(Box::new(Guard {
            map,
            key: key.into(),
        }))
    }
}
impl M12AssignmentReadback for Lab {
    fn acquire_current_assignment<'a>(
        &'a self,
        run: &str,
        key: &str,
        admitted: &Assignment,
    ) -> Option<Box<dyn Fence + 'a>> {
        let fence = self.acquire(run, key).ok()?;
        let cut = fence.cut();
        if cut.assignment.as_ref() != Some(admitted)
            || cut.current_assignment.as_ref() != Some(admitted)
            || !matches!(
                cut.consumer.as_ref(),
                Some(Consumer::Board(current)) if current == admitted
            )
            || cut.original.command != Command::Read
            || !cut.read
            || cut.read_token
        {
            return None;
        }
        Some(fence)
    }
}
impl<Q> M70AssuranceEnrollment<Q> for Lab {
    fn acquire_current_enrollment<'a>(
        &'a self,
        request: &Request,
        admission: &M71OriginalReceipt,
        gate: &Proof,
        _query: &Q,
    ) -> Option<Box<dyn Fence + 'a>> {
        if admission.subject_id != request.run
            || admission.event_kind != "E284"
            || gate.authority != "ix-flow"
            || gate.reference.trim().is_empty()
        {
            return None;
        }
        let fence = self.acquire(&request.run, &request.key).ok()?;
        let cut = fence.cut();
        (cut.original == *request
            && cut.read
            && !cut.read_token
            && cut.invocation == admission.correlation_id
            && cut.definition_hash == admission.definition_hash
            && matches!(cut.consumer.as_ref(), Some(Consumer::Assurance)))
        .then_some(fence)
    }
}

struct QueryCheckingM70<'a, Q> {
    lab: &'a Lab,
    expected: &'a Q,
    seen: &'a std::cell::Cell<bool>,
}

impl<Q: PartialEq> M70AssuranceEnrollment<Q> for QueryCheckingM70<'_, Q> {
    fn acquire_current_enrollment<'a>(
        &'a self,
        request: &Request,
        admission: &M71OriginalReceipt,
        gate: &Proof,
        query: &Q,
    ) -> Option<Box<dyn Fence + 'a>> {
        if query != self.expected {
            return None;
        }
        self.seen.set(true);
        M70AssuranceEnrollment::<Q>::acquire_current_enrollment(
            self.lab, request, admission, gate, query,
        )
    }
}

struct UnavailableM70AssuranceEnrollment;

impl<Q> M70AssuranceEnrollment<Q> for UnavailableM70AssuranceEnrollment {
    fn acquire_current_enrollment<'a>(
        &'a self,
        _request: &Request,
        _admission: &M71OriginalReceipt,
        _gate: &Proof,
        _query: &Q,
    ) -> Option<Box<dyn Fence + 'a>> {
        None
    }
}

struct MutateDuringM70Enrollment {
    lab: Lab,
    root: std::path::PathBuf,
    pending: Mutex<Option<Cut>>,
    after_mutation: Arc<Mutex<Option<Vec<u8>>>>,
}

impl<Q> M70AssuranceEnrollment<Q> for MutateDuringM70Enrollment {
    fn acquire_current_enrollment<'a>(
        &'a self,
        request: &Request,
        admission: &M71OriginalReceipt,
        gate: &Proof,
        query: &Q,
    ) -> Option<Box<dyn Fence + 'a>> {
        if let Some(cut) = self.pending.lock().unwrap().take() {
            let command = cut.original.clone();
            self.lab.register(cut, BEFORE);
            execute(&Store::new(self.root.clone()), &self.lab, &command, None).ok()?;
            *self.after_mutation.lock().unwrap() =
                std::fs::read(self.root.join("governed.json")).ok();
        }
        M70AssuranceEnrollment::<Q>::acquire_current_enrollment(
            &self.lab, request, admission, gate, query,
        )
    }
}

struct UnavailableM12AssignmentReadback;

impl M12AssignmentReadback for UnavailableM12AssignmentReadback {
    fn acquire_current_assignment<'a>(
        &'a self,
        _run: &str,
        _key: &str,
        _admitted: &Assignment,
    ) -> Option<Box<dyn Fence + 'a>> {
        None
    }
}
impl Lab {
    fn register(&self, c: Cut, now: &str) {
        self.0
            .lock()
            .unwrap()
            .insert(c.original.key.clone(), (c, now.into()));
    }
}
struct Scenario {
    dir: tempfile::TempDir,
    lab: Lab,
    pin: Pinned,
    sequence: u32,
    revision: u64,
    compare: Option<Compare>,
    records: BTreeMap<String, String>,
}
impl Scenario {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            lab: Lab::default(),
            pin: parse_definition(definition()).unwrap(),
            sequence: 0,
            revision: 0,
            compare: None,
            records: BTreeMap::new(),
        }
    }
    fn store(&self) -> Store {
        Store::new(self.dir.path().to_owned())
    }
    fn offer(&mut self, cmd: Command, role: &str) -> Cut {
        self.sequence += 1;
        let mut q = request(cmd);
        q.key = format!("request/{}", self.sequence);
        q.revision = self.revision;
        q.gate = self.compare.clone();
        let mut c = cut(q, &self.pin, role);
        c.root = self.dir.path().to_owned();
        for (name, id) in &self.records {
            if let Some(fact) = c.facts.get_mut(name) {
                fact.reference = id.clone()
            }
        }
        c
    }
    fn record(&mut self, response: &ledger::Reply) {
        if response.instance.0["binding"]
            .as_str()
            .is_some_and(|s| s.starts_with("M72-"))
        {
            if let Some(id) = response.instance.0["receipt"]["id"].as_str() {
                self.records.insert("M72-GateBinding".into(), id.into());
            }
        }
        for event in &response.events {
            self.records.insert(
                event.payload["event_kind"].as_str().unwrap().into(),
                event.id.clone(),
            );
        }
        self.revision = response.instance.0["stateVersion"].as_u64().unwrap();
        self.compare = serde_json::from_value(response.instance.0["gate"].clone()).unwrap();
    }
    fn step(&mut self, cmd: Command, role: &str) -> ledger::Reply {
        let c = self.offer(cmd, role);
        let q = c.original.clone();
        self.lab.register(
            c,
            if q.command == Command::Due {
                DEADLINE
            } else {
                BEFORE
            },
        );
        let result = execute(
            &self.store(),
            &self.lab,
            &q,
            (q.command == Command::Create).then_some(&self.pin),
        )
        .unwrap_or_else(|e| panic!("{q:?} {e:?}"));
        self.record(&result);
        result
    }
    fn start(&mut self) {
        let creation = self.step(Command::Create, "run_owner");
        assert_eq!(creation.events[0].payload["event_kind"], "E284");
        self.step(Command::Activate, "run_owner");
    }
    fn defer(&mut self) -> String {
        self.start();
        self.step(
            Command::Advance {
                to: "publish".into(),
            },
            "run_owner",
        );
        self.step(Command::Propose, "workflow_reader");
        self.step(Command::Evaluate, "workflow_reader");
        let reply = self.step(Command::Decide, "gate_owner");
        assert!(reply.deferred);
        reply.instance.0["openGates"][0]["token"]
            .as_str()
            .unwrap()
            .to_owned()
    }
}

#[trace("FR-026-AC-2", "FR-026-AC-3", "FR-026-AC-6")]
#[test]
fn one_durable_reservation_through_lost_reply_and_failed_directory_sync() {
    let mut s = Scenario::new();
    s.start();
    let c = s.offer(
        Command::Advance {
            to: "revise".into(),
        },
        "run_owner",
    );
    let q = c.original.clone();
    s.lab.register(c, BEFORE);
    let calls = std::cell::Cell::new(0);
    let sync = |_: &Path| {
        calls.set(calls.get() + 1);
        if calls.get() == 1 {
            Ok(())
        } else {
            Err(std::io::Error::other("directory unavailable"))
        }
    };
    let attempt = || ledger::transact(&s.store(), &s.lab, &q, None, &sync);
    assert!(attempt().is_err());
    let path = s.dir.path().join("governed.json");
    let visible = std::fs::read_to_string(&path).unwrap();
    assert_eq!(visible.matches("\"event_kind\":\"E505\"").count(), 1);
    assert!(attempt().is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), visible);
    let original = execute(&s.store(), &s.lab, &q, None).unwrap();
    assert!(original.events.is_empty());
    assert_eq!(original.instance.0["replay"], true);
    s.record(&original);
    s.step(Command::Propose, "workflow_reader");
    s.step(Command::Evaluate, "workflow_reader");
    let decision = s.step(Command::Decide, "gate_owner");
    assert_eq!(decision.events[0].payload["event_kind"], "E288");
    assert_eq!(decision.instance.0["phase"], "draft");
    s.step(Command::Recover, "run_owner");
    let result = s.step(Command::Commit, "run_owner");
    assert_eq!(result.events[0].payload["event_kind"], "E285");
    assert_eq!(result.instance.0["phase"], "revise");
    let before = std::fs::read(&path).unwrap();
    assert!(s
        .step(Command::Account, "workflow_reader")
        .events
        .is_empty());
    assert_eq!(before, std::fs::read(&path).unwrap());
    let mut truncated: Value = serde_json::from_slice(&before).unwrap();
    truncated["records"].as_array_mut().unwrap().pop();
    std::fs::write(&path, truncated.to_string()).unwrap();
    assert_eq!(
        execute(&s.store(), &s.lab, &q, None).unwrap_err().code,
        ErrorCode::EvidenceUnknown
    );
}

#[trace("FR-026-AC-3", "FR-026-AC-4", "FR-026-AC-5", "FR-026-AC-6")]
#[test]
fn original_outcomes_survive_held_and_unobserved_deferrals() {
    for held in [false, true] {
        for expiry in [false, true] {
            let mut s = Scenario::new();
            let token = s.defer();
            if held {
                s.step(Command::Observe, "gate_reader");
                s.step(
                    Command::Hold {
                        cause: "pause".into(),
                        condition: "ready".into(),
                    },
                    "invoking_controller",
                );
            }
            let hold = format!("request/{}", s.sequence);
            s.step(Command::Arm, "deadline_owner");
            let decision = if expiry {
                s.step(Command::Due, "deadline_owner")
            } else {
                s.step(
                    Command::Refuse {
                        token,
                        reason: "incomplete".into(),
                    },
                    "permitted_human",
                )
            };
            assert_eq!(
                decision.instance.0["lifecycle"],
                if held { "Held" } else { "Advancing" }
            );
            s.step(Command::Close, "deadline_owner");
            let ledger: Value =
                serde_json::from_slice(&std::fs::read(s.dir.path().join("governed.json")).unwrap())
                    .unwrap();
            let inputs = ledger["records"].as_array().unwrap();
            for name in ["M72-GateDeadlineArmed", "M72-GateDeadlineClosed"] {
                let record = inputs.iter().find(|r| r["input"]["kind"] == name).unwrap();
                assert_input(&record["input"], name);
            }
            if held {
                s.step(Command::Resume { hold }, "invoking_controller");
            }
            let recovered = s.step(Command::Recover, "run_owner");
            assert_eq!(recovered.instance.0["phase"], "draft");
            assert_eq!(recovered.instance.0["lifecycle"], "Active");
            assert!(recovered.events.is_empty());
            let new = s.step(
                Command::Advance {
                    to: "publish".into(),
                },
                "run_owner",
            );
            assert_eq!(new.instance.0["gate"]["generation"], 2);
        }
    }
}

#[trace("FR-026-AC-2", "FR-026-AC-6")]
#[test]
fn recovery_projects_the_original_nonterminal_commit_after_later_run_changes() {
    let mut s = Scenario::new();
    s.start();
    s.step(
        Command::Advance {
            to: "revise".into(),
        },
        "run_owner",
    );
    s.step(Command::Propose, "workflow_reader");
    s.step(Command::Evaluate, "workflow_reader");
    s.step(Command::Decide, "gate_owner");
    s.step(Command::Recover, "run_owner");
    let committed = s.step(Command::Commit, "run_owner");
    let committed_revision = committed.instance.0["stateVersion"].clone();
    let committed_phase = committed.instance.0["phase"].clone();
    assert_eq!(committed.instance.0["binding"], "M71-B15");

    let edited = s.step(
        Command::Add {
            kind: "note".into(),
            item: item("after-commit"),
        },
        "participant",
    );
    assert!(
        edited.instance.0["stateVersion"].as_u64().unwrap() > committed_revision.as_u64().unwrap()
    );

    let recovered = s.step(Command::Recover, "run_owner");
    assert_eq!(recovered.instance.0["binding"], "M71-B33");
    assert_eq!(recovered.instance.0["stateVersion"], committed_revision);
    assert_eq!(recovered.instance.0["phase"], committed_phase);
    assert_eq!(
        recovered.instance.0["records"]["phase"],
        committed.instance.0["records"]["phase"]
    );

    let ledger: Value =
        serde_json::from_slice(&std::fs::read(s.dir.path().join("governed.json")).unwrap())
            .unwrap();
    let current = ledger["records"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|record| record["run"].is_object())
        .unwrap();
    assert_eq!(
        current["run"]["revision"],
        edited.instance.0["stateVersion"]
    );
    assert_eq!(current["run"]["phase"], committed_phase);
    assert_eq!(
        current["run"]["items"]["note"]["after-commit"]["id"],
        "after-commit"
    );
}

#[trace("FR-026-AC-3", "FR-026-AC-5", "FR-026-AC-6", "FR-026-AC-7")]
#[test]
fn cancellation_fences_a_still_deferred_generation_and_refusals_replay() {
    let mut s = Scenario::new();
    let token = s.defer();
    s.step(Command::Observe, "gate_reader");
    let cancel = Command::Cancel {
        reason: "owner withdrew".into(),
    };
    let mut bad = s.offer(cancel.clone(), "invoking_controller");
    bad.capability = Some(Capability::Disabled("disabled/1".into()));
    let q = bad.original.clone();
    s.lab.register(bad.clone(), BEFORE);
    let first = execute(&s.store(), &s.lab, &q, None).unwrap_err();
    assert_eq!(first.code, ErrorCode::WorkflowControlUnsupported);
    assert_eq!(first.details.len(), 6);
    bad.capability = Some(Capability::Enabled {
        implementation: IMPLEMENTATION.into(),
        approval: "enabled".into(),
    });
    s.lab.register(bad, BEFORE);
    assert_eq!(
        execute(&s.store(), &s.lab, &q, None).unwrap_err().details,
        first.details
    );
    let stale = s.offer(
        Command::Approve {
            token: token.clone(),
        },
        "permitted_human",
    );
    let cancelled = s.step(cancel, "invoking_controller");
    assert_eq!(cancelled.events[0].payload["event_kind"], "E504");
    let current = s.offer(Command::Approve { token }, "permitted_human");
    for c in [stale, current] {
        s.lab.register(c.clone(), BEFORE);
        assert!(execute(&s.store(), &s.lab, &c.original, None).is_err());
    }
    let accounted = s.step(Command::Account, "workflow_reader");
    assert_eq!(accounted.instance.0["gateState"], "Superseded");
    assert!(accounted.events.is_empty());
}

#[trace("FR-026-AC-3", "FR-026-AC-4", "FR-026-AC-6", "FR-026-AC-7")]
#[test]
fn decision_authority_and_clock_are_sampled_under_the_final_fence() {
    let mut s = Scenario::new();
    let token = s.defer();
    let key = format!("request/{}", s.sequence);
    let (mut disclosure, _) = s.lab.0.lock().unwrap()[&key].clone();
    disclosure.read_token = false;
    s.lab.register(disclosure.clone(), BEFORE);
    assert!(execute(&s.store(), &s.lab, &disclosure.original, None).is_err());
    s.step(Command::Observe, "gate_reader");
    let c = s.offer(Command::Approve { token }, "permitted_human");
    let q = &c.original;
    assert!(execute(&s.store(), &s.lab, q, None).is_err());
    for change in 0..4 {
        let mut bad = s.offer(c.original.command.clone(), "permitted_human");
        let denied = bad.original.clone();
        match change {
            0 => bad.actor = ActorKind::Agent,
            1 => bad.human = None,
            2 => {
                bad.current_assignment = Some(Assignment {
                    role: ("role".into(), "1".into()),
                    task: ("task".into(), "1".into()),
                    case: ("task".into(), "case".into(), "1".into()),
                    assignment: ("assignment".into(), 2),
                })
            }
            _ => (),
        }
        s.lab
            .register(bad, if change == 3 { DEADLINE } else { BEFORE });
        assert!(execute(&s.store(), &s.lab, &denied, None).is_err());
    }
    s.lab.register(c.clone(), BEFORE);
    let locked = s.lab.acquire("demo", &q.key).unwrap();
    assert!(s.lab.0.try_lock().is_err());
    drop(locked);
    let decision = execute(&s.store(), &s.lab, q, None).unwrap();
    assert_eq!(decision.events[0].payload["event_kind"], "E287");
    s.record(&decision);
    assert!(execute(&s.store(), &s.lab, q, None)
        .unwrap()
        .events
        .is_empty());
    s.step(Command::Observe, "gate_reader");
    let phase = s.step(Command::Commit, "run_owner");
    assert_eq!(phase.instance.0["lifecycle"], "Completed");
    assert_eq!(phase.events[0].payload["event_kind"], "E285");
}

fn skill(root: &Path, data: &Value) {
    let dir = root.join("skill/workflows/review");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        root.join("skill/SKILL.md"),
        "---\nmetadata:\n  ix-flow-workflows: ./workflows\n---\n",
    )
    .unwrap();
    std::fs::write(dir.join("def.yaml"), data.to_string()).unwrap();
}

#[trace(
    "FR-026-AC-2",
    "FR-026-AC-3",
    "FR-026-AC-6",
    "FR-026-AC-7",
    "FR-026-AC-8"
)]
#[test]
fn native_commands_use_the_joint_compare_and_never_infer_presentation_or_actor() {
    let mut s = Scenario::new();
    skill(s.dir.path(), &definition());
    let command = |s: &Scenario, q: &Request, line: &[&str], enrolled: bool| {
        let mut argv: Vec<std::ffi::OsString> = line.iter().map(Into::into).collect();
        argv.extend(
            [
                "--json",
                "--state-dir",
                ".",
                "--request-key",
                &q.key,
                "--expected-revision",
                &q.revision.to_string(),
            ]
            .into_iter()
            .map(std::ffi::OsString::from),
        );
        if let Some(g) = &q.gate {
            argv.push("--gate-compare".into());
            argv.push(serde_json::to_string(g).unwrap().into())
        }
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = crate::cli::run_with_authority(
            argv,
            s.dir.path().to_owned(),
            None,
            &mut out,
            &mut err,
            enrolled.then(|| Box::new(s.lab.clone()) as Box<dyn Authority>),
        );
        let value: Value = serde_json::from_slice(&out)
            .unwrap_or_else(|_| panic!("code={code} {:?}", String::from_utf8_lossy(&err)));
        assert_eq!(
            code == 0,
            value["ok"] == true || value["state"] == "gate_deferred",
            "{value}"
        );
        value
    };
    let admission = s.offer(Command::Create, "run_owner");
    let q = admission.original.clone();
    s.lab.register(admission, BEFORE);
    let line = ["run", "--path", "skill", "--id", "demo"];
    assert_eq!(
        command(&s, &q, &line, false)["error"]["code"],
        "workflow_evidence_unknown"
    );
    assert!(!s.dir.path().join("governed.json").exists());
    let admitted = command(&s, &q, &line, true);
    assert_eq!(
        admitted["events"][0]["payload"]["event_kind"], "E284",
        "{admitted}"
    );
    let shadow = crate::instance::Instance(json!({"id":"demo","stateVersion":0}));
    assert!(s.store().create(&shadow).is_err());
    assert!(s
        .store()
        .append_and_save(Some(&json!("demo")), &[], shadow, Some(&json!(0)))
        .is_err());
    s.step(Command::Activate, "run_owner");
    let advance = s.offer(
        Command::Advance {
            to: "publish".into(),
        },
        "run_owner",
    );
    s.lab.register(advance.clone(), BEFORE);
    let reserved = command(&s, &advance.original, &["advance", "demo", "publish"], true);
    assert_eq!(reserved["data"]["binding"], "M71-B10", "{reserved}");
    s.revision = reserved["data"]["stateVersion"].as_u64().unwrap();
    s.compare = serde_json::from_value(reserved["data"]["gate"].clone()).unwrap();
    s.step(Command::Propose, "workflow_reader");
    s.step(Command::Evaluate, "workflow_reader");
    let deferred = s.step(Command::Decide, "gate_owner");
    let token = deferred.instance.0["openGates"][0]["token"]
        .as_str()
        .unwrap();
    s.step(Command::Observe, "gate_reader");
    let mut c = s.offer(
        Command::Approve {
            token: token.into(),
        },
        "permitted_human",
    );
    let q = c.original.clone();
    c.actor = ActorKind::Agent;
    s.lab.register(c.clone(), BEFORE);
    let args = ["ack", "demo", token, "--reviewer", "person"];
    assert_eq!(
        command(&s, &q, &args, true)["error"]["code"],
        "gate_token_invalid"
    );
    c.actor = ActorKind::Human;
    s.lab.register(c, BEFORE);
    assert_eq!(
        command(&s, &q, &args, true)["error"]["code"],
        "gate_token_invalid"
    );
    let fresh = s.offer(q.command.clone(), "permitted_human");
    let q = fresh.original.clone();
    s.lab.register(fresh, BEFORE);
    let approved = command(&s, &q, &args, true);
    assert_eq!(approved["events"][0]["payload"]["event_kind"], "E287");
    assert_eq!(approved["data"]["phase"], "draft");
    assert_eq!(approved["data"]["gateState"], "Acknowledged");
    assert!(!std::fs::read_to_string(s.dir.path().join("governed.json"))
        .unwrap()
        .contains("\"event_kind\":\"E506\""));
}

#[trace("FR-026-AC-2", "FR-026-AC-7", "FR-026-AC-8")]
#[test]
fn unenrolled_scripts_and_shadowing_cannot_supply_a_governed_verdict() {
    use std::rc::Rc;
    struct Counter(std::cell::Cell<u32>);
    impl crate::js::Peer for Counter {
        fn call(&self, _: &str, _: Value) -> Result<Value> {
            self.0.set(self.0.get() + 1);
            Err(blocked())
        }
    }
    let mut s = Scenario::new();
    let mut d = definition();
    d["transitions"][0]["invariants"] = json!(["checks"]);
    d["governance"]["edges"]["draft->publish"]["evaluators"] = json!({"checks":"provider/1"});
    s.pin = parse_definition(d.clone()).unwrap();
    skill(s.dir.path(), &d);
    let scripts = s.dir.path().join("skill/scripts");
    std::fs::create_dir(&scripts).unwrap();
    std::fs::write(scripts.join("invariants.js"), "unqualified").unwrap();
    let counter = Rc::new(Counter(std::cell::Cell::new(0)));
    let runner = || {
        crate::runner::Runner::new(s.dir.path().into(), Path::new("."))
            .with_peer(counter.clone(), vec!["checks".into()])
    };
    let create = crate::runner::CreateInput {
        id: Some("demo".into()),
        skill_path: Some("skill".into()),
        ..Default::default()
    };
    assert_eq!(
        runner().create(&create).error().unwrap().code,
        ErrorCode::EvidenceUnknown
    );
    s.start();
    let mut c = s.offer(
        Command::Advance {
            to: "publish".into(),
        },
        "run_owner",
    );
    c.verdicts.insert(
        "checks".into(),
        Verdict {
            evaluator: "provider/2".into(),
            input: digest(&json!([
                "demo",
                1,
                s.pin.content_hash,
                "draft",
                "publish",
                c.original.key,
                "checks",
                {},
                [],
                {}
            ]))
            .unwrap(),
            passed: true,
            receipt: "mismatched".into(),
        },
    );
    let q = c.original.clone();
    s.lab.register(c.clone(), BEFORE);
    let run = crate::runner::Runner::new(s.dir.path().into(), Path::new("."))
        .with_peer(counter.clone(), vec!["checks".into()])
        .with_request(q.key, q.revision, q.gate)
        .with_authority(Box::new(s.lab.clone()));
    assert_eq!(
        run.advance("demo", "publish").error().unwrap().code,
        ErrorCode::EvidenceUnknown
    );
    assert_eq!(counter.0.get(), 0);
    assert!(!std::fs::read_to_string(s.dir.path().join("governed.json"))
        .unwrap()
        .contains("\"event_kind\":\"E505\""));
    c.verdicts.get_mut("checks").unwrap().evaluator = "provider/1".into();
    c.facts.insert(
        "evaluator/checks".into(),
        Proof {
            authority: "provider/1".into(),
            reference: "mismatched".into(),
        },
    );
    s.lab.register(c, BEFORE);
    assert!(run.advance("demo", "publish").ok());
    assert_eq!(counter.0.get(), 0);
}

#[trace("FR-026-AC-3", "FR-026-AC-4", "FR-026-AC-6")]
#[test]
fn two_decisions_at_same_revision_commit_once() {
    let mut s = Scenario::new();
    let token = s.defer();
    let binding = Arc::new(std::sync::Barrier::new(2));
    let contenders = [
        Command::Approve {
            token: token.clone(),
        },
        Command::Refuse {
            token,
            reason: "details".into(),
        },
    ];
    let handles: Vec<_> = contenders
        .into_iter()
        .map(|cmd| {
            let c = s.offer(cmd, "permitted_human");
            let q = c.original.clone();
            s.lab.register(c, BEFORE);
            let store = s.store();
            let lab = s.lab.clone();
            let barrier = binding.clone();
            std::thread::spawn(move || {
                barrier.wait();
                execute(&store, &lab, &q, None)
            })
        })
        .collect();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert_eq!(
        results.iter().find_map(|x| x.as_ref().err()).unwrap().code,
        ErrorCode::StateVersionMismatch
    );
    assert_eq!(
        std::fs::read_to_string(s.dir.path().join("governed.json"))
            .unwrap()
            .matches("\"event_kind\":\"E287\"")
            .count(),
        1
    )
}
#[trace("FR-026-AC-5", "FR-026-AC-6")]
#[test]
fn controls_follow_the_authority_key_capability_version_and_custody_order() {
    use ErrorCode::*;
    let mut s = Scenario::new();
    s.defer();
    s.step(Command::Observe, "gate_reader");
    let command = Command::Cancel {
        reason: "withdraw".into(),
    };
    let mut first = None;
    for (code, extra) in [
        (WorkflowControlDenied, None),
        (WorkflowControlAuthorityUnverified, None),
        (WorkflowControlUnsupported, Some("capability_evidence")),
        (WorkflowControlCapabilityUnverified, None),
        (StateVersionMismatch, Some("current_revision")),
        (WorkflowControlInapplicable, Some("current_revision")),
        (WorkflowControlCustodyPending, Some("pending_reservation")),
        (WorkflowControlKeyConflict, None),
    ] {
        let mut c = s.offer(command.clone(), "invoking_controller");
        match code {
            WorkflowControlDenied => {
                c.permitted = Some(false);
                c.capability = None;
            }
            WorkflowControlAuthorityUnverified => {
                c.permitted = None;
                c.capability = None;
            }
            WorkflowControlUnsupported => {
                c.capability = Some(Capability::Disabled("disabled".into()));
                c.original.revision = 0;
                first = Some(c.original.key.clone());
            }
            WorkflowControlCapabilityUnverified => {
                c.capability = None;
                c.original.revision = 0;
            }
            StateVersionMismatch => c.original.revision = 0,
            WorkflowControlInapplicable => {
                c.original.command = Command::Resume {
                    hold: "absent".into(),
                }
            }
            WorkflowControlCustodyPending => c.custody = None,
            WorkflowControlKeyConflict => {
                c.original.key = first.clone().unwrap();
                c.capability = None;
            }
            _ => unreachable!(),
        }
        let q = c.original.clone();
        s.lab.register(c.clone(), BEFORE);
        let e = execute(&s.store(), &s.lab, &q, None).unwrap_err();
        assert_eq!(e.code, code);
        let mut expected = BTreeSet::from([
            "code",
            "operation",
            "run",
            "request_key",
            "expected_revision",
        ]);
        if let Some(name) = extra {
            expected.insert(name);
        }
        if code == WorkflowControlCustodyPending {
            expected.insert("current_revision");
            assert_eq!(e.details["pending_reservation"]["id"], s.records["E505"]);
        }
        assert_eq!(
            e.details
                .keys()
                .map(String::as_str)
                .collect::<BTreeSet<_>>(),
            expected
        );
        assert_eq!(e.details["code"], code.as_str());
        if matches!(
            code,
            WorkflowControlDenied | WorkflowControlAuthorityUnverified
        ) {
            c.permitted = Some(true);
            s.lab.register(c, BEFORE);
            assert_eq!(
                execute(&s.store(), &s.lab, &q, None).unwrap_err().details,
                e.details
            );
        }
    }
    let read = s.step(Command::Read, "run_owner");
    assert_eq!(read.instance.0["stateVersion"], 3);
    assert_eq!(read.instance.0["lifecycle"], "AwaitingGate");
    assert!(read.events.is_empty());
}

#[trace("FR-026-AC-2", "FR-026-AC-3", "FR-026-AC-6", "FR-026-AC-7")]
#[test]
fn neighboring_machines_only_read_bound_receipts() {
    let mut s = Scenario::new();
    let token = s.defer();
    let before = std::fs::read(s.dir.path().join("governed.json")).unwrap();
    for consumer in [
        Consumer::Duty("duty".into(), "Board/intent".into()),
        Consumer::Assurance,
        Consumer::Qualification,
    ] {
        let mut c = s.offer(Command::Read, "observer");
        c.read_token = false;
        c.consumer = Some(consumer.clone());
        let q = c.original.clone();
        s.lab.register(c, BEFORE);
        let response = execute(&s.store(), &s.lab, &q, None).unwrap();
        assert_eq!(
            response.instance.0["records"]["deferred"],
            s.records["E286"]
        );
        assert!(!response.instance.0.to_string().contains(&token));
        assert!(response.events.is_empty());
        let mut c = s.offer(
            Command::Approve {
                token: token.clone(),
            },
            "permitted_human",
        );
        c.consumer = Some(consumer);
        c.read_token = false;
        let q = c.original.clone();
        s.lab.register(c, BEFORE);
        assert!(execute(&s.store(), &s.lab, &q, None).is_err());
    }
    assert_eq!(
        before,
        std::fs::read(s.dir.path().join("governed.json")).unwrap()
    );
    let mut s = Scenario::new();
    let assignment = Assignment {
        role: ("reviewer".into(), "v1".into()),
        task: ("task".into(), "v1".into()),
        case: ("task".into(), "work".into(), "v3".into()),
        assignment: ("assigned".into(), 3),
    };
    let mut c = s.offer(Command::Create, "run_owner");
    c.assignment = Some(assignment.clone());
    c.current_assignment = c.assignment.clone();
    let q = c.original.clone();
    s.lab.register(c, BEFORE);
    let admitted = execute(&s.store(), &s.lab, &q, Some(&s.pin)).unwrap();
    assert_eq!(admitted.events[0].payload["assignment_epoch"]["value"], 3);
    for mismatch in 0..5 {
        let mut c = s.offer(Command::Read, "observer");
        let mut observer = assignment.clone();
        match mismatch {
            0 => observer.assignment.1 += 1,
            1 => observer.task.1 = "changed".into(),
            2 => observer.role.1 = "changed".into(),
            3 => observer.case.2 = "changed".into(),
            _ => (),
        }
        c.assignment = Some(assignment.clone());
        c.current_assignment = c.assignment.clone();
        c.read_token = false;
        c.consumer = Some(Consumer::Board(observer));
        let q = c.original.clone();
        s.lab.register(c, BEFORE);
        assert_eq!(execute(&s.store(), &s.lab, &q, None).is_ok(), mismatch == 4);
    }
}

#[trace("FR-026-AC-6", "FR-026-AC-7", "SWM-2134")]
#[test]
fn assurance_readback_resolves_the_persisted_gate_and_visits_under_its_cut() {
    let mut s = Scenario::new();
    let token = s.defer();
    let decision_key = format!("request/{}", s.sequence + 1);
    let decision = s.step(Command::Approve { token }, "permitted_human");
    assert_eq!(decision.events[0].payload["event_kind"], "E287");
    let original = Proof {
        authority: "ix-flow".into(),
        reference: decision.events[0].id.clone(),
    };
    let token_reference = decision.events[0].payload["payload"]["token"]["issued_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut read = s.offer(Command::Read, "observer");
    read.original.key = decision_key;
    read.original.gate = None;
    read.consumer = Some(Consumer::Assurance);
    read.read_token = false;
    read.presentation = Some((
        principal("person"),
        token_reference.clone(),
        vec!["approve".into()],
    ));
    let request = read.original.clone();
    let owner_read = read.clone();
    s.lab.register(read, BEFORE);
    {
        let owner = s.lab.acquire(&request.run, &request.key).unwrap();
        assert!(matches!(owner.cut().consumer, Some(Consumer::Assurance)));
        assert!(!owner.cut().read_token);
    }
    let runner = crate::runner::Runner::new(s.dir.path().to_owned(), Path::new("."))
        .with_authority(Box::new(s.lab.clone()));
    let mut visited = false;
    let wrong_gate = Proof {
        authority: "ix-flow".into(),
        reference: "evt_not_in_ledger".into(),
    };
    let query = (
        "event(25)",
        "plan-key",
        "scope",
        ["required-method"],
        original.reference.as_str(),
    );
    let ledger_path = s.dir.path().join("governed.json");
    let before = std::fs::read(&ledger_path).unwrap();
    for bad_original in [
        wrong_gate,
        Proof {
            authority: "ix-flow".into(),
            reference: String::new(),
        },
    ] {
        let rejected =
            runner.with_assurance_readback(&bad_original, &query, &s.lab, |_, _, _, _| {
                visited = true
            });
        assert!(rejected.is_err());
        assert!(!visited);
    }

    let mut wrong_run = owner_read.clone();
    wrong_run.original.run = "another-run".into();
    let mut wrong_key = owner_read.clone();
    wrong_key.original.key = "another-key".into();
    let mut wrong_consumer = owner_read.clone();
    wrong_consumer.consumer = None;
    let mut wrong_revision = owner_read.clone();
    wrong_revision.original.revision += 1;
    let mut token_read = owner_read.clone();
    token_read.read_token = true;
    for wrong_cut in [
        wrong_run,
        wrong_key,
        wrong_consumer,
        wrong_revision,
        token_read,
    ] {
        let authority = Lab::default();
        authority.register(wrong_cut, BEFORE);
        let wrong_runner = crate::runner::Runner::new(s.dir.path().to_owned(), Path::new("."))
            .with_authority(Box::new(authority.clone()));
        let rejected =
            wrong_runner.with_assurance_readback(&original, &query, &authority, |_, _, _, _| {
                visited = true
            });
        assert!(rejected.is_err());
        assert!(!visited);
    }
    let observed = runner
        .with_assurance_readback(&original, &query, &s.lab, |cut, reply, query, event| {
            assert!(matches!(cut.consumer, Consumer::Assurance));
            assert!(!cut.read_token);
            assert_eq!(cut.original, request);
            assert_eq!(cut.admission_request.run, "demo");
            assert_eq!(cut.admission_request.key, "request/1");
            assert!(matches!(cut.admission_request.command, Command::Create));
            assert_eq!(reply.instance.0["id"], "demo");
            assert_eq!(reply.instance.0["records"]["outcome"], original.reference);
            assert_eq!(event.id, original.reference);
            assert_eq!(event.event_kind, "E287");
            assert_eq!(event.admission.event_kind, "E284");
            assert_eq!(event.admission.subject_id, "demo");
            assert_eq!(event.admission.effect_intent_id, "Board/intent");
            assert_eq!(event.admission.definition_hash, s.pin.content_hash);
            assert_eq!(
                query,
                &(
                    "event(25)",
                    "plan-key",
                    "scope",
                    ["required-method"],
                    original.reference.as_str()
                )
            );
            assert!(!format!("{cut:?}{reply:?}{event:?}").contains(&token_reference));
            (
                reply.instance.0["stateVersion"].as_u64().unwrap(),
                event.admission.id.clone(),
            )
        })
        .unwrap();
    assert_eq!(observed.0, s.revision);
    let query_seen = std::cell::Cell::new(false);
    let m70 = QueryCheckingM70 {
        lab: &s.lab,
        expected: &query,
        seen: &query_seen,
    };
    let owner_observed = runner
        .with_assurance_readback(&original, &query, &m70, |cut, _, _, event| {
            assert!(matches!(cut.consumer, Consumer::Assurance));
            assert!(!cut.read_token);
            assert_eq!(event.id, original.reference);
            event.admission.id.clone()
        })
        .unwrap();
    assert!(query_seen.get());
    assert_eq!(owner_observed, observed.1);
    let mut missing_enrollment_visited = false;
    let missing_enrollment = runner.with_assurance_readback(
        &original,
        &query,
        &UnavailableM70AssuranceEnrollment,
        |_, _, _, _| missing_enrollment_visited = true,
    );
    assert!(missing_enrollment.is_err());
    assert!(!missing_enrollment_visited);
    assert_eq!(std::fs::read(ledger_path).unwrap(), before);
}

#[trace("FR-026-AC-6", "FR-026-AC-8")]
#[test]
fn production_m70_authority_reads_the_current_automatic_decision() {
    let mut s = Scenario::new();
    s.start();
    s.step(
        Command::Advance {
            to: "revise".into(),
        },
        "run_owner",
    );
    s.step(Command::Propose, "workflow_reader");
    s.step(Command::Evaluate, "workflow_reader");
    let decision = s.step(Command::Decide, "gate_owner");
    assert_eq!(decision.events[0].payload["event_kind"], "E288");
    let gate_key = format!("request/{}", s.sequence);
    let gate = Proof {
        authority: "ix-flow".into(),
        reference: decision.events[0].id.clone(),
    };
    let mut read = s.offer(Command::Read, "assurance_reader");
    read.original.key = gate_key;
    read.original.gate = None;
    read.consumer = Some(Consumer::Assurance);
    read.read_token = false;
    read.presentation = None;
    s.lab.register(read, BEFORE);
    let runner = crate::runner::Runner::new(s.dir.path().to_owned(), Path::new("."));
    let observed = runner
        .with_assurance_readback(&gate, &(), &s.lab, |cut, reply, _, event| {
            assert!(matches!(cut.consumer, Consumer::Assurance));
            assert!(!cut.read_token);
            assert_eq!(event.event_kind, "E288");
            assert_eq!(event.admission.event_kind, "E284");
            assert_eq!(reply.instance.0["records"]["outcome"], gate.reference);
            event.id.clone()
        })
        .unwrap();
    assert_eq!(observed, gate.reference);
}

#[trace("FR-026-AC-6", "FR-026-AC-8")]
#[test]
fn production_m70_authority_refuses_missing_owner_and_revision_change() {
    let mut s = Scenario::new();
    s.start();
    s.step(
        Command::Advance {
            to: "revise".into(),
        },
        "run_owner",
    );
    s.step(Command::Propose, "workflow_reader");
    s.step(Command::Evaluate, "workflow_reader");
    let decision = s.step(Command::Decide, "gate_owner");
    let gate = Proof {
        authority: "ix-flow".into(),
        reference: decision.events[0].id.clone(),
    };
    let gate_key = format!("request/{}", s.sequence);
    let mut read = s.offer(Command::Read, "assurance_reader");
    read.original.key = gate_key;
    read.original.gate = None;
    read.consumer = Some(Consumer::Assurance);
    read.read_token = false;
    read.presentation = None;
    let request = read.original.clone();
    let owner_read = read.clone();
    s.lab.register(read, BEFORE);
    let runner = crate::runner::Runner::new(s.dir.path().to_owned(), Path::new("."));
    let before = std::fs::read(s.dir.path().join("governed.json")).unwrap();

    let mut visited = false;
    let missing = runner.with_assurance_readback(
        &gate,
        &(),
        &UnavailableM70AssuranceEnrollment,
        |_, _, _, _| visited = true,
    );
    assert!(missing.is_err());
    assert!(!visited);
    assert_eq!(
        std::fs::read(s.dir.path().join("governed.json")).unwrap(),
        before
    );

    for invalid in [
        {
            let mut cut = owner_read.clone();
            cut.permitted = None;
            cut
        },
        {
            let mut cut = owner_read.clone();
            cut.current_assignment = Some(Assignment {
                role: ("reviewer".into(), "v1".into()),
                task: ("task".into(), "v1".into()),
                case: ("task".into(), "case-1".into(), "revision-1".into()),
                assignment: ("assigned".into(), 1),
            });
            cut
        },
    ] {
        let owner = Lab::default();
        owner.register(invalid, BEFORE);
        let refused =
            runner.with_assurance_readback(&gate, &(), &owner, |_, _, _, _| visited = true);
        assert!(refused.is_err());
        assert!(!visited);
        assert_eq!(
            std::fs::read(s.dir.path().join("governed.json")).unwrap(),
            before
        );
    }

    let mut changed = s.offer(Command::Recover, "run_owner");
    changed.original.revision = request.revision;
    let authority = MutateDuringM70Enrollment {
        lab: s.lab.clone(),
        root: s.dir.path().to_owned(),
        pending: Mutex::new(Some(changed)),
        after_mutation: Arc::new(Mutex::new(None)),
    };
    let refused =
        runner.with_assurance_readback(&gate, &(), &authority, |_, _, _, _| visited = true);
    assert!(refused.is_err());
    assert!(!visited);
    let after_mutation = authority.after_mutation.lock().unwrap().clone().unwrap();
    assert_ne!(after_mutation, before);
    assert_eq!(
        std::fs::read(s.dir.path().join("governed.json")).unwrap(),
        after_mutation
    );
}

#[trace("FR-026-AC-6", "FR-026-AC-8")]
#[test]
fn m71_original_readback_returns_the_exact_admission_under_board_fence() {
    let mut s = Scenario::new();
    let assignment = Assignment {
        role: ("reviewer".into(), "v1".into()),
        task: ("task".into(), "v1".into()),
        case: ("task".into(), "case-1".into(), "v3".into()),
        assignment: ("assigned".into(), 7),
    };
    let mut admission = s.offer(Command::Create, "run_owner");
    admission.assignment = Some(assignment.clone());
    admission.current_assignment = Some(assignment.clone());
    let admission_request = admission.original.clone();
    s.lab.register(admission, BEFORE);
    let admitted = execute(&s.store(), &s.lab, &admission_request, Some(&s.pin)).unwrap();
    let original = qualified_proof(&admitted.events[0].id);
    let event = admitted.events[0].clone();

    let mut read = s.offer(Command::Read, "board_reader");
    read.original.key = admission_request.key.clone();
    read.assignment = Some(assignment.clone());
    read.current_assignment = Some(assignment.clone());
    read.consumer = Some(Consumer::Board(assignment.clone()));
    read.read_token = false;
    read.presentation = None;
    let request = read.original.clone();
    let owner_read = read.clone();
    s.lab.register(read, BEFORE);
    let runner = crate::runner::Runner::new(s.dir.path().to_owned(), Path::new("."))
        .with_authority(Box::new(s.lab.clone()));
    let ledger_path = s.dir.path().join("governed.json");
    let before = std::fs::read(&ledger_path).unwrap();

    let wrong_proof = Proof {
        authority: "Board".into(),
        reference: original.reference.clone(),
    };
    let mut visited = false;
    assert!(runner
        .with_m71_original_readback(&wrong_proof, &(), |_, _, _| visited = true)
        .is_err());
    assert!(!visited);

    let mut token_read = owner_read.clone();
    token_read.read_token = true;
    let mut missing_grant = owner_read.clone();
    missing_grant.authorization.reference.clear();
    let mut wrong_cause = owner_read.clone();
    wrong_cause.cause.reference = request.key.clone();
    for bad_cut in [token_read, missing_grant, wrong_cause] {
        let authority = Lab::default();
        authority.register(bad_cut, BEFORE);
        let refused = crate::runner::Runner::new(s.dir.path().to_owned(), Path::new("."))
            .with_authority(Box::new(authority))
            .with_m71_original_readback(&original, &(), |_, _, _| visited = true);
        assert!(refused.is_err());
        assert!(!visited);
    }

    let receipt = runner
        .with_m71_original_readback(&original, &(), |cut, receipt, query| {
            assert!(s.lab.0.try_lock().is_err());
            assert_eq!(cut.original, request);
            assert_eq!(cut.admission_request, admission_request);
            assert_eq!(cut.invocation, "Board/intent");
            assert_eq!(cut.definition_hash, s.pin.content_hash);
            assert_eq!(cut.assignment, assignment);
            assert!(matches!(cut.consumer, Consumer::Board(_)));
            assert!(cut.read);
            assert!(!cut.read_token);
            assert_eq!(query, &());
            assert_eq!(receipt.id, event.id);
            assert_eq!(receipt.issuer, "ix-flow");
            assert_eq!(receipt.event_kind, "E284");
            assert_eq!(receipt.schema_version, "1");
            assert_eq!(receipt.subject_id, "demo");
            assert_eq!(receipt.subject_revision, 0);
            assert_eq!(receipt.case_revision.as_deref(), Some("v3"));
            assert_eq!(receipt.assignment_epoch, Some(7));
            assert_eq!(receipt.effect_intent_kind, "effect_intent");
            assert_eq!(receipt.effect_intent_issuer, "Board");
            assert_eq!(receipt.effect_intent_id, "Board/intent");
            assert_eq!(receipt.correlation_id, "Board/intent");
            assert_eq!(receipt.definition_hash, s.pin.content_hash);
            assert_eq!(receipt.hash, event.hash);
            assert_eq!(
                receipt.canonical_bytes,
                crate::json::canonical(&event.payload).into_bytes()
            );
            receipt.clone()
        })
        .unwrap();
    let replay = runner
        .with_m71_original_readback(&original, &(), |_, receipt, _| receipt.clone())
        .unwrap();
    assert_eq!(receipt, replay);
    assert_eq!(std::fs::read(ledger_path).unwrap(), before);

    let mut wrong_consumer = s.offer(Command::Read, "board_reader");
    wrong_consumer.original.key = admission_request.key;
    wrong_consumer.assignment = Some(assignment.clone());
    wrong_consumer.current_assignment = Some(assignment);
    wrong_consumer.consumer = None;
    wrong_consumer.read_token = false;
    wrong_consumer.presentation = None;
    let authority = Lab::default();
    authority.register(wrong_consumer, BEFORE);
    let refused = crate::runner::Runner::new(s.dir.path().to_owned(), Path::new("."))
        .with_authority(Box::new(authority))
        .with_m71_original_readback(&original, &(), |_, _, _| visited = true);
    assert!(refused.is_err());
    assert!(!visited);

    let missing_root = s.dir.path().join("missing-read-root");
    let missing =
        crate::runner::Runner::new(s.dir.path().to_owned(), Path::new("missing-read-root"))
            .with_authority(Box::new(s.lab.clone()))
            .with_m71_original_readback(&original, &(), |_, _, _| visited = true);
    assert!(missing.is_err());
    assert!(!visited);
    assert!(!missing_root.exists());
}

#[trace("FR-026-AC-6", "FR-026-AC-7", "FR-026-AC-8")]
#[test]
fn production_runner_composes_m12_assignment_readback_for_m71_originals() {
    let mut s = Scenario::new();
    let assignment = Assignment {
        role: ("reviewer".into(), "v1".into()),
        task: ("implementation".into(), "v1".into()),
        case: ("incident".into(), "case-1".into(), "v3".into()),
        assignment: ("assigned".into(), 7),
    };
    let mut admission = s.offer(Command::Create, "run_owner");
    admission.assignment = Some(assignment.clone());
    admission.current_assignment = Some(assignment.clone());
    admission.principal = "creator".into();
    let admission_request = admission.original.clone();
    s.lab.register(admission, BEFORE);
    let admitted = execute(&s.store(), &s.lab, &admission_request, Some(&s.pin)).unwrap();
    let proof = qualified_proof(&admitted.events[0].id);

    let mut owner_read = s.offer(Command::Read, "board_reader");
    owner_read.original.key = admission_request.key.clone();
    owner_read.assignment = Some(assignment.clone());
    owner_read.current_assignment = Some(assignment.clone());
    owner_read.consumer = Some(Consumer::Board(assignment.clone()));
    owner_read.read_token = false;
    owner_read.presentation = None;
    owner_read.principal = "current-reader".into();
    s.lab.register(owner_read, BEFORE);
    let before = std::fs::read(s.dir.path().join("governed.json")).unwrap();

    let runner = crate::runner::Runner::new(s.dir.path().to_owned(), s.dir.path())
        .with_m12_assignment_readback(Box::new(s.lab.clone()));
    let (cut, receipt) = runner
        .with_m71_original_readback(&proof, &(), |cut, receipt, _| {
            assert!(s.lab.0.try_lock().is_err());
            (cut.clone(), receipt.clone())
        })
        .unwrap();
    assert!(matches!(
        cut.consumer,
        Consumer::Board(ref current) if current == &assignment
    ));
    assert_eq!(cut.assignment, assignment);
    assert_eq!(cut.principal, "current-reader");
    assert!(!cut.read_token);
    assert_eq!(receipt.id, admitted.events[0].id);
    assert_eq!(
        std::fs::read(s.dir.path().join("governed.json")).unwrap(),
        before
    );
    assert!(s.lab.0.try_lock().is_ok());
}

#[trace("FR-026-AC-6", "FR-026-AC-7", "FR-026-AC-8")]
#[test]
fn production_runner_refuses_when_board_m12_assignment_readback_is_unavailable() {
    let mut s = Scenario::new();
    let assignment = Assignment {
        role: ("reviewer".into(), "v1".into()),
        task: ("task".into(), "v1".into()),
        case: ("task".into(), "case-1".into(), "v3".into()),
        assignment: ("assigned".into(), 7),
    };
    let mut admission = s.offer(Command::Create, "run_owner");
    admission.assignment = Some(assignment.clone());
    admission.current_assignment = Some(assignment);
    let admission_request = admission.original.clone();
    s.lab.register(admission, BEFORE);
    let admitted = execute(&s.store(), &s.lab, &admission_request, Some(&s.pin)).unwrap();
    let proof = qualified_proof(&admitted.events[0].id);

    let runner = crate::runner::Runner::new(s.dir.path().to_owned(), s.dir.path())
        .with_m12_assignment_readback(Box::new(UnavailableM12AssignmentReadback));
    let refused = runner
        .with_m71_original_readback(&proof, &(), |_, _, _| ())
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::EvidenceUnknown);
}

#[trace("FR-026-AC-6", "FR-026-AC-7", "FR-026-AC-8")]
#[test]
fn production_runner_refuses_a_changed_board_m12_assignment() {
    let mut s = Scenario::new();
    let assignment = Assignment {
        role: ("reviewer".into(), "v1".into()),
        task: ("task".into(), "v1".into()),
        case: ("task".into(), "case-1".into(), "v3".into()),
        assignment: ("assigned".into(), 7),
    };
    let mut admission = s.offer(Command::Create, "run_owner");
    admission.assignment = Some(assignment.clone());
    admission.current_assignment = Some(assignment.clone());
    let admission_request = admission.original.clone();
    s.lab.register(admission, BEFORE);
    let admitted = execute(&s.store(), &s.lab, &admission_request, Some(&s.pin)).unwrap();
    let proof = qualified_proof(&admitted.events[0].id);
    let mut changed = assignment;
    changed.assignment.1 += 1;
    let mut owner_read = s.offer(Command::Read, "board_reader");
    owner_read.original.key = admission_request.key.clone();
    owner_read.assignment = Some(changed.clone());
    owner_read.current_assignment = Some(changed.clone());
    owner_read.consumer = Some(Consumer::Board(changed));
    owner_read.read_token = false;
    owner_read.presentation = None;
    s.lab.register(owner_read, BEFORE);

    let runner = crate::runner::Runner::new(s.dir.path().to_owned(), s.dir.path())
        .with_m12_assignment_readback(Box::new(s.lab.clone()));
    let refused = runner
        .with_m71_original_readback(&proof, &(), |_, _, _| ())
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::EvidenceUnknown);
}

#[trace("FR-026-AC-6", "FR-026-AC-8")]
#[test]
fn m71_duty_readback_returns_original_admission_under_duty_fence() {
    let mut s = Scenario::new();
    let admission = s.offer(Command::Create, "run_owner");
    let admission_request = admission.original.clone();
    s.lab.register(admission, BEFORE);
    let admitted = execute(&s.store(), &s.lab, &admission_request, Some(&s.pin)).unwrap();
    let original = qualified_proof(&admitted.events[0].id);
    let mut read = s.offer(Command::Read, "duty_reader");
    read.original.key = admission_request.key.clone();
    read.consumer = Some(Consumer::Duty(
        "M68/duty-instance".into(),
        "Board/intent".into(),
    ));
    read.read_token = false;
    read.presentation = None;
    let owner_read = read.clone();
    s.lab.register(read, BEFORE);
    let runner = crate::runner::Runner::new(s.dir.path().to_owned(), Path::new("."))
        .with_authority(Box::new(s.lab.clone()));
    let before = std::fs::read(s.dir.path().join("governed.json")).unwrap();
    let receipt = runner
        .with_m71_duty_readback(&original, &(), |cut, receipt, _| {
            assert!(s.lab.0.try_lock().is_err());
            assert_eq!(cut.original.run, admission_request.run);
            assert_eq!(cut.admission_request, admission_request);
            assert_eq!(cut.duty, "M68/duty-instance");
            assert_eq!(cut.invocation, "Board/intent");
            assert!(matches!(cut.consumer, Consumer::Duty(_, _)));
            assert!(!cut.read_token);
            assert_eq!(receipt.id, admitted.events[0].id);
            assert_eq!(receipt.case_revision, None);
            assert_eq!(receipt.assignment_epoch, None);
            receipt.clone()
        })
        .unwrap();
    let replay = runner
        .with_m71_duty_readback(&original, &(), |_, receipt, _| receipt.clone())
        .unwrap();
    assert_eq!(receipt, replay);
    assert_eq!(
        std::fs::read(s.dir.path().join("governed.json")).unwrap(),
        before
    );

    let mut wrong_invocation = owner_read;
    wrong_invocation.consumer = Some(Consumer::Duty("M68/duty-instance".into(), "foreign".into()));
    let authority = Lab::default();
    authority.register(wrong_invocation, BEFORE);
    let refused = crate::runner::Runner::new(s.dir.path().to_owned(), Path::new("."))
        .with_authority(Box::new(authority))
        .with_m71_duty_readback(&original, &(), |_, _, _| panic!("unbound duty visited"));
    assert!(refused.is_err());
}

fn qualified_proof(id: &str) -> Proof {
    Proof {
        authority: "ix-flow".into(),
        reference: id.into(),
    }
}

fn qualification_runner(
    s: &mut Scenario,
    key: &str,
    consumer: Option<Consumer>,
) -> crate::runner::Runner {
    let mut read = s.offer(Command::Read, "qualification_reader");
    read.original.key = key.into();
    read.original.gate = None;
    read.consumer = consumer;
    read.read_token = false;
    read.presentation = None;
    s.lab.register(read, BEFORE);
    crate::runner::Runner::new(s.dir.path().to_owned(), Path::new("."))
        .with_authority(Box::new(s.lab.clone()))
}

struct MutateBeforeAcquire {
    lab: Lab,
    root: std::path::PathBuf,
    pending: Mutex<Option<Cut>>,
}

impl Authority for MutateBeforeAcquire {
    fn acquire(&self, run: &str, key: &str) -> Result<Box<dyn Fence + '_>> {
        if let Some(cut) = self.pending.lock().unwrap().take() {
            let request = cut.original.clone();
            self.lab.register(cut, BEFORE);
            execute(&Store::new(self.root.clone()), &self.lab, &request, None)?;
        }
        self.lab.acquire(run, key)
    }
}

#[trace("FR-026-AC-6", "FR-026-AC-8")]
#[test]
fn qualification_readback_refuses_when_run_revision_changes_before_fence() {
    let mut s = Scenario::new();
    s.start();
    s.step(
        Command::Advance {
            to: "revise".into(),
        },
        "run_owner",
    );
    s.step(Command::Propose, "workflow_reader");
    s.step(Command::Evaluate, "workflow_reader");
    let automatic = s.step(Command::Decide, "gate_owner");
    assert_eq!(automatic.events[0].payload["event_kind"], "E288");
    let gate_key = format!("request/{}", s.sequence);
    s.step(Command::Recover, "run_owner");
    let commit = s.offer(Command::Commit, "run_owner");
    let mut read = s.offer(Command::Read, "qualification_reader");
    read.original.key = gate_key;
    read.original.gate = None;
    read.consumer = Some(Consumer::Qualification);
    read.read_token = false;
    read.presentation = None;
    s.lab.register(read, BEFORE);
    let requested = QualificationReadRequest {
        gate: Some(qualified_proof(&automatic.events[0].id)),
        receipts: vec![
            qualified_proof(&s.records["E284"]),
            qualified_proof(&automatic.events[0].id),
        ],
        accounting_for: Vec::new(),
        no_phase_commit_for: Vec::new(),
    };
    let authority = MutateBeforeAcquire {
        lab: s.lab.clone(),
        root: s.dir.path().to_owned(),
        pending: Mutex::new(Some(commit)),
    };
    let runner = crate::runner::Runner::new(s.dir.path().to_owned(), Path::new("."))
        .with_authority(Box::new(authority));
    let mut visited = false;
    let failure = runner
        .with_qualification_readback(&requested, &(), |_, _, _, _| visited = true)
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::StateVersionMismatch);
    assert!(!visited);
    assert_eq!(s.records["E288"], automatic.events[0].id);
}

#[trace("FR-026-AC-6", "FR-026-AC-8")]
#[test]
fn qualification_readback_projects_exact_token_free_originals_under_fence() {
    let mut s = Scenario::new();
    s.start();
    s.step(
        Command::Advance {
            to: "revise".into(),
        },
        "run_owner",
    );
    s.step(Command::Propose, "workflow_reader");
    s.step(Command::Evaluate, "workflow_reader");
    let automatic = s.step(Command::Decide, "gate_owner");
    assert_eq!(automatic.events[0].payload["event_kind"], "E288");
    let gate_key = format!("request/{}", s.sequence);
    let phase = {
        s.step(Command::Recover, "run_owner");
        s.step(Command::Commit, "run_owner")
    };
    assert_eq!(phase.events[0].payload["event_kind"], "E285");

    let request = QualificationReadRequest {
        gate: Some(qualified_proof(&automatic.events[0].id)),
        receipts: vec![
            qualified_proof(&s.records["E284"]),
            qualified_proof(&automatic.events[0].id),
            qualified_proof(&phase.events[0].id),
        ],
        accounting_for: Vec::new(),
        no_phase_commit_for: Vec::new(),
    };
    let query = ("m76-run/1", s.pin.content_hash.clone());
    let runner = qualification_runner(&mut s, &gate_key, Some(Consumer::Qualification));
    let ledger_path = s.dir.path().join("governed.json");
    let before = std::fs::read(&ledger_path).unwrap();
    let observed = runner
        .with_qualification_readback(&request, &query, |cut, reply, query, readback| {
            assert!(s.lab.0.try_lock().is_err());
            assert!(matches!(cut.consumer, Consumer::Qualification));
            assert!(cut.read);
            assert!(!cut.read_token);
            assert_eq!(cut.original.run, "demo");
            assert_eq!(cut.admission_request.run, "demo");
            assert_eq!(cut.admission_request.key, "request/1");
            assert!(matches!(cut.admission_request.command, Command::Create));
            assert_eq!(cut.definition_hash, s.pin.content_hash);
            assert_eq!(cut.invocation, "Board/intent");
            assert_eq!(reply.instance.0["id"], "demo");
            assert!(reply.events.is_empty());
            assert_eq!(query, &("m76-run/1", s.pin.content_hash.clone()));
            assert_eq!(readback.admission.event_kind, "E284");
            assert_eq!(readback.admission.schema_version, "1");
            assert_eq!(readback.receipts[0].event_kind, "E284");
            assert_eq!(
                readback.receipts[1].decision,
                QualificationDecision::AutomaticAcknowledgement
            );
            assert_eq!(readback.receipts[1].gate.as_ref().unwrap().generation, 1);
            assert_eq!(
                readback.receipts[2].decision,
                QualificationDecision::PhaseCommitted
            );
            assert!(readback.no_phase_commits.is_empty());
            (readback.admission.clone(), readback.receipts.clone())
        })
        .unwrap();
    let replayed = runner
        .with_qualification_readback(&request, &query, |_, _, _, readback| {
            (readback.admission.clone(), readback.receipts.clone())
        })
        .unwrap();
    assert_eq!(observed, replayed);
    assert_eq!(before, std::fs::read(&ledger_path).unwrap());

    let mut wrong_consumer = s.offer(Command::Read, "qualification_reader");
    wrong_consumer.original.key = gate_key.clone();
    wrong_consumer.original.gate = None;
    wrong_consumer.consumer = Some(Consumer::Assurance);
    wrong_consumer.read_token = false;
    s.lab.register(wrong_consumer, BEFORE);
    let mut visited = false;
    assert!(runner
        .with_qualification_readback(&request, &query, |_, _, _, _| visited = true)
        .is_err());
    assert!(!visited);

    let mut token_read = s.offer(Command::Read, "qualification_reader");
    token_read.original.key = gate_key;
    token_read.original.gate = None;
    token_read.consumer = Some(Consumer::Qualification);
    token_read.read_token = true;
    s.lab.register(token_read, BEFORE);
    assert!(runner
        .with_qualification_readback(&request, &query, |_, _, _, _| visited = true)
        .is_err());
    assert!(!visited);

    let bad = QualificationReadRequest {
        gate: Some(qualified_proof("evt_missing")),
        receipts: vec![qualified_proof("evt_missing")],
        accounting_for: Vec::new(),
        no_phase_commit_for: Vec::new(),
    };
    assert!(runner
        .with_qualification_readback(&bad, &query, |_, _, _, _| visited = true)
        .is_err());
    assert!(!visited);
    assert_eq!(before, std::fs::read(&ledger_path).unwrap());
}

#[trace("FR-026-AC-6", "FR-026-AC-8")]
#[test]
fn qualification_readback_proves_deferred_absence_and_refuses_after_phase_commit() {
    let mut s = Scenario::new();
    let token = s.defer();
    let deferred_id = s.records["E286"].clone();
    let gate_key = format!("request/{}", s.sequence);
    let request = QualificationReadRequest {
        gate: Some(qualified_proof(&deferred_id)),
        receipts: vec![
            qualified_proof(&s.records["E284"]),
            qualified_proof(&deferred_id),
        ],
        accounting_for: Vec::new(),
        no_phase_commit_for: vec![qualified_proof(&deferred_id)],
    };
    let query = "m76-deferred/1";
    let runner = qualification_runner(&mut s, &gate_key, Some(Consumer::Qualification));
    let ledger_path = s.dir.path().join("governed.json");
    let before = std::fs::read(&ledger_path).unwrap();
    let observed = runner
        .with_qualification_readback(&request, &query, |_, reply, _, readback| {
            assert_eq!(reply.instance.0["id"], "demo");
            assert_eq!(
                readback.receipts[1].decision,
                QualificationDecision::Deferred
            );
            assert_eq!(readback.no_phase_commits.len(), 1);
            assert_eq!(readback.no_phase_commits[0].deferred.reference, deferred_id);
            assert_eq!(readback.no_phase_commits[0].gate.generation, 1);
            assert_eq!(
                readback.no_phase_commits[0].reservation,
                readback.receipts[1].reservation.clone().unwrap()
            );
            format!("{reply:?}{readback:?}")
        })
        .unwrap();
    assert!(!observed.contains(&token));
    assert_eq!(before, std::fs::read(&ledger_path).unwrap());

    let missing_negative = QualificationReadRequest {
        gate: request.gate.clone(),
        receipts: request.receipts.clone(),
        accounting_for: Vec::new(),
        no_phase_commit_for: Vec::new(),
    };
    let mut visited = false;
    assert!(runner
        .with_qualification_readback(&missing_negative, &query, |_, _, _, _| visited = true)
        .is_err());
    assert!(!visited);
    assert_eq!(before, std::fs::read(&ledger_path).unwrap());

    let acknowledged = s.step(Command::Approve { token }, "permitted_human");
    assert_eq!(acknowledged.events[0].payload["event_kind"], "E287");
    s.step(Command::Recover, "run_owner");
    let phase = s.step(Command::Commit, "run_owner");
    assert_eq!(phase.events[0].payload["event_kind"], "E285");
    let phase_request = QualificationReadRequest {
        gate: Some(qualified_proof(&deferred_id)),
        receipts: vec![
            qualified_proof(&s.records["E284"]),
            qualified_proof(&deferred_id),
            qualified_proof(&acknowledged.events[0].id),
            qualified_proof(&phase.events[0].id),
        ],
        accounting_for: Vec::new(),
        no_phase_commit_for: vec![qualified_proof(&deferred_id)],
    };
    let mut read = s.offer(Command::Read, "qualification_reader");
    read.original.key = gate_key;
    read.original.gate = None;
    read.consumer = Some(Consumer::Qualification);
    read.read_token = false;
    s.lab.register(read, BEFORE);
    let runner = crate::runner::Runner::new(s.dir.path().to_owned(), Path::new("."))
        .with_authority(Box::new(s.lab.clone()));
    let mut visited = false;
    assert!(runner
        .with_qualification_readback(&phase_request, &query, |_, _, _, _| visited = true)
        .is_err());
    assert!(!visited);
}

#[trace("FR-026-AC-6", "FR-026-AC-8")]
#[test]
fn qualification_readback_projects_refusal_expiry_and_cancellation_originals() {
    let mut refused = Scenario::new();
    let token = refused.defer();
    let deferred_id = refused.records["E286"].clone();
    let refusal = refused.step(
        Command::Refuse {
            token,
            reason: "qualification refusal".into(),
        },
        "permitted_human",
    );
    assert_eq!(refusal.events[0].payload["event_kind"], "E287");
    let refusal_key = format!("request/{}", refused.sequence);
    let refusal_request = QualificationReadRequest {
        gate: Some(qualified_proof(&refusal.events[0].id)),
        receipts: vec![
            qualified_proof(&refused.records["E284"]),
            qualified_proof(&deferred_id),
            qualified_proof(&refusal.events[0].id),
        ],
        accounting_for: Vec::new(),
        no_phase_commit_for: vec![qualified_proof(&deferred_id)],
    };
    let refusal_runner =
        qualification_runner(&mut refused, &refusal_key, Some(Consumer::Qualification));
    let refusal_result = refusal_runner
        .with_qualification_readback(&refusal_request, &(), |_, _, _, readback| {
            readback.receipts[2].decision.clone()
        })
        .unwrap();
    assert_eq!(refusal_result, QualificationDecision::HumanRefused);

    let mut expired = Scenario::new();
    expired.defer();
    let deferred_id = expired.records["E286"].clone();
    expired.step(Command::Arm, "deadline_owner");
    let expiry = expired.step(Command::Due, "deadline_owner");
    assert_eq!(expiry.events[0].payload["event_kind"], "E507");
    let expiry_key = format!("request/{}", expired.sequence);
    let expiry_request = QualificationReadRequest {
        gate: Some(qualified_proof(&expiry.events[0].id)),
        receipts: vec![
            qualified_proof(&expired.records["E284"]),
            qualified_proof(&deferred_id),
            qualified_proof(&expiry.events[0].id),
        ],
        accounting_for: Vec::new(),
        no_phase_commit_for: vec![qualified_proof(&deferred_id)],
    };
    let expiry_runner =
        qualification_runner(&mut expired, &expiry_key, Some(Consumer::Qualification));
    let expiry_result = expiry_runner
        .with_qualification_readback(&expiry_request, &(), |_, _, _, readback| {
            readback.receipts[2].decision.clone()
        })
        .unwrap();
    assert_eq!(expiry_result, QualificationDecision::Expired);

    let mut cancelled = Scenario::new();
    cancelled.defer();
    let deferred_id = cancelled.records["E286"].clone();
    let deferred_key = format!("request/{}", cancelled.sequence);
    cancelled.step(Command::Observe, "gate_reader");
    let cancel = cancelled.step(
        Command::Cancel {
            reason: "qualification supersession".into(),
        },
        "invoking_controller",
    );
    assert_eq!(cancel.events[0].payload["event_kind"], "E504");
    let cancel_request = QualificationReadRequest {
        gate: Some(qualified_proof(&deferred_id)),
        receipts: vec![
            qualified_proof(&cancelled.records["E284"]),
            qualified_proof(&deferred_id),
            qualified_proof(&cancel.events[0].id),
        ],
        accounting_for: Vec::new(),
        no_phase_commit_for: vec![qualified_proof(&deferred_id)],
    };
    let cancel_runner =
        qualification_runner(&mut cancelled, &deferred_key, Some(Consumer::Qualification));
    let cancel_result = cancel_runner
        .with_qualification_readback(&cancel_request, &(), |_, _, _, readback| {
            readback.receipts[2].decision.clone()
        })
        .unwrap();
    assert_eq!(cancel_result, QualificationDecision::Cancelled);
}

#[trace("FR-026-AC-3", "FR-026-AC-6", "FR-026-AC-8")]
#[test]
fn qualification_readback_rejects_a_phase_from_another_gate_generation() {
    let mut s = Scenario::new();
    let mut definition = definition();
    definition["transitions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"from":"revise","to":"publish","defaultGate":"hitl"}));
    definition["governance"]["edges"]["revise->publish"] = json!({
        "human":{"issuer":"lab","id":"person"},
        "deadline":DEADLINE
    });
    s.pin = parse_definition(definition).unwrap();
    s.start();
    s.step(
        Command::Advance {
            to: "revise".into(),
        },
        "run_owner",
    );
    s.step(Command::Propose, "workflow_reader");
    s.step(Command::Evaluate, "workflow_reader");
    let first_gate = s.step(Command::Decide, "gate_owner");
    let first_gate_key = format!("request/{}", s.sequence);
    s.step(Command::Recover, "run_owner");
    s.step(Command::Commit, "run_owner");
    s.step(
        Command::Advance {
            to: "publish".into(),
        },
        "run_owner",
    );
    s.step(Command::Propose, "workflow_reader");
    s.step(Command::Evaluate, "workflow_reader");
    let deferred = s.step(Command::Decide, "gate_owner");
    let token = deferred.instance.0["openGates"][0]["token"]
        .as_str()
        .unwrap()
        .to_owned();
    s.step(Command::Approve { token }, "permitted_human");
    s.step(Command::Recover, "run_owner");
    let phase = s.step(Command::Commit, "run_owner");

    let request = QualificationReadRequest {
        gate: Some(qualified_proof(&first_gate.events[0].id)),
        receipts: vec![
            qualified_proof(&s.records["E284"]),
            qualified_proof(&first_gate.events[0].id),
            qualified_proof(&phase.events[0].id),
        ],
        accounting_for: Vec::new(),
        no_phase_commit_for: Vec::new(),
    };
    let runner = qualification_runner(&mut s, &first_gate_key, Some(Consumer::Qualification));
    let mut visited = false;
    let error = runner
        .with_qualification_readback(&request, &(), |_, _, _, _| visited = true)
        .unwrap_err();
    assert_eq!(
        error.details["fact"],
        "qualification receipt reservation mismatch"
    );
    assert!(!visited);
}

#[trace("FR-026-AC-2", "FR-026-AC-6", "FR-026-AC-8")]
#[test]
fn recipe_steps_have_independent_keys_and_stop_at_the_original_reservation() {
    let mut s = Scenario::new();
    let mut d = definition();
    d["recipes"] = json!({"start":{"steps":[{"command":"add-item","type":"note","item":{"id":"a"}},{"command":"advance","to":"revise"},{"command":"add-item","type":"note","item":{"id":"b"}}]}});
    s.pin = parse_definition(d).unwrap();
    s.start();
    let root = s.offer(
        Command::Recipe {
            name: "start".into(),
        },
        "run_owner",
    );
    let key = root.original.key.clone();
    s.lab.register(root, BEFORE);
    let mut first = s.offer(
        Command::Add {
            kind: "note".into(),
            item: item("a"),
        },
        "participant",
    );
    first.original.key = format!("{key}/0");
    s.lab.register(first, BEFORE);
    let mut second = s.offer(
        Command::Advance {
            to: "revise".into(),
        },
        "run_owner",
    );
    second.original.key = format!("{key}/1");
    second.original.revision += 1;
    s.lab.register(second, BEFORE);
    let runner = crate::runner::Runner::new(s.dir.path().to_owned(), Path::new("."))
        .with_request(key, 1, None)
        .with_authority(Box::new(s.lab.clone()));
    for replay in [false, true] {
        let result = encode(&runner.run_recipe("demo", "start")).unwrap();
        assert_eq!(result["data"]["binding"], "M71-B10", "{result}");
        assert_eq!(result["data"]["replay"], replay);
        assert_eq!(
            result["events"].as_array().unwrap().len(),
            if replay { 0 } else { 2 }
        );
    }
}

#[trace("FR-026-AC-3", "FR-026-AC-4", "FR-026-AC-6", "FR-026-AC-7")]
#[test]
fn a_changed_owner_or_clock_before_acquisition_never_authorizes_the_staged_action() {
    struct Paused {
        lab: Lab,
        ready: Arc<std::sync::Barrier>,
    }
    impl Authority for Paused {
        fn acquire(&self, run: &str, key: &str) -> Result<Box<dyn Fence + '_>> {
            self.ready.wait();
            self.ready.wait();
            self.lab.acquire(run, key)
        }
    }
    let mut s = Scenario::new();
    let token = s.defer();
    let read_key = format!("request/{}", s.sequence);
    let (disclosure, _) = s.lab.0.lock().unwrap()[&read_key].clone();
    let response = s.offer(Command::Approve { token }, "permitted_human");
    let stale = |s: &Scenario, original: &Cut, updated: Cut, time: &str| {
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let staged = Paused {
            lab: s.lab.clone(),
            ready: barrier.clone(),
        };
        s.lab.register(original.clone(), BEFORE);
        let q = original.original.clone();
        let store = s.store();
        let attempt = std::thread::spawn(move || execute(&store, &staged, &q, None));
        barrier.wait();
        s.lab.register(updated, time);
        barrier.wait();
        assert!(attempt.join().unwrap().is_err());
    };
    let mut revoked = disclosure.clone();
    revoked.read_token = false;
    stale(&s, &disclosure, revoked, BEFORE);
    let mut revoked = response.clone();
    revoked.human = None;
    stale(&s, &response, revoked, BEFORE);
    stale(&s, &response, response.clone(), DEADLINE);
    let path = s.dir.path().join("governed.json");
    assert!(!std::fs::read_to_string(&path)
        .unwrap()
        .contains("\"event_kind\":\"E287\""));
    let response = s.offer(response.original.command, "permitted_human");
    s.lab.register(response.clone(), BEFORE);
    let ok = execute(&s.store(), &s.lab, &response.original, None).unwrap();
    s.record(&ok);
    s.step(Command::Recover, "run_owner");
    let commit = s.offer(Command::Commit, "run_owner");
    let mut changed = commit.clone();
    changed.custody = None;
    stale(&s, &commit, changed, BEFORE);
    assert!(!std::fs::read_to_string(&path)
        .unwrap()
        .contains("\"event_kind\":\"E285\""));
}

#[trace("FR-026-AC-2", "FR-026-AC-3", "FR-026-AC-4", "FR-026-AC-6")]
#[test]
fn untimed_gate_rejects_clock_and_wrong_scope_and_presents_once() {
    let mut s = Scenario::new();
    let mut d = definition();
    for invalid in [
        Value::Null,
        json!("unresolved"),
        json!("2026-12-30T00:00:00Z"),
    ] {
        d["governance"]["edges"]["draft->publish"]["deadline"] = invalid;
        assert!(parse_definition(d.clone()).is_err());
    }
    d["governance"]["edges"]["draft->publish"]
        .as_object_mut()
        .unwrap()
        .remove("deadline");
    s.pin = parse_definition(d).unwrap();
    let token = s.defer();
    let same = s.step(Command::Propose, "workflow_reader");
    assert!(same.events.is_empty());
    assert_eq!(same.instance.0["openGates"][0]["token"], token);
    for (command, role) in [
        (Command::Arm, "deadline_owner"),
        (Command::Due, "deadline_owner"),
        (
            Command::Approve {
                token: "unrelated".into(),
            },
            "permitted_human",
        ),
    ] {
        let c = s.offer(command, role);
        let q = c.original.clone();
        s.lab.register(c, DEADLINE);
        assert!(execute(&s.store(), &s.lab, &q, None).is_err());
    }
    let mut wrong = s.offer(
        Command::Approve {
            token: token.clone(),
        },
        "permitted_human",
    );
    wrong.original.gate.as_mut().unwrap().generation += 1;
    let q = wrong.original.clone();
    s.lab.register(wrong, DEADLINE);
    assert_eq!(
        execute(&s.store(), &s.lab, &q, None).unwrap_err().code,
        ErrorCode::GateTokenInvalid
    );
    let mut shown = s.offer(
        Command::Present {
            token: token.clone(),
        },
        "presenter",
    );
    shown.presentation = Some((
        principal("person"),
        token.clone(),
        vec!["approve".into(), "refuse".into()],
    ));
    let q = shown.original.clone();
    s.lab.register(shown, DEADLINE);
    let first = execute(&s.store(), &s.lab, &q, None).unwrap();
    s.record(&first);
    let retry = execute(&s.store(), &s.lab, &q, None).unwrap();
    assert_eq!(first.events[0].payload["event_kind"], "E506");
    assert!(retry.events.is_empty());
    assert_eq!(first.instance.0["receipt"], retry.instance.0["receipt"]);
    let outcome = s.step(
        Command::Approve {
            token: token.clone(),
        },
        "permitted_human",
    );
    assert_eq!(outcome.instance.0["binding"], "M72-B14");
    let spent = s.offer(Command::Approve { token }, "permitted_human");
    let q = spent.original.clone();
    s.lab.register(spent, DEADLINE);
    assert_eq!(
        execute(&s.store(), &s.lab, &q, None).unwrap_err().code,
        ErrorCode::GateTokenInvalid
    );
}

#[trace("FR-026-AC-2", "FR-026-AC-3", "FR-026-AC-6", "FR-026-AC-7")]
#[test]
fn partial_answers_and_proposed_supplements_stay_with_the_original_phase() {
    use Command::*;
    let mut s = Scenario::new();
    let mut d = definition();
    d["governance"]["edges"]["draft->publish"]["prerequisites"] =
        json!([{"seed":"system"},{"link":{"kind":"rel","source":"a","target":"b"}}]);
    d["transitions"][0]["invariants"] = json!(["interview.complete:form"]);
    d["governance"]["edges"]["draft->publish"]["evaluators"] =
        json!({"interview.complete:form":"ix-flow/interview.complete@1"});
    s.pin = parse_definition(d).unwrap();
    s.start();
    let bad = s.offer(
        Advance {
            to: "elsewhere".into(),
        },
        "run_owner",
    );
    s.lab.register(bad.clone(), BEFORE);
    assert_eq!(
        execute(&s.store(), &s.lab, &bad.original, None)
            .unwrap_err()
            .code,
        ErrorCode::TransitionNotFound
    );
    let advance = Advance {
        to: "publish".into(),
    };
    let partial = s.step(advance.clone(), "run_owner");
    assert_eq!(
        partial.instance.0["missing"],
        json!(["form:name", "form:title"])
    );
    assert!(partial.events.is_empty());
    for id in ["a", "b"] {
        s.step(
            Add {
                kind: "note".into(),
                item: item(id),
            },
            "participant",
        );
    }
    for (key, binding) in [("name", "M71-B13"), ("title", "M71-B12")] {
        let answers = Answer {
            interview: "form".into(),
            answers: Map::from_iter([(key.into(), json!("answer"))]),
        };
        let answer = s.step(answers, "participant");
        assert_eq!(answer.instance.0["binding"], binding);
        let payload = &answer.events[0].payload["payload"];
        assert_eq!(payload["question_identities"][0]["key"], key);
        assert_eq!(payload["responses"][0]["value"], "answer");
    }
    let contender = s.offer(advance.clone(), "run_owner");
    let reserved = s.step(advance, "run_owner");
    let e505 = &reserved.events[0].id;
    s.lab.register(contender.clone(), BEFORE);
    let stale = execute(&s.store(), &s.lab, &contender.original, None).unwrap_err();
    assert_eq!(stale.code, ErrorCode::StateVersionMismatch);
    assert_eq!(stale.details["reservation"], *e505);
    s.step(Propose, "workflow_reader");
    let seed = Seed {
        kind: "system".into(),
        item: item("s"),
    };
    let mut untrusted = s.offer(seed.clone(), "trusted_host");
    untrusted.actor = ActorKind::Agent;
    s.lab.register(untrusted.clone(), BEFORE);
    assert_eq!(
        execute(&s.store(), &s.lab, &untrusted.original, None)
            .unwrap_err()
            .code,
        ErrorCode::SystemOwnedItemHostRequired
    );
    s.step(seed, "trusted_host");
    assert_eq!(
        s.step(Evaluate, "workflow_reader").instance.0["binding"],
        "M72-B03"
    );
    let linked = s.step(
        Link {
            kind: "rel".into(),
            source: "a".into(),
            target: "b".into(),
        },
        "participant",
    );
    assert_eq!(linked.instance.0["binding"], "M71-B38");
    let complete = s.step(Evaluate, "workflow_reader");
    assert_eq!(complete.instance.0["binding"], "M72-B04");
    assert_eq!(complete.instance.0["records"]["advance"], *e505);
    let deferred = s.step(Decide, "gate_owner");
    assert_eq!(deferred.instance.0["phase"], "draft");
    assert_eq!(deferred.instance.0["gate"]["generation"], 1);
}

#[trace("FR-026-AC-1", "FR-026-AC-2", "FR-026-AC-3", "FR-026-AC-6")]
#[test]
fn a_mismatched_pending_phase_or_result_cannot_be_consumed() {
    let (pin, c, base) = fixture(16, false, "Advancing", "run_owner");
    for difference in 0..5 {
        let mut r = base.clone();
        match difference {
            0 => r.pending.as_mut().unwrap().to = "revise".into(),
            1 => r.phase = "revise".into(),
            2 => r.gate.as_mut().unwrap().original.e505 = "other".into(),
            3 => r.pending.as_mut().unwrap().observed = Some("other".into()),
            _ => r.gate.as_mut().unwrap().state = GateState::AutoAcknowledged,
        }
        assert!(run::transition(&context(&pin, &c, BEFORE), &r).is_err());
    }
}
