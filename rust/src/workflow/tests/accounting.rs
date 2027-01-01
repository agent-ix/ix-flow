//! Store-level checks for delayed inputs. Preserve all historical dispositions.
use super::*;

pub(super) fn staged_account(n: u8) -> (Scenario, Cut) {
    use Command::*;
    let mut s = Scenario::new();
    s.start();
    let advance = s.step(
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
    let mut present = s.offer(
        Present {
            token: token.clone(),
        },
        "presenter",
    );
    present.presentation = Some((
        principal("person"),
        token.clone(),
        vec!["approve".into(), "refuse".into()],
    ));
    s.lab.register(present.clone(), BEFORE);
    let shown = execute(&s.store(), &s.lab, &present.original, None).unwrap();
    s.record(&shown);
    let source = match n {
        17 | 18 => proposed,
        19 | 20 => open,
        21 | 22 => deferred,
        23 | 24 => shown,
        _ => unreachable!(),
    };
    assert_eq!(
        source.instance.0["records"]["advance"],
        advance.events[0].id
    );
    s.step(Observe, "gate_reader");
    if !n.is_multiple_of(2) {
        s.step(
            Cancel {
                reason: "withdrawn".into(),
            },
            "invoking_controller",
        );
    } else {
        s.step(
            Refuse {
                token,
                reason: "revise".into(),
            },
            "permitted_human",
        );
        s.step(Observe, "gate_reader");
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
    let mut c = s.offer(Account, "workflow_reader");
    c.original.gate = serde_json::from_value(source.instance.0["gate"].clone()).unwrap();
    c.facts.get_mut("M72-GateBinding").unwrap().reference =
        source.instance.0["receipt"]["id"].as_str().unwrap().into();
    (s, c)
}

#[trace("FR-026-AC-1", "FR-026-AC-2", "FR-026-AC-3", "FR-026-AC-6")]
#[test]
fn delayed_accounting_joins_original_receipts_without_replacing_the_current_generation() {
    for n in 17..=24 {
        let (mut s, c) = staged_account(n);
        let path = s.dir.path().join("governed.json");
        let before = std::fs::read(&path).unwrap();
        let original: Value = serde_json::from_slice(&before).unwrap();
        let records = original["records"].as_array().unwrap();
        let phase = if n.is_multiple_of(2) { "E285" } else { "E504" };
        assert_eq!(
            records
                .iter()
                .filter(|v| v["event"]["payload"]["event_kind"] == "E505")
                .count(),
            if n.is_multiple_of(2) { 2 } else { 1 }
        );
        assert_eq!(
            records
                .iter()
                .filter(|v| v["event"]["payload"]["event_kind"] == phase)
                .count(),
            1
        );
        for name in [phase, "M72-GateBinding"] {
            let mut bad = c.clone();
            bad.facts.get_mut(name).unwrap().reference = "foreign".into();
            s.lab.register(bad.clone(), BEFORE);
            assert!(execute(&s.store(), &s.lab, &bad.original, None).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
        let q = &c.original;
        s.lab.register(c.clone(), BEFORE);
        let out = execute(&s.store(), &s.lab, q, None).unwrap_or_else(|e| panic!("B{n} {e:?}"));
        assert_eq!(out.instance.0["binding"], format!("M72-B{n}"));
        assert!(out.events.is_empty());
        let expected = &out.instance.0["accountedGate"];
        if n != 23 {
            assert_eq!(expected["state"], "Superseded");
            assert_eq!(expected["gate"]["generation"], 1);
            assert_eq!(
                expected["gate"]["revision"],
                q.gate.as_ref().unwrap().revision + 1
            );
            assert_eq!(expected["outcome"], s.records[phase]);
            assert_eq!(out.instance.0["gate"], json!(s.compare));
        } else {
            assert_eq!(out.instance.0["gateState"], "Superseded")
        }
        let bytes = std::fs::read(&path).unwrap();
        let replay = execute(&s.store(), &s.lab, q, None).unwrap();
        assert_eq!(replay.instance.0["accountedGate"], *expected);
        assert_eq!(replay.instance.0["replay"], true);
        assert!(replay.events.is_empty());
        assert_eq!(bytes, std::fs::read(&path).unwrap());
        let read = s.step(Command::Read, "run_owner");
        if n.is_multiple_of(2) {
            assert_eq!(read.instance.0["gateState"], "AutoAcknowledged");
            assert_eq!(read.instance.0["records"]["phase"], s.records["E285"]);
            assert_eq!(read.instance.0["phase"], "revise");
            assert_eq!(read.instance.0["gate"]["generation"], 2);
            let mut duplicate = c.clone();
            duplicate.original.key = "another".into();
            s.lab.register(duplicate.clone(), BEFORE);
            assert!(execute(&s.store(), &s.lab, &duplicate.original, None).is_err());
        } else {
            assert_eq!(read.instance.0["lifecycle"], "Cancelled");
            let mut duplicate = s.offer(Command::Account, "workflow_reader");
            // Alternate between the current and a displaced receipt of the same E505.
            if n == 23 {
                let prior = records
                    .iter()
                    .find(|r| r["row"] == "M72-admission")
                    .unwrap();
                duplicate.original.gate =
                    serde_json::from_value(prior["run"]["gate"]["compare"].clone()).unwrap();
                duplicate
                    .facts
                    .get_mut("M72-GateBinding")
                    .unwrap()
                    .reference = prior["original"].as_str().unwrap().into();
            }
            s.lab.register(duplicate.clone(), BEFORE);
            assert_eq!(
                execute(&s.store(), &s.lab, &duplicate.original, None)
                    .unwrap_err()
                    .code,
                ErrorCode::WorkflowBlocked
            );
        }
        assert_eq!(bytes, std::fs::read(&path).unwrap());
    }
}
