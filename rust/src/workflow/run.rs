//! M71 owns the declared phase and the original reservation.
use super::*;
use crate::event::{ActorKind, EventKind};
use crate::invariants::{completeness, validate_answers};
use receipt::Move;
use selection::Binding;

pub(super) fn item_id(item: &Map<String, Value>) -> Result<&str> {
    item.get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| error(ErrorCode::ItemIdRequired))
}

#[implements("FR-026-AC-5")]
pub(super) fn settled(c: &Cut) -> bool {
    matches!(&c.custody, Some(Custody::Settled(x)) if !x.is_empty())
}

#[implements("FR-026-AC-2", "FR-026-AC-8")]
pub(crate) fn edge<'a>(
    def: &'a Definition,
    from: &str,
    to: &str,
) -> Option<&'a crate::definition::Transition> {
    def.transitions
        .iter()
        .find(|e| e.from == from && e.to == to)
}

#[implements("FR-026-AC-2")]
pub(super) fn admit(ctx: &Context<'_>) -> Result<Move> {
    ctx.require("run_owner")?;
    if ctx.request.revision != 0 || ctx.request.gate.is_some() {
        return Err(error(ErrorCode::StateVersionMismatch));
    }
    let run = Run {
        id: ctx.request.run.clone(),
        invocation: ctx.cut.invocation.clone(),
        definition: ctx.pinned.content_hash.clone(),
        assignment: ctx.cut.assignment.clone(),
        revision: 0,
        state: State::Created,
        phase: ctx.pinned.def.initial_phase.clone(),
        generation: 0,
        gate: None,
        pending: None,
        hold: None,
        obligation: None,
        missing: Vec::new(),
        items: BTreeMap::new(),
        links: BTreeSet::new(),
        answers: BTreeMap::new(),
        committed: None,
        cancellation: None,
    };
    ctx.movement(
        run,
        "M71-admission".into(),
        Some(EventKind::WorkflowCreated),
    )
}

#[implements("FR-026-AC-2")]
pub(super) fn interview_missing(def: &Definition, r: &Run, name: &str) -> Result<Vec<String>> {
    let interview = def
        .interviews
        .as_ref()
        .and_then(|all| all.get(name))
        .ok_or_else(|| unknown("interview"))?;
    if interview.completeness_rule.starts_with("custom_invariant:") {
        return Err(unknown("custom interview evaluator"));
    }
    let empty = Map::new();
    let answers = r.answers.get(name).unwrap_or(&empty);
    validate_answers(interview, answers)?;
    Ok(match completeness(interview, answers) {
        Ok(()) => Vec::new(),
        Err((keys, _, _)) if keys.is_empty() => {
            vec![format!("{name}:{}", interview.completeness_rule)]
        }
        Err((keys, _, _)) => keys.into_iter().map(|k| format!("{name}:{k}")).collect(),
    })
}

#[implements("FR-026-AC-2", "FR-026-AC-6", "FR-026-AC-7")]
pub(super) fn verify_verdict(
    evidence: &BTreeMap<String, Proof>,
    name: &str,
    v: &Verdict,
) -> Result<()> {
    if evidence
        .get(&format!("evaluator/{name}"))
        .is_none_or(|source| {
            source.authority != v.evaluator
                || source.reference != v.receipt
                || v.receipt.trim().is_empty()
        })
    {
        return Err(unknown(name));
    }
    Ok(())
}

#[implements("FR-026-AC-2", "FR-026-AC-7")]
fn requirements(ctx: &Context<'_>, r: &Run, to: &str) -> Result<Vec<String>> {
    let (transition, rule) = ctx.edge(&r.phase, to)?;
    let mut missing = Vec::new();
    let mut used = BTreeSet::new();
    for reference in &transition.invariants {
        let evaluator = rule
            .evaluators
            .get(reference)
            .ok_or_else(|| unknown(reference))?;
        if let Some(name) = reference.strip_prefix("interview.complete:") {
            if evaluator == "ix-flow/interview.complete@1" {
                missing.extend(interview_missing(&ctx.pinned.def, r, name)?);
                continue;
            }
        }
        // Only the data projection is eligible for an enrolled owner verdict.
        let expected = digest(&(
            &r.id,
            r.revision,
            &r.definition,
            &r.phase,
            to,
            &ctx.request.key,
            reference,
            &r.items,
            &r.links,
            &r.answers,
        ))?;
        let v = ctx
            .cut
            .verdicts
            .get(reference)
            .filter(|v| v.evaluator == *evaluator && v.input == expected && !v.receipt.is_empty())
            .ok_or_else(|| unknown(reference))?;
        verify_verdict(&ctx.cut.facts, reference, v)?;
        used.insert(reference);
        if !v.passed {
            return Err(error(ErrorCode::TransitionInvariantFailed));
        }
    }
    if used.len() != ctx.cut.verdicts.len() {
        return Err(unknown("unscoped verdict"));
    }
    Ok(missing)
}

#[implements("FR-026-AC-2", "FR-026-AC-3")]
fn change(ctx: &Context<'_>, r: &mut Run) -> Result<(u8, EventKind)> {
    let def = &ctx.pinned.def;
    let cmd = &ctx.request.command;
    let proposed = r.state == State::Advancing;
    let allowed = |prerequisite: &Prerequisite| -> Result<()> {
        if proposed {
            let g = r.current_gate()?;
            if g.state != GateState::Proposed
                || !g.missing.contains(prerequisite)
                || r.pending()?
                    .supplemental
                    .as_ref()
                    .is_some_and(|(_, id)| g.evaluated.as_ref() != Some(id))
            {
                return Err(blocked());
            }
        }
        Ok(())
    };
    if matches!(cmd, Command::Seed { .. }) {
        if ctx.cut.actor != ActorKind::Service {
            return Err(error(ErrorCode::SystemOwnedItemHostRequired));
        }
    } else if !ctx.policy.participants.contains(&ctx.cut.identity()) {
        return Err(blocked());
    }
    let result = match cmd {
        Command::Seed { kind, item } | Command::Add { kind, item } => {
            let seed = matches!(cmd, Command::Seed { .. });
            if !def.item_schemas.contains_key(kind) || def.is_system_owned(kind) != seed {
                return Err(blocked());
            }
            let id = item_id(item)?;
            let row = match (r.state, seed) {
                (State::Created, true) if ctx.policy.bootstrap.as_ref() == Some(kind) => 1,
                (State::Created, false) if ctx.policy.bootstrap.is_none() => 2,
                (State::Active, false) => 4,
                (State::AwaitingInput, false) => 7,
                (State::Advancing, true) => {
                    allowed(&Prerequisite::Seed(kind.clone()))?;
                    37
                }
                _ => return Err(blocked()),
            };
            if r.items.values().any(|items| items.contains_key(id))
                || seed && r.items.get(kind).is_some_and(|items| !items.is_empty())
            {
                return Err(error(ErrorCode::ItemAlreadyExists));
            }
            r.items
                .entry(kind.clone())
                .or_default()
                .insert(id.into(), item.clone());
            if r.state == State::Created {
                r.state = State::Active
            }
            (
                row,
                if seed {
                    EventKind::ItemSystemSeeded
                } else {
                    EventKind::ItemAdded
                },
            )
        }
        Command::Update { kind, id, patch } => {
            if !def.item_schemas.contains_key(kind) || def.is_system_owned(kind) {
                return Err(blocked());
            }
            let row = match r.state {
                State::Active => 5,
                State::AwaitingInput => 8,
                _ => return Err(blocked()),
            };
            let item = r
                .items
                .get_mut(kind)
                .and_then(|items| items.get_mut(id))
                .ok_or_else(|| error(ErrorCode::ItemNotFound))?;
            item.extend(patch.clone());
            item.insert("id".into(), Value::from(id.clone()));
            (row, EventKind::ItemUpdated)
        }
        Command::Link {
            kind,
            source,
            target,
        } => {
            if !def.link_schemas.contains_key(kind)
                || ![source, target]
                    .iter()
                    .all(|id| r.items.values().any(|items| items.contains_key(*id)))
            {
                return Err(blocked());
            }
            let link = Prerequisite::Link {
                kind: kind.clone(),
                source: source.clone(),
                target: target.clone(),
            };
            allowed(&link)?;
            let row = match r.state {
                State::Active => 6,
                State::AwaitingInput => 9,
                State::Advancing => 38,
                _ => return Err(blocked()),
            };
            if !r.links.insert(link) {
                return Err(blocked());
            }
            (row, EventKind::ItemsLinked)
        }
        Command::Answer { interview, answers } => {
            let declaration = def
                .interviews
                .as_ref()
                .and_then(|all| all.get(interview))
                .ok_or_else(|| error(ErrorCode::InterviewIdUnknown))?;
            if def.is_system_owned(&declaration.item_type) || answers.is_empty() {
                return Err(blocked());
            }
            validate_answers(declaration, answers)?;
            allowed(&Prerequisite::Interview(interview.clone()))?;
            if !proposed
                && (r.state != State::AwaitingInput
                    || !r
                        .missing
                        .iter()
                        .any(|k| k.starts_with(&format!("{interview}:"))))
            {
                return Err(blocked());
            }
            r.answers
                .entry(interview.clone())
                .or_default()
                .extend(answers.clone());
            let row = if proposed {
                39
            } else {
                r.missing = requirements(
                    ctx,
                    r,
                    r.obligation
                        .as_deref()
                        .ok_or_else(|| unknown("input obligation"))?,
                )?;
                if r.missing.is_empty() {
                    r.state = State::Active;
                    r.obligation = None;
                    12
                } else {
                    13
                }
            };
            (row, EventKind::AnswersRecorded)
        }
        _ => return Err(blocked()),
    };
    if proposed {
        let p = r.pending.as_mut().ok_or_else(|| unknown("E505"))?;
        p.supplemental = Some((result.1.as_str().into(), ctx.id.into()));
    }
    Ok(result)
}

#[implements("FR-026-AC-2", "FR-026-AC-6")]
fn recover(ctx: &Context<'_>, r: &mut Run) -> Result<u8> {
    let resumed = r.state == State::Active;
    if !matches!(r.state, State::Advancing | State::Active | State::Completed) {
        return Err(blocked());
    }
    if let Some((p, _)) = &r.committed {
        if r.pending.as_ref().is_some_and(|x| x.same(p))
            || r.pending.is_none() && r.gate.as_ref().is_some_and(|g| g.original.same(p))
        {
            let terminal = ctx
                .pinned
                .def
                .phases
                .iter()
                .find(|phase| phase.name == p.to)
                .ok_or_else(|| unknown("phase"))?
                .terminal;
            r.phase = p.to.clone();
            r.state = if terminal {
                State::Completed
            } else {
                State::Active
            };
            r.pending = None;
            return Ok(if terminal { 34 } else { 33 });
        }
    }
    let p = r.pending()?;
    if !resumed
        && r.state == State::Advancing
        && p.observed.is_none()
        && r.gate.as_ref().is_none_or(|g| {
            matches!(g.state, GateState::Proposed | GateState::Open)
                && r.current_gate().is_ok()
                && g.deferred.is_none()
                && g.outcome.is_none()
        })
        && matches!(&ctx.cut.custody,Some(Custody::NeverApplied(proof)) if !proof.trim().is_empty()
            && ctx.cut.facts.get("M71-AdvanceReadback").is_some_and(|readback| &readback.reference==proof))
    {
        r.pending = None;
        r.state = State::Active;
        return Ok(30);
    }
    let gate = r.current_gate()?;
    if p.predecessor >= r.revision {
        return Err(unknown("original advance"));
    }
    let (n, next) = match gate.state {
        GateState::Deferred | GateState::AwaitingAcknowledgement
            if gate.deferred.is_some() && gate.token.is_some() && ctx.cut.read_token =>
        {
            (if resumed { 35 } else { 31 }, State::AwaitingGate)
        }
        GateState::Acknowledged | GateState::AutoAcknowledged if gate.outcome.is_some() => {
            (if resumed { 36 } else { 32 }, State::Advancing)
        }
        GateState::Refused
            if gate.deferred.is_some() && gate.outcome.is_some() && settled(ctx.cut) =>
        {
            (if resumed { 40 } else { 42 }, State::Active)
        }
        GateState::Expired
            if gate.deferred.is_some()
                && gate.outcome.is_some()
                && gate.registration.is_some()
                && settled(ctx.cut) =>
        {
            (if resumed { 41 } else { 43 }, State::Active)
        }
        _ => return Err(unknown("advance readback")),
    };
    if next == State::Active {
        r.pending = None
    } else {
        let receipt = gate.outcome.clone().or_else(|| gate.deferred.clone());
        if !resumed && p.observed.is_some() && p.observed == receipt {
            return Err(blocked());
        }
        if let Some(p) = &mut r.pending {
            p.observed = receipt
        }
    }
    r.state = next;
    Ok(n)
}

#[implements("FR-026-AC-2", "FR-026-AC-5")]
pub(super) fn transition(ctx: &Context<'_>, before: &Run) -> Result<Move> {
    selection::resolve(
        ctx,
        before,
        selection::run_rows(before, &ctx.request.command),
        Binding::run,
        propose(ctx, before),
    )
}

#[implements("FR-026-AC-2", "FR-026-AC-5")]
fn propose(ctx: &Context<'_>, before: &Run) -> Result<selection::Proposal> {
    use Command::*;
    use EventKind::*;
    let mut r = before.clone();
    let q = ctx.request;
    if r.state == State::Active
        && r.pending.is_some()
        && !matches!(q.command, Recover | Cancel { .. })
    {
        return Err(unknown("resume readback"));
    }
    let (n, event) = match &q.command {
        Activate if r.state == State::Created && ctx.policy.bootstrap.is_none() => {
            r.state = State::Active;
            (3, None)
        }
        Seed { .. } | Add { .. } | Update { .. } | Link { .. } | Answer { .. } => {
            let (n, event) = change(ctx, &mut r)?;
            (n, Some(event))
        }
        Advance { to } if r.state == State::Active && r.pending.is_none() => {
            let missing = requirements(ctx, &r, to)?;
            if !missing.is_empty() {
                r.state = State::AwaitingInput;
                r.obligation = Some(to.clone());
                r.missing = missing;
                (11, None)
            } else {
                if r.gate
                    .as_ref()
                    .is_some_and(|g| g.registration.is_some() && g.closed.is_none())
                {
                    return Err(unknown("deadline closure"));
                }
                r.generation = bump(r.generation)?;
                r.pending = Some(Reservation {
                    key: q.key.clone(),
                    from: r.phase.clone(),
                    to: to.clone(),
                    predecessor: r.revision,
                    e505: ctx.id.into(),
                    generation: r.generation,
                    observed: None,
                    supplemental: None,
                });
                r.state = State::Advancing;
                r.gate = None;
                r.obligation = None;
                r.missing.clear();
                (10, Some(AdvanceRequested))
            }
        }
        Commit if r.state == State::Advancing => {
            let g = r.current_gate()?;
            let p = r.pending()?.clone();
            let (edge, _) = ctx.edge(&r.phase, &p.to)?;
            if !gate::consumable(edge.default_gate, g, &p) || !settled(ctx.cut) {
                return Err(unknown("terminal gate or execution evidence"));
            }
            if !requirements(ctx, &r, &p.to)?.is_empty() {
                return Err(blocked());
            }
            let terminal = ctx
                .pinned
                .def
                .phases
                .iter()
                .find(|phase| phase.name == p.to)
                .ok_or_else(|| unknown("phase"))?
                .terminal;
            r.phase = p.to.clone();
            r.committed = Some((p, ctx.id.into()));
            r.pending = None;
            r.state = if terminal {
                State::Completed
            } else {
                State::Active
            };
            (if terminal { 16 } else { 15 }, Some(PhaseAdvanced))
        }
        Observe => {
            let g = r.current_gate()?;
            let (n, next) = match (r.state, g.state) {
                (State::Advancing, GateState::AutoAcknowledged) => (14, State::Advancing),
                (State::Advancing, GateState::Deferred | GateState::AwaitingAcknowledgement)
                    if ctx.cut.read_token =>
                {
                    (17, State::AwaitingGate)
                }
                (State::AwaitingGate, GateState::Acknowledged) => (18, State::Advancing),
                (State::AwaitingGate, GateState::Refused) => (19, State::Active),
                (State::AwaitingGate, GateState::Expired) if g.registration.is_some() => {
                    (20, State::Active)
                }
                _ => return Err(blocked()),
            };
            let receipt = g
                .outcome
                .clone()
                .or_else(|| g.deferred.clone())
                .ok_or_else(|| unknown("gate receipt"))?;
            if next == State::Active {
                r.pending = None
            } else if let Some(p) = &mut r.pending {
                if p.observed.as_ref() == Some(&receipt) {
                    return Err(blocked());
                }
                p.observed = Some(receipt)
            }
            r.state = next;
            (n, None)
        }
        Hold { cause, condition } if !cause.trim().is_empty() && !condition.trim().is_empty() => {
            let n = match r.state {
                State::Active => 21,
                State::AwaitingInput => 22,
                State::AwaitingGate => 23,
                _ => return Err(blocked()),
            };
            r.hold = Some((q.key.clone(), ctx.cut.identity(), condition.clone()));
            r.state = State::Held;
            (n, Some(WorkflowHeld))
        }
        Resume { hold } if r.state == State::Held => {
            let (key, owner, condition) =
                r.hold.as_ref().ok_or_else(|| unknown("original hold"))?;
            if hold != key
                || (&ctx.cut.identity() != owner && ctx.cut.delegate_for.as_ref() != Some(owner))
                || ctx.cut.cleared.as_ref() != Some(condition)
            {
                return Err(blocked());
            }
            r.hold = None;
            r.state = State::Active;
            (24, Some(WorkflowResumed))
        }
        Cancel { reason } if !reason.trim().is_empty() => {
            let n = match r.state {
                State::Created => 25,
                State::Active => 26,
                State::AwaitingInput => 27,
                State::AwaitingGate => 28,
                State::Held => 29,
                State::Advancing => {
                    let g = r.current_gate()?;
                    if g.state != GateState::Proposed
                        || g.missing.is_empty()
                        || gate::shortages(ctx, &r)? != g.missing
                    {
                        return Err(blocked());
                    }
                    44
                }
                _ => return Err(blocked()),
            };
            if !settled(ctx.cut)
                && !(n != 44
                    && matches!(&ctx.cut.custody,Some(Custody::Retained(owner,disposition)) if !owner.is_empty()&&!disposition.is_empty()))
            {
                return Err(if r.pending.is_some() {
                    error(ErrorCode::WorkflowControlCustodyPending)
                } else {
                    unknown("original effect custody")
                });
            }
            r.state = State::Cancelled;
            r.cancellation = Some(ctx.id.into());
            (n, Some(WorkflowCancelled))
        }
        Recover => (recover(ctx, &mut r)?, None),
        _ => return Err(blocked()),
    };
    if !matches!(n, 33 | 34) {
        r.revision = bump(r.revision)?
    }
    Ok((r, n, event))
}
