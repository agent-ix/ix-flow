//! Negative and replay behavior through the enrolled controller.
use super::*;

fn submit(s: &Scenario, c: &Cut) -> Result<ledger::Reply> {
    s.lab.register(c.clone(), BEFORE);
    execute(&s.store(), &s.lab, &c.original, None)
}
fn bytes(s: &Scenario) -> Vec<u8> {
    std::fs::read(s.dir.path().join("governed.json")).unwrap()
}

#[trace("FR-026-AC-2", "FR-026-AC-6", "FR-026-AC-7", "FR-026-AC-8")]
#[test]
fn one_board_invocation_cannot_admit_another_state_directory() {
    let mut s = Scenario::new();
    skill(s.dir.path(), &definition());
    let c = s.offer(Command::Create, "run_owner");
    s.lab.register(c.clone(), BEFORE);
    let other = tempfile::tempdir().unwrap();
    let invoke = |root: &Path| {
        let mut out = Vec::new();
        let argv = [
            "run",
            "--id",
            "demo",
            "--path",
            "skill",
            "--json",
            "--state-dir",
            root.to_str().unwrap(),
            "--request-key",
            &c.original.key,
            "--expected-revision",
            "0",
        ];
        crate::cli::run_with_authority(
            argv.into_iter().map(Into::into).collect(),
            s.dir.path().to_owned(),
            None,
            &mut out,
            &mut Vec::new(),
            Some(Box::new(s.lab.clone())),
        );
        serde_json::from_slice::<Value>(&out).unwrap()
    };
    assert_eq!(
        invoke(s.dir.path())["events"][0]["payload"]["event_kind"],
        "E284"
    );
    let admitted = bytes(&s);
    let refusal = invoke(other.path());
    assert_eq!(refusal["error"]["details"]["fact"], "owner state directory");
    assert_eq!(refusal["events"], json!([]));
    assert!(!other.path().join("governed.json").exists());
    let replay = invoke(s.dir.path());
    assert_eq!(replay["events"], json!([]));
    assert_eq!(replay["data"]["replay"], true);
    assert_eq!(bytes(&s), admitted);
}

#[trace("FR-026-AC-1", "FR-026-AC-3", "FR-026-AC-6")]
#[test]
fn missing_proof_precedes_a_registered_wait_and_a_false_prerequisite() {
    let mut s = Scenario::new();
    let mut d = definition();
    d["governance"]["edges"]["draft->publish"]["prerequisites"] = json!([{"seed":"system"}]);
    s.pin = parse_definition(d).unwrap();
    s.start();
    s.step(
        Command::Advance {
            to: "publish".into(),
        },
        "run_owner",
    );
    s.step(Command::Propose, "workflow_reader");
    let original = bytes(&s);
    let mut c = s.offer(Command::Evaluate, "workflow_reader");
    let false_guard = submit(&s, &c).unwrap_err();
    assert_eq!(false_guard.details["selection"], "blocked");
    assert_eq!(
        false_guard.details["false_guards"],
        json!([[
            "GPrerequisitesComplete",
            "M72",
            [
                "M72-GateBinding",
                "M72-GatePrerequisiteEvidence",
                "M71-RunBinding"
            ]
        ]])
    );
    c.wait = Some(Wait {
        event: "E292".into(),
        owner: "M71".into(),
        case: "demo".into(),
        generation: 1,
    });
    let waiting = submit(&s, &c).unwrap_err();
    assert_eq!(waiting.details["selection"], "waiting");
    assert_eq!(
        waiting.details["resume"],
        json!({"event":"E292","owner":"M71","case":"demo","generation":1})
    );
    let fact = "M72-GatePrerequisiteEvidence";
    c.facts.remove(fact);
    let unknown = submit(&s, &c).unwrap_err();
    assert_eq!(unknown.code, ErrorCode::EvidenceUnknown);
    assert_eq!(
        unknown.details["gaps"],
        json!([{"clause":"GPrerequisitesComplete","fact":fact,"authority":"M71","cause":"missing","on_unknown":"wait-for-evidence"}])
    );
    assert_eq!(bytes(&s), original);
}

#[trace("FR-026-AC-1", "FR-026-AC-5", "FR-026-AC-6")]
#[test]
fn absent_control_proof_or_custody_does_not_invent_an_original_reservation() {
    let mut s = Scenario::new();
    s.start();
    let original = bytes(&s);
    let mut c = s.offer(
        Command::Cancel {
            reason: "stop".into(),
        },
        "invoking_controller",
    );
    let proof = c.facts.remove("M71-RunControlPolicy").unwrap();
    let missing = submit(&s, &c).unwrap_err();
    assert_eq!(missing.code, ErrorCode::EvidenceUnknown);
    assert_eq!(
        missing.details["gaps"],
        json!([{"clause":"GCancelQualified","fact":"M71-RunControlPolicy","authority":"M71","cause":"missing","on_unknown":"wait-for-evidence"}])
    );
    c.facts.insert("M71-RunControlPolicy".into(), proof);
    c.custody = None;
    let pending = submit(&s, &c).unwrap_err();
    assert_eq!(pending.code, ErrorCode::EvidenceUnknown);
    assert!(!pending.details.contains_key("pending_reservation"));
    assert_eq!(bytes(&s), original);
    c.custody = Some(Custody::Settled("owner/settled".into()));
    assert_eq!(
        submit(&s, &c).unwrap().events[0].payload["event_kind"],
        "E504"
    );
}

#[trace("FR-026-AC-3", "FR-026-AC-6", "FR-026-AC-7")]
#[test]
fn deferral_presentation_and_response_share_one_principal_and_seal_rejections() {
    use Command::*;
    let mut s = Scenario::new();
    s.start();
    s.step(
        Advance {
            to: "publish".into(),
        },
        "run_owner",
    );
    s.step(Propose, "workflow_reader");
    s.step(Evaluate, "workflow_reader");
    let mut c = s.offer(Decide, "gate_owner");
    c.issuer = "gate-service".into();
    c.authorization.authority = c.issuer.clone();
    let issued = submit(&s, &c).unwrap();
    s.record(&issued);
    let identity = json!({"kind":"principal","issuer":"lab","issued_id":"person"});
    assert_eq!(
        issued.events[0].payload["payload"]["required_actor"],
        identity
    );
    let token = issued.instance.0["openGates"][0]["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut c = s.offer(
        Present {
            token: token.clone(),
        },
        "presenter",
    );
    c.issuer = "delivery".into();
    c.authorization.authority = c.issuer.clone();
    c.presentation = Some((
        principal("person"),
        token.clone(),
        vec!["approve".into(), "refuse".into()],
    ));
    let delivered = submit(&s, &c).unwrap();
    s.record(&delivered);
    assert_eq!(
        delivered.events[0].payload["payload"]["required_actor"],
        identity
    );
    let mut wrong = s.offer(
        Approve {
            token: token.clone(),
        },
        "permitted_human",
    );
    wrong.issuer = "delivery".into();
    wrong.authorization.authority = wrong.issuer.clone();
    wrong.human = Some(wrong.identity());
    assert_eq!(
        submit(&s, &wrong).unwrap_err().code,
        ErrorCode::GateTokenInvalid
    );
    let mut denied = s.offer(
        Approve {
            token: token.clone(),
        },
        "permitted_human",
    );
    denied.actor = ActorKind::Agent;
    let error = submit(&s, &denied).unwrap_err();
    assert_eq!(error.code, ErrorCode::GateTokenInvalid);
    let original = bytes(&s);
    denied.actor = ActorKind::Human;
    assert_eq!(submit(&s, &denied).unwrap_err().code, error.code);
    denied.original.command = Refuse {
        token: token.clone(),
        reason: "different".into(),
    };
    assert_eq!(
        submit(&s, &denied).unwrap_err().code,
        ErrorCode::WorkflowKeyConflict
    );
    assert_eq!(bytes(&s), original);
    let mut fresh = s.offer(Approve { token }, "permitted_human");
    fresh.human = None;
    assert_eq!(
        submit(&s, &fresh).unwrap_err().code,
        ErrorCode::EvidenceUnknown
    );
    assert_eq!(bytes(&s), original);
    fresh.human = Some(principal("person"));
    let decision = submit(&s, &fresh).unwrap();
    assert_eq!(
        decision.events[0].payload["payload"]["response"],
        json!({"decision":"approved","actor":identity})
    );
    assert!(submit(&s, &fresh).unwrap().events.is_empty());
}

#[trace("FR-026-AC-1", "FR-026-AC-2", "FR-026-AC-6")]
#[test]
fn scoped_links_join_original_item_identities_in_each_run() {
    let mut s = Scenario::new();
    let mut d = definition();
    d["governance"]["bootstrap"] = json!("system");
    s.pin = parse_definition(d).unwrap();
    let mut endpoints = Vec::new();
    for id in ["one", "two"] {
        s.compare = None;
        s.revision = 0;
        let mut step = |cmd: Command, role: &str| {
            let mut c = s.offer(cmd, role);
            c.original.run = id.into();
            c.invocation = format!("Board/{id}");
            s.lab.register(c.clone(), BEFORE);
            let output = execute(
                &s.store(),
                &s.lab,
                &c.original,
                (c.original.command == Command::Create).then_some(&s.pin),
            )
            .unwrap();
            s.record(&output);
            output.events[0].payload.clone()
        };
        step(Command::Create, "run_owner");
        let seed = step(
            Command::Seed {
                kind: "system".into(),
                item: item("a"),
            },
            "trusted_host",
        );
        let add = step(
            Command::Add {
                kind: "note".into(),
                item: item("b"),
            },
            "participant",
        );
        let update = step(
            Command::Update {
                kind: "note".into(),
                id: "b".into(),
                patch: Map::new(),
            },
            "participant",
        );
        let link = step(
            Command::Link {
                kind: "rel".into(),
                source: "a".into(),
                target: "b".into(),
            },
            "participant",
        );
        assert_eq!(
            seed["payload"]["system_owned_item"],
            link["payload"]["source_item"]
        );
        assert_eq!(add["payload"]["item"], update["payload"]["item"]);
        assert_eq!(update["subject_id"], link["payload"]["target_item"]);
        assert_eq!(
            link["payload"]["target_item"],
            json!({"kind":"workflow_item","issuer":"ix-flow","issued_id":format!("{id}/note/b")})
        );
        endpoints.push(link["payload"].clone());
    }
    assert_ne!(endpoints[0]["source_item"], endpoints[1]["source_item"]);
    assert_ne!(endpoints[0]["target_item"], endpoints[1]["target_item"]);
}

#[trace("FR-026-AC-1", "FR-026-AC-2", "FR-026-AC-6", "FR-026-AC-7")]
#[test]
fn evaluator_verdict_and_cause_survive_each_independent_phase_compare() {
    let mut s = Scenario::new();
    let mut d = definition();
    d["transitions"][1]["invariants"] = json!(["checks:arg"]);
    d["governance"]["edges"]["draft->revise"]["evaluators"] = json!({"checks:arg":"checks/1"});
    s.pin = parse_definition(d).unwrap();
    s.start();
    for (cmd, event) in [
        (
            Command::Advance {
                to: "revise".into(),
            },
            "E505",
        ),
        (Command::Commit, "E285"),
    ] {
        let mut c = s.offer(cmd, "run_owner");
        let before = bytes(&s);
        let input = digest(&json!([
            "demo",
            s.revision,
            s.pin.content_hash,
            "draft",
            "revise",
            c.original.key,
            "checks:arg",
            {},
            [],
            {}
        ]))
        .unwrap();
        let receipt = format!("verdict/{event}");
        let cause = format!("occurrence/{event}");
        let grant = format!("grant/{event}");
        c.authorization.reference = grant.clone();
        c.cause.reference = cause.clone();
        c.verdicts.insert(
            "checks:arg".into(),
            Verdict {
                evaluator: "checks/1".into(),
                input: input.clone(),
                passed: true,
                receipt: receipt.clone(),
            },
        );
        let key = "evaluator/checks:arg";
        c.facts.insert(
            key.into(),
            Proof {
                authority: "checks/1".into(),
                reference: receipt.clone(),
            },
        );
        for mismatch in 0..6 {
            let mut wrong = c.clone();
            match mismatch {
                0 => wrong.authorization.authority = "foreign".into(),
                1 => wrong.cause.authority = "foreign".into(),
                2 => wrong.cause.reference = wrong.original.key.clone(),
                3 => wrong.verdicts.get_mut("checks:arg").unwrap().receipt = "other".into(),
                4 => wrong.facts.get_mut(key).unwrap().authority = "other".into(),
                _ => wrong.verdicts.get_mut("checks:arg").unwrap().input = "other".into(),
            }
            assert_eq!(
                submit(&s, &wrong).unwrap_err().code,
                ErrorCode::EvidenceUnknown
            );
            assert_eq!(bytes(&s), before);
        }
        let accepted = submit(&s, &c).unwrap();
        s.record(&accepted);
        let wire = &accepted.events[0].payload;
        assert_eq!(wire["event_kind"], event);
        assert_eq!(
            wire["authority_reference"],
            json!({"kind":"authority","issuer":"lab","issued_id":grant})
        );
        assert_eq!(
            wire["causation_event_id"],
            json!({"kind":"event","issuer":"M71","issued_id":cause})
        );
        assert!(wire["evidence_references"]
            .as_array()
            .unwrap()
            .contains(&json!({"kind":"evidence","issuer":"checks/1","issued_id":receipt})));
        let data: Value = serde_json::from_slice(&bytes(&s)).unwrap();
        let record = data["records"].as_array().unwrap().last().unwrap();
        assert_eq!(
            record["evaluators"]["checks:arg"],
            json!({"evaluator":"checks/1","input":input,"passed":true,"receipt":receipt})
        );
        assert!(record["input"]["payload"]["authority_records"]
            .as_array()
            .unwrap()
            .contains(&json!({"authority":"checks/1","reference":receipt})));
        c.verdicts.get_mut("checks:arg").unwrap().receipt = "replacement".into();
        c.facts.get_mut(key).unwrap().reference = "replacement".into();
        let replay = submit(&s, &c).unwrap();
        assert_eq!(
            replay.instance.0["receipt"]["evidence"][key]["reference"],
            receipt
        );
        assert!(replay.events.is_empty());
        if event == "E505" {
            s.step(Command::Propose, "workflow_reader");
            s.step(Command::Evaluate, "workflow_reader");
            s.step(Command::Decide, "gate_owner");
            s.step(Command::Recover, "run_owner");
        }
    }
}

#[trace("FR-026-AC-7", "FR-026-AC-8")]
#[test]
fn mixed_skill_reloads_the_pinned_standalone_evaluator_only() {
    use crate::runner::{CreateInput, Runner};
    use std::rc::Rc;
    #[derive(Default)]
    struct Module(std::cell::RefCell<Vec<String>>);
    impl crate::js::Peer for Module {
        fn call(&self, op: &str, _: Value) -> Result<Value> {
            self.0.borrow_mut().push(op.into());
            match op {
                "load" => Ok(json!({"names":["local_check"],"module":4})),
                "evaluate" => Ok(json!({"failure":null})),
                _ => panic!("unexpected extension call {op}"),
            }
        }
    }
    let s = Scenario::new();
    let root = s.dir.path();
    skill(root, &definition());
    let mut local = definition();
    local.as_object_mut().unwrap().remove("governance");
    local["name"] = json!("local");
    local["transitions"][1]["invariants"] = json!(["local_check"]);
    std::fs::create_dir_all(root.join("skill/workflows/local")).unwrap();
    std::fs::create_dir_all(root.join("skill/scripts")).unwrap();
    let path = root.join("skill/workflows/local/def.yaml");
    std::fs::write(&path, local.to_string()).unwrap();
    std::fs::write(root.join("skill/scripts/invariants.js"), "").unwrap();
    let module = Rc::new(Module::default());
    let native = || Runner::new(root.into(), Path::new(".")).with_peer(module.clone(), Vec::new());
    let create = |name: &str| {
        native().create(&CreateInput {
            id: Some(name.into()),
            definition_name: Some(name.into()),
            skill_path: Some("skill".into()),
            ..Default::default()
        })
    };
    assert_eq!(
        create("review").error().unwrap().code,
        ErrorCode::EvidenceUnknown
    );
    assert!(module.0.borrow().is_empty());
    assert!(create("local").ok());
    assert_eq!(*module.0.borrow(), ["load"]);
    local["version"] = json!("2");
    std::fs::write(&path, local.to_string()).unwrap();
    assert_eq!(
        native().advance("local", "revise").error().unwrap().code,
        ErrorCode::DefinitionHashMismatch
    );
    assert_eq!(*module.0.borrow(), ["load"]);
    local["version"] = json!("1");
    std::fs::write(&path, local.to_string()).unwrap();
    assert!(native().advance("local", "revise").ok());
    assert_eq!(*module.0.borrow(), ["load", "load", "evaluate"]);
}

#[trace("FR-026-AC-3", "FR-026-AC-7", "FR-026-AC-8")]
#[test]
fn published_governance_format_accepts_the_example_and_rejects_unqualified_names() {
    let doc = include_str!("../../../../spec/functional/FR-026-governed-workflow.md");
    let fragment: Value = serde_json::from_str(
        doc.split("```json")
            .nth(1)
            .unwrap()
            .split("```")
            .next()
            .unwrap(),
    )
    .unwrap();
    let mut d = definition();
    d["governance"] = fragment["governance"].clone();
    d["transitions"].as_array_mut().unwrap().pop();
    assert!(parse_definition(d.clone()).is_ok());
    for bad in 0..7 {
        let mut input = d.clone();
        let g = &mut input["governance"];
        match bad {
            0 => *g = Value::Null,
            1 => g["format"] = json!(2),
            2 => g["participants"] = json!(["author"]),
            3 => g["edges"]["draft->publish"]["human"] = json!("reviewer"),
            4 => g["edges"]["draft->publish"]["human"]["issuer"] = json!(""),
            5 => g["edges"]["draft->publish"]["automatic"] = json!("auto/1"),
            _ => g["edges"]["unknown"] = json!({}),
        }
        assert!(parse_definition(input).is_err());
    }
}

#[trace("FR-026-AC-1", "FR-026-AC-3", "FR-026-AC-6", "FR-026-AC-7")]
#[test]
fn a_denied_decide_is_final_even_if_permission_is_restored() {
    for (to, event) in [("publish", "E286"), ("revise", "E288")] {
        let mut s = Scenario::new();
        s.start();
        s.step(Command::Advance { to: to.into() }, "run_owner");
        s.step(Command::Propose, "workflow_reader");
        s.step(Command::Evaluate, "workflow_reader");
        let before = bytes(&s);
        let mut c = s.offer(Command::Decide, "gate_owner");
        c.permitted = None;
        assert_eq!(submit(&s, &c).unwrap_err().code, ErrorCode::EvidenceUnknown);
        assert_eq!(bytes(&s), before);
        c.permitted = Some(false);
        let rejection = submit(&s, &c).unwrap_err();
        assert_eq!(rejection.code, ErrorCode::WorkflowBlocked);
        let sealed = bytes(&s);
        let journal: Value = serde_json::from_slice(&sealed).unwrap();
        let last = journal["records"].as_array().unwrap().last().unwrap();
        assert_eq!(last["refusal"]["code"], rejection.code.as_str());
        assert!(last["event"].is_null() && last["run"].is_null());
        c.permitted = Some(true);
        let replay = submit(&s, &c).unwrap_err();
        assert_eq!(replay.code, rejection.code);
        assert_eq!(replay.message, rejection.message);
        assert_eq!(replay.details, rejection.details);
        c.original.command = Command::Evaluate;
        assert_eq!(
            submit(&s, &c).unwrap_err().code,
            ErrorCode::WorkflowKeyConflict
        );
        assert_eq!(bytes(&s), sealed);
        let accepted = s.step(Command::Decide, "gate_owner");
        assert_eq!(accepted.events.len(), 1);
        assert_eq!(accepted.events[0].payload["event_kind"], event);
    }
}
