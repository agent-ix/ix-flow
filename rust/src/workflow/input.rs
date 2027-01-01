//! Local inputs retained with their committed outcomes. These are assembled
//! from the fenced source and original journal, never decoded from CLI flags.
use super::*;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    id: String,
}
fn reference(id: &str) -> Reference {
    Reference { id: id.into() }
}

#[derive(Serialize, Deserialize)]
enum Operation {
    Activate,
    Seed,
    Add,
    Update,
    Link,
    Answer,
    Advance,
    CommitPhase,
    Hold,
    Resume,
    Cancel,
}

#[derive(Serialize, Deserialize)]
enum Decision {
    Automatic,
    Defer,
    Present,
    Approve,
    Refuse,
}

#[derive(Serialize, Deserialize)]
enum Disposition {
    Committed,
    Deferred,
    GateReady,
    DefinitelyNotApplied,
    Refused,
    Expired,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Version {
    value: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Scope {
    run: Reference,
    definition_revision: Reference,
    transition: Reservation,
    run_revision: Version,
    gate: Reference,
    advance: Reference,
    generation: Version,
    gate_revision: Version,
    actor_policy: Reference,
    #[serde(skip_serializing_if = "Option::is_none")]
    deadline: Option<Reference>,
}

#[implements("FR-026-AC-3")]
pub(super) fn binding(r: &Run, policy: &Policy) -> Result<Scope> {
    let g = r.gate()?;
    Ok(Scope {
        run: reference(&r.id),
        definition_revision: reference(&r.definition),
        transition: g.original.clone(),
        run_revision: Version { value: r.revision },
        gate: reference(&format!("{}/{}", r.id, g.compare.generation)),
        advance: reference(&g.original.e505),
        generation: Version {
            value: g.compare.generation,
        },
        gate_revision: Version {
            value: g.compare.revision,
        },
        actor_policy: reference(&policy.revision),
        deadline: g.deadline.as_deref().map(reference),
    })
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Principal {
    issuer: String,
    id: String,
    kind: crate::event::ActorKind,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    id: String,
    revision: String,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", content = "payload", deny_unknown_fields)]
enum Payload {
    #[serde(rename = "M71-RunInput")]
    Run {
        occurred_at: String,
        run: Reference,
        definition_revision: Reference,
        expected_revision: Version,
        original_request: Reference,
        actor: Principal,
        operation: Operation,
        command: Command,
        authority_records: Vec<Proof>,
    },
    #[serde(rename = "M71-AdvanceReadback")]
    Readback {
        occurred_at: String,
        run: Reference,
        definition_revision: Reference,
        expected_revision: Version,
        reservation: Reservation,
        original_request: Reference,
        disposition: Disposition,
        original_records: Vec<Reference>,
    },
    #[serde(rename = "M72-GateDecision")]
    Decision {
        occurred_at: String,
        gate_binding: Scope,
        #[serde(skip_serializing_if = "Option::is_none")]
        required_actor: Option<super::Principal>,
        actor: Principal,
        expected_run_revision: Version,
        expected_gate_revision: Version,
        original_request: Reference,
        decision: Decision,
        receipt_refs: Vec<Proof>,
    },
    #[serde(rename = "M72-GatePrerequisiteEvidence")]
    Prerequisites {
        gate_binding: Scope,
        original_run_record: Reference,
        proof: Vec<Proof>,
        disposition: String,
    },
    #[serde(rename = "M72-GateDeadlineArmed")]
    Arm {
        occurred_at: String,
        gate_binding: Scope,
        deadline: Reference,
        declared_expiry: String,
        policy: Reference,
        registration_receipt: Reference,
    },
    #[serde(rename = "M72-GateDeadlineDue")]
    Due {
        occurred_at: String,
        gate_binding: Scope,
        deadline: Reference,
        declared_expiry: String,
        observed_at: String,
        registration_receipt: Reference,
        clock_authority: Source,
    },
    #[serde(rename = "M72-GateDeadlineClosed")]
    Close {
        occurred_at: String,
        gate_binding: Scope,
        deadline: Reference,
        registration_receipt: Reference,
        committed_outcome: Reference,
        closure_receipt: Reference,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Qualified(Payload);

#[implements("FR-026-AC-1", "FR-026-AC-4", "FR-026-AC-6")]
pub(super) fn qualify(
    ctx: &Context<'_>,
    before: Option<&Run>,
    m: &receipt::Move,
) -> Result<Option<Qualified>> {
    use Command::*;
    let Some(r) = before else { return Ok(None) };
    let q = ctx.request;
    let scope = || binding(r, ctx.policy);
    let actor = Principal {
        issuer: ctx.cut.issuer.clone(),
        id: ctx.cut.principal.clone(),
        kind: ctx.cut.actor,
    };
    let original_request = reference(&q.key);
    let occurred_at = ctx.now.to_owned();
    let evidence = m.evidence.values().cloned().collect();
    let expected_revision = Version { value: q.revision };
    let input = match &q.command {
        Observe | Account | Read | Create | Propose | Recipe { .. } => return Ok(None),
        Evaluate => {
            let g = m.run.gate()?;
            let id = g
                .evaluated
                .as_deref()
                .ok_or_else(|| unknown("original record"))?;
            Payload::Prerequisites {
                gate_binding: scope()?,
                original_run_record: reference(id),
                proof: evidence,
                disposition: if g.missing.is_empty() {
                    "Complete"
                } else {
                    "Missing"
                }
                .into(),
            }
        }
        Decide | Present { .. } | Approve { .. } | Refuse { .. } => {
            let decision = match m.run.gate()?.state {
                GateState::AutoAcknowledged => Decision::Automatic,
                GateState::Deferred => Decision::Defer,
                GateState::AwaitingAcknowledgement => Decision::Present,
                GateState::Acknowledged => Decision::Approve,
                GateState::Refused => Decision::Refuse,
                _ => return Err(unknown("decision")),
            };
            let required_actor = if matches!(decision, Decision::Automatic) {
                None
            } else {
                Some(ctx.human(r)?.clone())
            };
            Payload::Decision {
                occurred_at,
                gate_binding: scope()?,
                required_actor,
                actor,
                expected_run_revision: expected_revision,
                expected_gate_revision: Version {
                    value: r.gate()?.compare.revision,
                },
                original_request,
                decision,
                receipt_refs: evidence,
            }
        }
        Arm | Due | Close => {
            let g = m.run.gate()?;
            let registration = g
                .registration
                .as_deref()
                .ok_or_else(|| unknown("registration"))?;
            let deadline = reference(registration);
            let registration_receipt = reference(registration);
            let declared_expiry = g
                .deadline
                .clone()
                .ok_or_else(|| unknown("declared expiry"))?;
            let gate_binding = scope()?;
            match q.command {
                Arm => Payload::Arm {
                    occurred_at,
                    gate_binding,
                    deadline,
                    declared_expiry,
                    policy: reference(&ctx.policy.revision),
                    registration_receipt,
                },
                Due => {
                    let (id, revision) = g.clock.clone().ok_or_else(|| unknown("clock"))?;
                    Payload::Due {
                        observed_at: occurred_at.clone(),
                        occurred_at,
                        gate_binding,
                        deadline,
                        declared_expiry,
                        registration_receipt,
                        clock_authority: Source { id, revision },
                    }
                }
                _ => Payload::Close {
                    occurred_at,
                    gate_binding,
                    deadline,
                    registration_receipt,
                    committed_outcome: reference(
                        g.outcome.as_deref().ok_or_else(|| unknown("outcome"))?,
                    ),
                    closure_receipt: reference(ctx.id),
                },
            }
        }
        Recover => {
            let p = r
                .pending
                .as_ref()
                .or_else(|| r.committed.as_ref().map(|(p, _)| p))
                .ok_or_else(|| unknown("original E505"))?;
            let mut original_records = vec![reference(&p.e505)];
            let disposition = match m.row.as_str() {
                "M71-B30" => Disposition::DefinitelyNotApplied,
                "M71-B31" | "M71-B35" => Disposition::Deferred,
                "M71-B32" | "M71-B36" => Disposition::GateReady,
                "M71-B33" | "M71-B34" => {
                    let (_, id) = r
                        .committed
                        .as_ref()
                        .ok_or_else(|| unknown("original E285"))?;
                    original_records.push(reference(id));
                    Disposition::Committed
                }
                "M71-B40" | "M71-B42" => Disposition::Refused,
                "M71-B41" | "M71-B43" => Disposition::Expired,
                _ => return Err(unknown("disposition")),
            };
            if let Some(g) = &r.gate {
                original_records
                    .extend(g.deferred.iter().chain(&g.outcome).map(|id| reference(id)));
            }
            Payload::Readback {
                occurred_at,
                run: reference(&r.id),
                definition_revision: reference(&r.definition),
                expected_revision,
                reservation: p.clone(),
                original_request: reference(&p.key),
                disposition,
                original_records,
            }
        }
        command => {
            let operation = match command {
                Activate => Operation::Activate,
                Seed { .. } => Operation::Seed,
                Add { .. } => Operation::Add,
                Update { .. } => Operation::Update,
                Link { .. } => Operation::Link,
                Answer { .. } => Operation::Answer,
                Advance { .. } => Operation::Advance,
                Commit => Operation::CommitPhase,
                Hold { .. } => Operation::Hold,
                Resume { .. } => Operation::Resume,
                Cancel { .. } => Operation::Cancel,
                _ => return Err(unknown("local operation")),
            };
            Payload::Run {
                occurred_at,
                run: reference(&r.id),
                definition_revision: reference(&r.definition),
                expected_revision,
                original_request,
                actor,
                operation,
                command: command.clone(),
                authority_records: evidence,
            }
        }
    };
    Ok(Some(Qualified(input)))
}
