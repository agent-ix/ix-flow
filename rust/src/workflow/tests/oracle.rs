//! The tables provide destinations and emitted catalogue IDs. These
//! expectations use only the original input and the stipulated row delta.
use super::*;

pub(super) fn result(r: &Run, n: u8, gate: bool, to: &str) -> Run {
    let mut next = r.clone();
    if gate {
        let g = next.gate.as_mut().unwrap();
        g.state = serde_json::from_value(json!(to)).unwrap();
        if n <= 23 {
            g.compare.revision += 1
        }
        match n {
            1 => g.evaluated = Some("reserve".into()),
            2..=7 => g.evaluated = Some("supplement".into()),
            8 | 11 | 12 | 14 | 15 => g.outcome = Some("evt_local".into()),
            9 => {
                g.token = Some("application-reference".into());
                g.deferred = Some("evt_local".into());
                g.deadline = Some(DEADLINE.into());
                g.clock = Some(("lab/runner".into(), "1".into()));
            }
            10 => g.presented = Some("evt_local".into()),
            13 | 16 => {
                g.outcome = Some("evt_local".into());
                g.token = None;
            }
            17..=21 | 23 => {
                g.token = None;
                g.outcome = if n.is_multiple_of(2) {
                    r.committed.as_ref().map(|(_, id)| id.clone())
                } else {
                    r.cancellation.clone()
                };
            }
            25 | 26 => (),
            _ => unreachable!(),
        }
        return next;
    }
    next.state = serde_json::from_value(json!(to)).unwrap();
    if !matches!(n, 33 | 34) {
        next.revision += 1;
    }
    match n {
        1 | 2 | 4 | 7 | 37 => {
            let name = if matches!(n, 1 | 37) {
                "system"
            } else {
                "note"
            };
            next.items
                .entry(name.into())
                .or_default()
                .insert("first".into(), item("first"));
        }
        3 | 5 | 8 => (),
        6 | 9 | 38 => {
            next.links.insert(link());
        }
        10 => {
            next.generation = 1;
            next.pending = Some(Reservation {
                key: "input".into(),
                from: "draft".into(),
                to: "publish".into(),
                predecessor: r.revision,
                e505: "evt_local".into(),
                generation: 1,
                observed: None,
                supplemental: None,
            });
        }
        11 => {
            next.obligation = Some("publish".into());
            next.missing = vec!["form:name".into(), "form:title".into()];
        }
        12 | 13 | 39 => {
            let mut answers = Map::from_iter([("name".into(), json!("A"))]);
            if n == 13 {
                next.missing = vec!["form:title".into()];
            } else {
                answers.insert("title".into(), json!("B"));
                next.obligation = None;
                next.missing.clear();
            }
            next.answers.insert("form".into(), answers);
        }
        14 | 18 | 32 | 36 => next.pending.as_mut().unwrap().observed = Some("result".into()),
        15 | 16 | 33 | 34 => {
            let p = next.pending.take().unwrap();
            next.phase = if matches!(n, 15 | 33) {
                "revise"
            } else {
                "publish"
            }
            .into();
            if n < 30 {
                next.committed = Some((p, "evt_local".into()))
            }
        }
        17 | 31 | 35 => next.pending.as_mut().unwrap().observed = Some("deferral".into()),
        19 | 20 | 30 | 40..=43 => next.pending = None,
        21..=23 => next.hold = Some(("input".into(), principal("actor"), "ready".into())),
        24 => next.hold = None,
        25..=29 | 44 => next.cancellation = Some("evt_local".into()),
        _ => unreachable!(),
    }
    if (37..=39).contains(&n) {
        let trigger = match n {
            37 => "item.system_seeded",
            38 => "items.linked",
            _ => "interview.answers_recorded",
        };
        next.pending.as_mut().unwrap().supplemental = Some((trigger.into(), "evt_local".into()));
    }
    next
}

fn identity(kind: &str, issuer: &str, id: &str) -> Value {
    json!({"kind":kind,"issuer":issuer,"issued_id":id})
}
fn reference(kind: &str, id: &str) -> Value {
    identity(kind, "ix-flow", id)
}

pub(super) fn event(
    number: &str,
    n: u8,
    expected: &Run,
    c: &Cut,
    evidence: &BTreeMap<String, Proof>,
) -> Value {
    let mut subject = "workflow_run";
    let mut id = expected.id.clone();
    let mut revision = expected.revision;
    let actor = identity("principal", &c.issuer, &c.principal);
    let required = identity("principal", "lab", "person");
    let run = reference("workflow_run", "demo");
    let item = |kind: &str, name: &str| reference("workflow_item", &format!("demo/{kind}/{name}"));
    let clock = if number == "E507" { DEADLINE } else { BEFORE };
    let mut payload = match number {
        "E505" => {
            json!({"run":run,"target_phase":reference("phase","publish"),"expected_revision":{"value":6}})
        }
        "E285" => {
            json!({"prior_phase":reference("phase","draft"),"target_phase":reference("phase",if n==15{"revise"}else{"publish"}),"revision":{"value":7}})
        }
        "E286" => {
            json!({"token":reference("gate_reference","application-reference"),"required_actor":required})
        }
        "E506" => {
            json!({"token_reference":reference("gate_reference","app-ref"),"required_actor":required})
        }
        "E287" => {
            let response = if matches!(n, 11 | 14) {
                json!({"decision":"approved","actor":required})
            } else {
                json!({"decision":"refused","actor":required,"reason":"changes"})
            };
            json!({"token":reference("gate_reference","app-ref"),"response":response})
        }
        "E507" => json!({"deadline":reference("registration","armed"),"declared_expiry":DEADLINE}),
        "E288" => {
            json!({"configured_rule":reference("rule","automatic/1"),"evidence":evidence.values().collect::<Vec<_>>()})
        }
        "E502" => {
            json!({"run":run,"cause":reference("cause","pause"),"resume_condition":reference("condition","ready")})
        }
        "E503" => json!({"run":run,"cleared_cause":reference("hold","hold")}),
        "E504" => json!({"run":run,"reason":reference("reason","stop")}),
        "E289" => {
            let mut questions = vec![json!({"interview":"form","key":"name"})];
            let mut answers = vec![json!({"value":"A"})];
            if n != 13 {
                questions.push(json!({"interview":"form","key":"title"}));
                answers.push(json!({"value":"B"}));
            }
            json!({"run":run,"question_identities":questions,"responses":answers})
        }
        "E290" => {
            subject = "workflow_item";
            id = "demo/note/first".into();
            json!({"run":run,"item":item("note","first"),"type":reference("type","note")})
        }
        "E291" => {
            subject = "workflow_item";
            id = "demo/note/a".into();
            json!({"item":item("note","a"),"revision":{"value":7}})
        }
        "E292" => {
            subject = "workflow_item";
            id = "demo/system/first".into();
            json!({"system_owned_item":item("system","first")})
        }
        "E293" => {
            json!({"source_item":item("note","a"),"target_item":item("note","b"),"relationship":reference("relationship","rel")})
        }
        _ => panic!("unexpected event {number}"),
    };
    if matches!(number, "E286" | "E287" | "E288" | "E506" | "E507") {
        let g = expected.gate.as_ref().unwrap();
        id = format!("demo/{}", g.compare.generation);
        subject = "workflow_gate";
        revision = g.compare.revision;
        payload["gate"] = json!({"run":{"id":"demo"},"definition_revision":{"id":expected.definition},"transition":g.original,
            "run_revision":{"value":expected.revision},"gate":{"id":id},"advance":{"id":g.original.e505},
            "generation":{"value":g.compare.generation},"gate_revision":{"value":revision},"actor_policy":{"id":"method/1"}});
        if let Some(d) = &g.deadline {
            payload["gate"]["deadline"] = json!({"id":d});
        }
    }
    payload["occurred_at"] = json!(clock);
    json!({
        "event_id":reference("event","evt_local"),"event_kind":number,"schema_version":"1",
        "producer":c.role,"producer_identity":actor,"subject_kind":subject,"subject_id":reference(subject,&id),
        "subject_revision":{"value":revision},"occurred_at":{"instant":clock,"domain":"UTC"},"observed_at":clock,
        "authority_reference":identity("authority",&c.authorization.authority,&c.authorization.reference),
        "model_revision":reference("model_revision","31263b65f207fa265f187902776576dec154fda6"),
        "correlation_id":"Board/intent","causation_event_id":identity("event",&c.cause.authority,&c.cause.reference),
        "evidence_references":evidence.values().map(|p|identity("evidence",&p.authority,&p.reference)).collect::<Vec<_>>(),
        "effect_intent_id":identity("effect_intent","Board","Board/intent"),"payload":payload
    })
}
