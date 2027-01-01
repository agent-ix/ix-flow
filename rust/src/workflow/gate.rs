//! M72. A decision only settles one gate. It cannot write a phase.
use super::*;
use crate::event::{ActorKind, EventKind};
use receipt::Move;
use selection::Binding;

/// A route grants no catalogue authority. The caller must supply confirmed
/// evidence from the same execution scope to consume a human gate.
#[derive(PartialEq, Eq)]
pub(crate) enum Route {
    Automatic,
    Defer,
    Consume,
}

#[implements("FR-026-AC-3", "FR-026-AC-8")]
fn route(mode: GateMode, confirmed: bool) -> Route {
    match (mode, confirmed) {
        (GateMode::Hitl, true) => Route::Consume,
        (GateMode::Hitl, false) => Route::Defer,
        _ => Route::Automatic,
    }
}

#[implements("FR-026-AC-3", "FR-026-AC-8")]
pub(crate) fn matches_reference(current: Option<&str>, offered: &str) -> bool {
    !offered.is_empty() && current == Some(offered)
}

#[implements("FR-026-AC-8")]
pub(crate) fn local_gate(
    mode: GateMode,
    edge: &crate::definition::Transition,
    record: Option<&Value>,
) -> Result<Route> {
    if record.is_some_and(|g| {
        g["transitionKey"] != edge.key()
            || g["from"] != edge.from
            || g["to"] != edge.to
            || g["token"].as_str().is_none_or(str::is_empty)
    }) {
        return Err(error(ErrorCode::GateTokenInvalid));
    }
    Ok(route(mode, record.is_some()))
}

#[implements("FR-026-AC-2", "FR-026-AC-3")]
pub(super) fn consumable(mode: GateMode, g: &Gate, p: &Reservation) -> bool {
    matches!(
        (route(mode, g.state == GateState::Acknowledged), g.state),
        (Route::Consume, GateState::Acknowledged) | (Route::Automatic, GateState::AutoAcknowledged)
    ) && g.outcome.is_some()
        && g.outcome == p.observed
}

impl Context<'_> {
    #[implements("FR-026-AC-3", "FR-026-AC-7")]
    pub(super) fn human(&self, r: &Run) -> Result<&Principal> {
        let p = r.pending()?;
        self.edge(&p.from, &p.to)?
            .1
            .human
            .as_ref()
            .ok_or_else(|| unknown("human policy"))
    }
}

#[implements("FR-026-AC-3")]
pub(super) fn shortages(ctx: &Context<'_>, r: &Run) -> Result<BTreeSet<Prerequisite>> {
    let p = r.pending()?;
    let (_, rule) = ctx.edge(&p.from, &p.to)?;
    let mut missing = BTreeSet::new();
    for need in &rule.prerequisites {
        let satisfied = match need {
            Prerequisite::Seed(name) => r.items.get(name).is_some_and(|list| !list.is_empty()),
            Prerequisite::Link { .. } => r.links.contains(need),
            Prerequisite::Interview(name) => {
                run::interview_missing(&ctx.pinned.def, r, name)?.is_empty()
            }
        };
        if !satisfied {
            missing.insert(need.clone());
        }
    }
    Ok(missing)
}

fn active(s: GateState) -> bool {
    matches!(s, GateState::Deferred | GateState::AwaitingAcknowledgement)
}

#[implements("FR-026-AC-4")]
fn check_clock(ctx: &Context<'_>, g: &Gate) -> Result<()> {
    if g.deadline.is_some()
        && (g.clock != ctx.cut.clock
            || !g
                .clock
                .as_ref()
                .is_some_and(|(id, version)| !id.is_empty() && !version.is_empty()))
    {
        return Err(unknown("M72-DeadlineClockAuthority"));
    }
    Ok(())
}

#[implements("FR-026-AC-3")]
pub(super) fn account(r: &Run, g: &mut Gate) -> Result<u8> {
    use GateState::*;
    if matches!(g.state, Acknowledged | AutoAcknowledged) {
        if r.committed.as_ref().is_some_and(|(p, id)| {
            !id.is_empty()
                && p.same(&g.original)
                && p.observed.is_some()
                && p.observed == g.outcome
                && r.phase == p.to
        }) {
            return Ok(if g.state == Acknowledged { 25 } else { 26 });
        }
        return Err(blocked());
    }
    let base = match g.state {
        Proposed => 17,
        Open => 19,
        Deferred => 21,
        AwaitingAcknowledgement => 23,
        _ => return Err(blocked()),
    };
    let unapplied =
        r.pending.is_none() && matches!(g.state, Proposed | Open) && r.gate.as_ref() == Some(g);
    let n = if r.state == State::Cancelled
        && r.cancellation.is_some()
        && (r.current_gate().is_ok() || unapplied)
    {
        g.outcome = r.cancellation.clone();
        base
    } else if let Some((other, id)) = r.committed.as_ref().filter(|(p, id)| {
        matches!(g.state, Proposed | Open)
            && g.deferred.is_none()
            && g.outcome.is_none()
            && !id.is_empty()
            && p.generation > g.compare.generation
            && p.from == g.original.from
            && p.to != g.original.to
            && p.to == r.phase
            && p.e505 != g.original.e505
    }) {
        if other.predecessor < g.original.predecessor {
            return Err(blocked());
        }
        g.outcome = Some(id.clone());
        base + 1
    } else {
        return Err(unknown("E504 or displacing E285"));
    };
    g.token = None;
    g.state = Superseded;
    Ok(n)
}

#[implements("FR-026-AC-3", "FR-026-AC-4", "FR-026-AC-5", "FR-026-AC-7")]
pub(super) fn transition(ctx: &Context<'_>, before: &Run) -> Result<Move> {
    use Command::*;
    use GateState::*;
    let mut r = before.clone();
    let q = ctx.request;
    if matches!(q.command, Propose) {
        ctx.require("workflow_reader")?;
        if let Some(g) = &r.gate {
            if r.state != State::Cancelled
                && (active(g.state) || matches!(g.state, Proposed | Open))
            {
                r.current_gate()?;
                return ctx.movement(r, "read".into(), None);
            }
            return Err(blocked());
        }
        if r.state != State::Advancing {
            return Err(blocked());
        }
        let p = r.pending()?;
        if p.e505.is_empty() || p.from != r.phase || p.predecessor >= r.revision {
            return Err(unknown("E505"));
        }
        let g = Gate {
            compare: Compare {
                advance: p.key.clone(),
                generation: p.generation,
                revision: 0,
            },
            state: Proposed,
            original: p.clone(),
            token: None,
            deferred: None,
            presented: None,
            outcome: None,
            deadline: None,
            clock: None,
            registration: None,
            closed: None,
            evaluated: None,
            missing: shortages(ctx, &r)?,
        };
        r.gate = Some(g);
        return ctx.movement(r, "M72-admission".into(), None);
    }
    if matches!(q.command, Arm | Close) {
        let mut g = r.gate()?.clone();
        ctx.require("deadline_owner")?;
        let row = match q.command {
            Arm if active(g.state)
                && g.deadline.is_some()
                && g.deferred.is_some()
                && g.registration.is_none()
                && !matches!(r.state, State::Cancelled | State::Completed) =>
            {
                r.current_gate()?;
                check_clock(ctx, &g)?;
                g.registration = Some(ctx.id.into());
                "M72-GateDeadlineArmed"
            }
            Close
                if !active(g.state)
                    && g.outcome.is_some()
                    && g.registration.is_some()
                    && g.closed.is_none() =>
            {
                g.closed = Some(ctx.id.into());
                "M72-GateDeadlineClosed"
            }
            _ => return Err(blocked()),
        };
        g.compare.revision = bump(g.compare.revision)?;
        r.gate = Some(g);
        return ctx.movement(r, row.into(), None);
    }
    selection::resolve(
        ctx,
        before,
        selection::gate_rows(before, &q.command),
        Binding::gate,
        propose(ctx, before),
    )
}

#[implements("FR-026-AC-3", "FR-026-AC-4", "FR-026-AC-7")]
fn propose(ctx: &Context<'_>, before: &Run) -> Result<selection::Proposal> {
    use Command::*;
    use EventKind::*;
    use GateState::*;
    let q = ctx.request;
    let mut r = before.clone();
    let mut g = before.gate()?.clone();
    if !matches!(q.command, Account | Close) {
        if matches!(q.command, Approve { .. } | Refuse { .. })
            && (!active(g.state) || r.state == State::Cancelled)
        {
            return Err(error(ErrorCode::GateTokenInvalid));
        }
        if matches!(r.state, State::Cancelled | State::Completed) {
            return Err(blocked());
        }
        r.current_gate()?;
    }
    let (edge, rule) = ctx.edge(&g.original.from, &g.original.to)?;
    let (n, event) = match &q.command {
        Evaluate if g.state == Proposed => {
            let p = r.pending()?;
            let (src, id) = p.supplemental.as_ref().map_or(
                ("phase.advance_requested", p.e505.as_str()),
                |(name, id)| (name.as_str(), id.as_str()),
            );
            if g.evaluated.as_deref() == Some(id) {
                return Err(blocked());
            }
            g.missing = shortages(ctx, &r)?;
            let missing = !g.missing.is_empty();
            let n = match src {
                "phase.advance_requested" if !missing => 1,
                "item.system_seeded" => 2 + u8::from(missing),
                "items.linked" => 4 + u8::from(missing),
                "interview.answers_recorded" => 6 + u8::from(missing),
                _ => return Err(blocked()),
            };
            g.evaluated = Some(id.into());
            if !missing {
                g.state = Open
            }
            (n, None)
        }
        Decide if g.state == Open => {
            if !shortages(ctx, &r)?.is_empty() {
                return Err(blocked());
            }
            if route(edge.default_gate, false) == Route::Defer {
                ctx.human(&r)?;
                g.deadline = rule.deadline.clone();
                if g.deadline.is_some() {
                    g.clock = ctx.cut.clock.clone();
                    check_clock(ctx, &g)?
                }
                g.token = Some(ctx.gate_reference.into());
                g.deferred = Some(ctx.id.into());
                g.state = Deferred;
                (9, Some(GateDeferred))
            } else {
                if ctx.cut.automatic.is_none() || rule.automatic != ctx.cut.automatic {
                    return Err(unknown("automatic rule"));
                }
                g.outcome = Some(ctx.id.into());
                g.state = AutoAcknowledged;
                (8, Some(GateAutoAcked))
            }
        }
        Present { token } | Approve { token } | Refuse { token, .. } => {
            if !active(g.state) || !matches_reference(g.token.as_deref(), token) {
                return Err(error(ErrorCode::GateTokenInvalid));
            }
            check_clock(ctx, &g)?;
            if g.deadline.as_deref().is_some_and(|d| ctx.now >= d) {
                return Err(error(ErrorCode::GateTokenInvalid));
            }
            let required = ctx.human(&r)?;
            if matches!(q.command, Present { .. }) {
                let Some((recipient, reference, actions)) = &ctx.cut.presentation else {
                    return Err(unknown("presentation"));
                };
                if g.state != Deferred
                    || recipient != required
                    || reference != token
                    || actions != &["approve", "refuse"]
                {
                    return Err(blocked());
                }
                g.presented = Some(ctx.id.into());
                g.state = AwaitingAcknowledgement;
                (10, Some(GatePresented))
            } else {
                let human = ctx
                    .cut
                    .human
                    .as_ref()
                    .ok_or_else(|| unknown("human response"))?;
                if ctx.cut.actor != ActorKind::Human
                    || &ctx.cut.identity() != required
                    || human != required
                    || ctx.cut.role != "permitted_human"
                {
                    return Err(error(ErrorCode::GateTokenInvalid));
                }
                let shown = g.state == AwaitingAcknowledgement;
                let n = if let Refuse { reason, .. } = &q.command {
                    if reason.trim().is_empty() {
                        return Err(blocked());
                    }
                    g.state = Refused;
                    12
                } else {
                    g.state = Acknowledged;
                    11
                };
                g.outcome = Some(ctx.id.into());
                (if shown { n + 3 } else { n }, Some(GateAcknowledged))
            }
        }
        Due if active(g.state) => {
            check_clock(ctx, &g)?;
            if g.registration.is_none()
                || g.closed.is_some()
                || !g.deadline.as_deref().is_some_and(|d| ctx.now >= d)
            {
                return Err(blocked());
            }
            let n = if g.state == Deferred { 13 } else { 16 };
            g.state = Expired;
            g.token = None;
            g.outcome = Some(ctx.id.into());
            (n, Some(GateExpired))
        }
        Account => (account(&r, &mut g)?, None),
        _ => return Err(blocked()),
    };
    if n < 25 {
        g.compare.revision = bump(g.compare.revision)?
    }
    r.gate = Some(g);
    Ok((r, n, event))
}
