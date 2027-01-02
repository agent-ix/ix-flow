//! End-to-end receipts for cancellation and displacement. Only a proven
//! unowned Proposed/Open projection may outlive the original reservation.
use super::*;

fn submit(s: &mut Scenario, c: Cut) -> ledger::Reply {
    let q = c.original.clone();
    s.lab.register(c, BEFORE);
    let out = execute(&s.store(), &s.lab, &q, None).unwrap_or_else(|e| panic!("{q:?}: {e:?}"));
    s.record(&out);
    out
}
fn bytes(s: &Scenario) -> Vec<u8> {
    std::fs::read(s.dir.path().join("governed.json")).unwrap()
}
fn rejected(s: &Scenario, c: &Cut) -> CoreError {
    let original = bytes(s);
    s.lab.register(c.clone(), BEFORE);
    let error = execute(&s.store(), &s.lab, &c.original, None).unwrap_err();
    assert_eq!(bytes(s), original);
    error
}
fn present(s: &mut Scenario, token: String) -> ledger::Reply {
    let mut c = s.offer(
        Command::Present {
            token: token.clone(),
        },
        "presenter",
    );
    c.presentation = Some((
        principal("person"),
        token,
        vec!["approve".into(), "refuse".into()],
    ));
    submit(s, c)
}
fn commit_other(s: &mut Scenario) {
    use Command::*;
    s.step(
        Advance {
            to: "revise".into(),
        },
        "run_owner",
    );
    s.step(Propose, "workflow_reader");
    s.step(Evaluate, "workflow_reader");
    s.step(Decide, "gate_owner");
    s.step(Observe, "gate_reader");
    let phase = s.step(Commit, "run_owner");
    assert_eq!(phase.instance.0["phase"], "revise");
}
fn release(s: &mut Scenario) {
    let competing = s.offer(
        Command::Advance {
            to: "revise".into(),
        },
        "run_owner",
    );
    assert_eq!(rejected(s, &competing).code, ErrorCode::WorkflowBlocked);
    let mut release = s.offer(Command::Recover, "run_owner");
    let proof = format!("unapplied/{}", s.records["E505"]);
    release.custody = Some(Custody::NeverApplied(proof.clone()));
    let _ = rejected(s, &release);
    release
        .facts
        .get_mut("M71-AdvanceReadback")
        .unwrap()
        .reference = proof;
    let out = submit(s, release);
    assert_eq!(out.instance.0["binding"], "M71-B30");
    assert!(out.events.is_empty());
    let attempt = if out.instance.0["gateState"] == "Open" {
        s.offer(Command::Decide, "gate_owner")
    } else {
        s.offer(Command::Evaluate, "workflow_reader")
    };
    assert_eq!(rejected(s, &attempt).code, ErrorCode::EvidenceUnknown);
}
fn account(s: &mut Scenario, source: &ledger::Reply) -> Cut {
    let mut c = s.offer(Command::Account, "workflow_reader");
    c.original.gate = serde_json::from_value(source.instance.0["gate"].clone()).unwrap();
    c.facts.get_mut("M72-GateBinding").unwrap().reference =
        source.instance.0["receipt"]["id"].as_str().unwrap().into();
    c
}
pub(super) fn staged_account(n: u8) -> (Scenario, Cut) {
    use Command::*;
    let mut s = Scenario::new();
    if n == 17 {
        let mut d = definition();
        d["governance"]["edges"]["draft->publish"]["prerequisites"] = json!([{"seed":"system"}]);
        s.pin = parse_definition(d).unwrap();
    }
    s.start();
    let advance = s.step(
        Advance {
            to: "publish".into(),
        },
        "run_owner",
    );
    let mut source = s.step(Propose, "workflow_reader");
    if n != 17 && n != 18 {
        source = s.step(Evaluate, "workflow_reader");
    }
    if n == 21 || n == 23 {
        source = s.step(Decide, "gate_owner");
        let token = source.instance.0["openGates"][0]["token"]
            .as_str()
            .unwrap()
            .to_owned();
        if n == 23 {
            source = present(&mut s, token);
        }
        s.step(Observe, "gate_reader");
    }
    assert_eq!(
        source.instance.0["records"]["advance"],
        advance.events[0].id
    );
    if matches!(n, 18..=20) {
        release(&mut s);
    }
    if n.is_multiple_of(2) {
        commit_other(&mut s);
    } else {
        s.step(
            Cancel {
                reason: "withdrawn".into(),
            },
            "invoking_controller",
        );
    }
    let c = account(&mut s, &source);
    (s, c)
}

#[trace("FR-026-AC-1", "FR-026-AC-2", "FR-026-AC-3", "FR-026-AC-6")]
#[test]
fn original_sources_survive_only_their_exact_release_or_cancellation() {
    for n in [17, 18, 19, 20, 21, 23] {
        let (mut s, c) = staged_account(n);
        let original: Value = serde_json::from_slice(&bytes(&s)).unwrap();
        let records = original["records"].as_array().unwrap();
        let phase = if n.is_multiple_of(2) { "E285" } else { "E504" };
        let event_count = |name: &str| {
            records
                .iter()
                .filter(|v| v["event"]["payload"]["event_kind"] == name)
                .count()
        };
        assert_eq!(event_count("E505"), if n.is_multiple_of(2) { 2 } else { 1 });
        assert_eq!(event_count(phase), 1);
        assert_eq!(event_count("E286"), usize::from(n == 21 || n == 23));
        assert_eq!(event_count("E287") + event_count("E507"), 0);
        assert_eq!(
            records.iter().filter(|v| v["row"] == "M71-B30").count(),
            usize::from(matches!(n, 18..=20))
        );
        for name in [phase, "M72-GateBinding"] {
            let mut bad = c.clone();
            bad.facts.get_mut(name).unwrap().reference = "foreign".into();
            assert_eq!(rejected(&s, &bad).code, ErrorCode::EvidenceUnknown);
        }
        let out = submit(&mut s, c.clone());
        assert_eq!(out.instance.0["binding"], format!("M72-B{n}"));
        assert!(out.events.is_empty());
        let expected = &out.instance.0["accountedGate"];
        if n.is_multiple_of(2) {
            assert_eq!(expected["state"], "Superseded");
            assert_eq!(expected["gate"]["generation"], 1);
            assert_eq!(
                expected["gate"]["revision"],
                c.original.gate.as_ref().unwrap().revision + 1
            );
            assert_eq!(expected["outcome"], s.records[phase]);
            assert_eq!(out.instance.0["gate"]["generation"], 2);
        } else {
            assert_eq!(out.instance.0["gateState"], "Superseded");
            assert_eq!(out.instance.0["records"]["outcome"], s.records[phase]);
            assert!(expected.is_null());
        }
        let sealed = bytes(&s);
        let replay = execute(&s.store(), &s.lab, &c.original, None).unwrap();
        assert_eq!(replay.instance.0["accountedGate"], *expected);
        assert_eq!(replay.instance.0["replay"], true);
        assert!(replay.events.is_empty());
        let read = s.step(Command::Read, "run_owner");
        if n.is_multiple_of(2) {
            assert_eq!(read.instance.0["gateState"], "AutoAcknowledged");
            assert_eq!(read.instance.0["records"]["phase"], s.records["E285"]);
            assert_eq!(read.instance.0["phase"], "revise");
        } else {
            assert_eq!(read.instance.0["lifecycle"], "Cancelled");
        }
        let mut duplicate = c.clone();
        duplicate.original.key = "another".into();
        assert_eq!(bytes(&s), sealed);
        if n.is_multiple_of(2) {
            assert_eq!(rejected(&s, &duplicate).code, ErrorCode::WorkflowBlocked);
        } else {
            assert_stale(&s, &duplicate);
        }
    }
}

#[trace("FR-026-AC-3", "FR-026-AC-6", "FR-026-AC-8")]
#[test]
fn qualification_readback_joins_accounting_sources_to_reservation_and_disposition() {
    for row in [18, 20, 21, 23] {
        let (mut s, c) = staged_account(row);
        let read_key = c.original.key.clone();
        submit(&mut s, c.clone());
        let journal: serde_json::Value = serde_json::from_slice(&bytes(&s)).unwrap();
        let source_id = &c.facts["M72-GateBinding"].reference;
        let source = journal["records"]
            .as_array()
            .unwrap()
            .iter()
            .find(|record| record["original"] == *source_id)
            .unwrap();
        let reservation = source["run"]["gate"]["original"]["e505"].as_str().unwrap();
        let disposition = if row.is_multiple_of(2) {
            s.records["E285"].clone()
        } else {
            s.records["E504"].clone()
        };
        let request = QualificationReadRequest {
            gate: None,
            receipts: vec![super::qualified_proof(&disposition)],
            accounting_for: vec![super::qualified_proof(reservation)],
            no_phase_commit_for: Vec::new(),
        };
        let runner = super::qualification_runner(&mut s, &read_key, Some(Consumer::Qualification));
        let accounting = runner
            .with_qualification_readback(&request, &row, |_, _, _, readback| {
                assert_eq!(readback.accounting.len(), 1);
                readback.accounting[0].clone()
            })
            .unwrap();
        assert_eq!(accounting.reservation.reference, reservation);
        assert_eq!(accounting.gate.generation, 1);
        assert_eq!(accounting.disposition.event.reference, disposition);
        if row.is_multiple_of(2) {
            assert_eq!(
                accounting.gate_state,
                QualificationAccountingGateState::Superseded
            );
            assert!(accounting.release.is_some());
            assert_eq!(accounting.disposition.gate.as_ref().unwrap().generation, 2);
            assert_ne!(
                accounting
                    .disposition
                    .reservation
                    .as_ref()
                    .unwrap()
                    .reference,
                reservation
            );
        } else {
            assert_eq!(
                accounting.gate_state,
                QualificationAccountingGateState::Superseded
            );
            assert!(accounting.release.is_none());
            assert_eq!(
                accounting
                    .disposition
                    .reservation
                    .as_ref()
                    .unwrap()
                    .reference,
                reservation
            );
        }
    }
}

#[trace("FR-026-AC-3", "FR-026-AC-6", "FR-026-AC-8")]
#[test]
fn qualification_readback_accepts_a_later_displacing_commit_after_multiple_releases() {
    use Command::*;
    let mut s = Scenario::new();
    let mut definition = super::definition();
    definition["phases"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"name":"archive"}));
    definition["transitions"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"from":"draft","to":"archive","defaultGate":"auto"}));
    definition["governance"]["edges"]["draft->archive"] =
        serde_json::json!({"automatic":"automatic/1"});
    s.pin = parse_definition(definition).unwrap();
    s.start();

    s.step(
        Advance {
            to: "publish".into(),
        },
        "run_owner",
    );
    let original_gate = s.step(Propose, "workflow_reader");
    release(&mut s);

    s.step(
        Advance {
            to: "revise".into(),
        },
        "run_owner",
    );
    s.step(Propose, "workflow_reader");
    release(&mut s);

    s.step(
        Advance {
            to: "archive".into(),
        },
        "run_owner",
    );
    s.step(Propose, "workflow_reader");
    s.step(Evaluate, "workflow_reader");
    let latest_gate_key = format!("request/{}", s.sequence + 1);
    let latest_gate = s.step(Decide, "gate_owner");
    s.step(Recover, "run_owner");
    let committed = s.step(Commit, "run_owner");
    let accounting = account(&mut s, &original_gate);
    assert_ne!(accounting.original.key, latest_gate_key);
    let reservation = original_gate.instance.0["records"]["advance"]
        .as_str()
        .unwrap()
        .to_owned();
    let accounting_row = submit(&mut s, accounting);
    assert_eq!(accounting_row.instance.0["binding"], "M72-B18");

    let request = QualificationReadRequest {
        gate: Some(super::qualified_proof(&latest_gate.events[0].id)),
        receipts: vec![
            super::qualified_proof(&s.records["E284"]),
            super::qualified_proof(&latest_gate.events[0].id),
            super::qualified_proof(&committed.events[0].id),
        ],
        accounting_for: vec![super::qualified_proof(&reservation)],
        no_phase_commit_for: Vec::new(),
    };
    let runner =
        super::qualification_runner(&mut s, &latest_gate_key, Some(Consumer::Qualification));
    let receipt = runner
        .with_qualification_readback(&request, &(), |_, _, _, readback| {
            readback.accounting[0].clone()
        })
        .unwrap();
    assert_eq!(receipt.gate.generation, 1);
    assert_eq!(receipt.disposition.gate.as_ref().unwrap().generation, 3);
    assert_eq!(receipt.disposition.event.reference, committed.events[0].id);
}

#[trace("FR-026-AC-2", "FR-026-AC-3", "FR-026-AC-4", "FR-026-AC-6")]
#[test]
fn stale_gate_after_refusal_or_expiry_cannot_be_displaced() {
    use Command::*;
    for expiry in [false, true] {
        let mut s = Scenario::new();
        s.start();
        s.step(
            Advance {
                to: "publish".into(),
            },
            "run_owner",
        );
        let proposed = s.step(Propose, "workflow_reader");
        let open = s.step(Evaluate, "workflow_reader");
        let deferred = s.step(Decide, "gate_owner");
        let token = deferred.instance.0["openGates"][0]["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let mut premature = s.offer(Recover, "run_owner");
        let proof = premature.facts["M71-AdvanceReadback"].reference.clone();
        premature.custody = Some(Custody::NeverApplied(proof));
        // The independently verified E286 prevails over any release request.
        let recovered = submit(&mut s, premature);
        assert_eq!(recovered.instance.0["binding"], "M71-B31");
        let armed = s.step(Arm, "deadline_owner");
        let presented = present(&mut s, token.clone());
        let terminal = if expiry {
            s.step(Due, "deadline_owner")
        } else {
            s.step(
                Refuse {
                    token,
                    reason: "revise".into(),
                },
                "permitted_human",
            )
        };
        let disposition = if expiry { "Expired" } else { "Refused" };
        assert_eq!(terminal.instance.0["gateState"], disposition);
        s.step(Close, "deadline_owner");
        s.step(Observe, "gate_reader");
        commit_other(&mut s);
        for old in [proposed, open, deferred, armed, presented] {
            let c = account(&mut s, &old);
            let failure = rejected(&s, &c);
            assert_eq!(failure.code, ErrorCode::EvidenceUnknown);
            assert_eq!(failure.details["fact"], "current gate revision");
        }
        let journal: Value = serde_json::from_slice(&bytes(&s)).unwrap();
        let records = journal["records"].as_array().unwrap();
        assert!(records
            .iter()
            .all(|r| r["accounted"].is_null() && r["row"] != "M71-B30"));
        let prior = records
            .iter()
            .rev()
            .find(|r| r["run"]["gate"]["compare"]["generation"] == 1)
            .unwrap();
        assert_eq!(prior["run"]["gate"]["state"], disposition);
        assert_eq!(prior["run"]["gate"]["outcome"], terminal.events[0].id);
    }
}

fn assert_stale(s: &Scenario, c: &Cut) {
    s.lab.register(c.clone(), BEFORE);
    let refusal = execute(&s.store(), &s.lab, &c.original, None).unwrap_err();
    assert_eq!(refusal.code, ErrorCode::StateVersionMismatch);
    assert_eq!(refusal.details["current_gate"], json!(s.compare));
    assert_eq!(refusal.details["current_revision"], s.revision);
    let replay = rejected(s, c);
    assert_eq!(replay.code, refusal.code);
    assert_eq!(replay.details, refusal.details);
}

#[trace("FR-026-AC-3", "FR-026-AC-4", "FR-026-AC-5", "FR-026-AC-6")]
#[test]
fn stale_account_after_cancellation_does_not_strand_the_current_timer() {
    use Command::*;
    let mut s = Scenario::new();
    let token = s.defer();
    let armed = s.step(Arm, "deadline_owner");
    let shown = present(&mut s, token);
    s.step(Observe, "gate_reader");
    let cancelled = s.step(
        Cancel {
            reason: "withdrawn".into(),
        },
        "invoking_controller",
    );
    let stale = account(&mut s, &armed);
    assert_stale(&s, &stale);
    let current = account(&mut s, &shown);
    let committed = submit(&mut s, current);
    assert_eq!(committed.instance.0["binding"], "M72-B23");
    assert_eq!(committed.instance.0["gateState"], "Superseded");
    assert_eq!(
        committed.instance.0["records"]["outcome"],
        cancelled.events[0].id
    );
    assert_eq!(committed.instance.0["openGates"], json!([]));
    let close = s.offer(Close, "deadline_owner");
    let closed = submit(&mut s, close.clone());
    assert_eq!(closed.instance.0["binding"], "M72-GateDeadlineClosed");
    let original = bytes(&s);
    let ledger: Value = serde_json::from_slice(&original).unwrap();
    let gate = &ledger["records"].as_array().unwrap().last().unwrap()["run"]["gate"];
    assert_eq!(gate["registration"], armed.instance.0["receipt"]["id"]);
    assert_eq!(gate["closed"], closed.instance.0["receipt"]["id"]);
    assert!(gate["token"].is_null());
    let replay = submit(&mut s, close);
    assert_eq!(replay.instance.0["replay"], true);
    assert_eq!(replay.instance.0["receipt"], closed.instance.0["receipt"]);
    assert_eq!(original, bytes(&s));
}
