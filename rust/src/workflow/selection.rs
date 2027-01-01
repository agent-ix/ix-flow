//! FR-020 selection and per-clause ownership, independent of command parsing.
use super::*;

pub(super) const MODEL: &str = "309dd27211f4ec87f6e58abad1b330b40067036a";
pub(super) const COMMON: &str = "aba3ce767b18eb268c1bbbb18876d9297d0da7a9";
pub(super) const CONTRACT: &str = "ix://agent-ix/dev-team/FR-020";

const R: &str = "M71-RunBinding";
const G: &str = "M72-GateBinding";
const I: &str = "M71-RunInput";
const B: &str = "M71-AdvanceReadback";
const C: &str = "M71-RunControlPolicy";
const D: &str = "M72-GateDecision";
const P: &str = "M72-GatePrerequisiteEvidence";
const CLOCK: &str = "M72-DeadlineClockAuthority";

#[derive(Debug, Clone, Copy)]
pub(super) struct Binding {
    pub owner: &'static str,
    pub number: u8,
    pub guard: &'static str,
    pub actor: &'static str,
    pub facts: &'static [&'static str],
}

impl Binding {
    pub fn id(self) -> String {
        format!("{}-B{:02}", self.owner, self.number)
    }
    #[implements("FR-026-AC-1", "FR-026-AC-2")]
    pub fn run(n: u8) -> Result<Self> {
        let (guard, actor, facts): (_, _, &'static [&'static str]) = match n {
            1 => ("GSystemSeed", "trusted_host", &[R, I]),
            2 | 4 | 7 => ("GItemAdd", "participant", &[R, I]),
            3 => ("GInitialPhaseReady", "run_owner", &[R, I]),
            5 | 8 => ("GItemUpdate", "participant", &[R, I]),
            6 | 9 => ("GItemLink", "participant", &[R, I]),
            10 => ("GAdvanceReady", "run_owner", &[R, I]),
            11 => ("GAdvanceMissingInputs", "run_owner", &[R, I]),
            12 => ("GAnswersNowComplete", "participant", &[R, I]),
            13 => ("GAnswersStillIncomplete", "participant", &[R, I]),
            14 => ("GExactAutomaticGate", "gate_reader", &[R, "E288"]),
            15 => ("GCommitNonterminal", "run_owner", &[R, I, G]),
            16 => ("GCommitTerminal", "run_owner", &[R, I, G]),
            17 => ("GExactGateDeferred", "gate_reader", &[R, "E286"]),
            18 => ("GExactHumanApproval", "gate_reader", &[R, "E287"]),
            19 => ("GExactHumanRefusal", "gate_reader", &[R, "E287"]),
            20 => ("GExactGateExpiry", "gate_reader", &[R, "E507"]),
            21..=23 => ("GHoldQualified", "invoking_controller", &[R, I, C]),
            24 => ("GResumeQualified", "invoking_controller", &[R, I, C]),
            25..=29 => ("GCancelQualified", "invoking_controller", &[R, I, C]),
            30 => ("GOriginalDefinitelyNotApplied", "run_owner", &[R, B]),
            31 | 35 => ("GOriginalDeferred", "run_owner", &[R, B]),
            32 | 36 => ("GOriginalGateReady", "run_owner", &[R, B]),
            33 => ("GOriginalCommittedNonterminal", "run_owner", &[R, B]),
            34 => ("GOriginalCommittedTerminal", "run_owner", &[R, B]),
            37 => ("GProposedSystemSeed", "trusted_host", &[I, G]),
            38 => ("GProposedItemLink", "participant", &[I, G]),
            39 => ("GProposedAnswer", "participant", &[I, G]),
            40 => ("GOriginalRefusedAfterResume", "run_owner", &[B, G]),
            41 => ("GOriginalExpiredAfterResume", "run_owner", &[B, G]),
            42 => ("GUnobservedOriginalRefusal", "run_owner", &[B, G]),
            43 => ("GUnobservedOriginalExpiry", "run_owner", &[B, G]),
            44 => (
                "GCancelUnappliedProposedAdvance",
                "invoking_controller",
                &[I, G, C],
            ),
            _ => return Err(unknown("M71")),
        };
        Ok(Self {
            number: n,
            owner: "M71",
            guard,
            actor,
            facts,
        })
    }
    #[implements("FR-026-AC-1", "FR-026-AC-3")]
    pub fn gate(n: u8) -> Result<Self> {
        let (guard, actor, facts): (_, _, &'static [&'static str]) = match n {
            1 | 2 | 4 | 6 => ("GPrerequisitesComplete", "workflow_reader", &[G, P, R]),
            3 | 5 | 7 => ("GPrerequisitesMissing", "workflow_reader", &[G, P, R]),
            8 => ("GAutomaticEligible", "gate_owner", &[G, D, R]),
            9 => ("GHumanDeferral", "gate_owner", &[G, D, R]),
            10 => ("GPresentedExactly", "presenter", &[G, D, R]),
            11 | 14 => ("GHumanApproves", "permitted_human", &[G, D, R]),
            12 | 15 => ("GHumanRefuses", "permitted_human", &[G, D, R]),
            13 | 16 => (
                "GExplicitDeadlineReached",
                "deadline_owner",
                &[G, "M72-GateDeadlineDue", R, CLOCK],
            ),
            17 | 19 | 21 | 23 => ("GExactRunCancelled", "workflow_reader", &[G, "E504"]),
            18 | 20 | 22 | 24 => ("GExactOtherPhaseCommit", "workflow_reader", &[G, "E285"]),
            25 | 26 => ("GExactConsumingPhase", "workflow_reader", &[G, "E285"]),
            _ => return Err(unknown("M72")),
        };
        Ok(Self {
            number: n,
            owner: "M72",
            guard,
            actor,
            facts,
        })
    }
}
#[implements("FR-026-AC-1")]
pub(super) fn owner(fact: &str) -> &str {
    match fact {
        G | D | "E286" | "E287" | "E288" | "E507" | "M72-GateDeadlineDue" => "M72",
        CLOCK => CLOCK,
        _ => "M71",
    }
}

#[derive(Serialize)]
struct Gap<'a> {
    clause: &'a str,
    fact: &'a str,
    authority: &'a str,
    cause: &'a str,
    on_unknown: &'a str,
}

#[implements("FR-026-AC-1")]
pub(super) fn approved(cut: &Cut) -> Result<()> {
    for name in ["M71", "M72"] {
        if !cut
            .contracts
            .get(name)
            .is_some_and(|(id, rev)| id == CONTRACT && rev == COMMON)
        {
            return Err(unknown(CONTRACT));
        }
    }
    Ok(())
}

pub(super) enum Eligibility<'a> {
    Unknown,
    Terminal,
    Open(Option<&'a Wait>),
}

#[implements("FR-026-AC-1")]
pub(super) fn select(
    cut: &Cut,
    candidates: &[(Binding, bool)],
    eligibility: Eligibility<'_>,
) -> Result<Binding> {
    approved(cut)?;
    let mut gaps = Vec::new();
    let mut yes = Vec::new();
    let mut denied = Vec::new();
    for &(binding, passes) in candidates {
        if binding.actor != cut.role {
            continue;
        }
        for &fact in binding.facts {
            let authority = owner(fact);
            let cause = match cut.facts.get(fact) {
                None => "missing",
                Some(proof) if proof.authority != authority => "wrong_owner",
                Some(proof) if proof.reference.trim().is_empty() => "unverified",
                Some(_) => continue,
            };
            gaps.push(Gap {
                clause: binding.guard,
                fact,
                authority,
                cause,
                on_unknown: "wait-for-evidence",
            });
        }
        if passes {
            yes.push(binding)
        } else {
            denied.push((binding.guard, binding.owner, binding.facts))
        }
    }
    if !gaps.is_empty() {
        return Err(CoreError::new(
            ErrorCode::EvidenceUnknown,
            "unknown",
            json!({"gaps":gaps}),
        ));
    }
    match yes.as_slice() {
        [one] => Ok(*one),
        [] => match eligibility {
            Eligibility::Unknown => Err(unknown("terminal_or_wait")),
            Eligibility::Terminal => Err(CoreError::new(
                ErrorCode::WorkflowBlocked,
                "terminal",
                json!({"selection":"terminal"}),
            )),
            Eligibility::Open(Some(w))
                if w.owner.is_empty() || w.event.is_empty() || w.case.is_empty() =>
            {
                Err(unknown("wait"))
            }
            Eligibility::Open(Some(w)) => Err(CoreError::new(
                ErrorCode::WorkflowBlocked,
                "waiting",
                json!({"selection":"waiting","resume":w}),
            )),
            Eligibility::Open(None) if !denied.is_empty() => Err(CoreError::new(
                ErrorCode::WorkflowBlocked,
                "blocked",
                json!({"selection":"blocked","false_guards":denied}),
            )),
            Eligibility::Open(None) => Err(CoreError::new(
                ErrorCode::WorkflowBlocked,
                "no applicable transition",
                json!({"selection":"no_applicable_transition","actor":cut.role,"event":cut.original.key,"model":MODEL}),
            )),
        },
        _ => Err(CoreError::new(
            ErrorCode::WorkflowAmbiguousMove,
            "ambiguous",
            json!({"divergence":yes.into_iter().map(Binding::id).collect::<Vec<_>>()}),
        )),
    }
}

#[implements("FR-026-AC-1")]
pub(super) fn eligibility<'a>(run: &Run, cut: &'a Cut) -> Eligibility<'a> {
    if matches!(run.state, State::Completed | State::Cancelled) {
        if !matches!(&cut.custody,Some(Custody::Settled(x)) if !x.is_empty()) || cut.wait.is_some()
        {
            Eligibility::Unknown
        } else {
            Eligibility::Terminal
        }
    } else {
        Eligibility::Open(cut.wait.as_ref())
    }
}

/// Determine possible guards from the original source and occurrence. Never
/// infer membership from the result of a mutation or a client-supplied row.
#[implements("FR-026-AC-1", "FR-026-AC-2")]
pub(super) fn run_rows(r: &Run, command: &Command) -> &'static [u8] {
    use Command::*;
    use State::*;
    let gate = r.gate.as_ref().map(|g| g.state);
    match (r.state, command) {
        (Created, Seed { .. }) => &[1],
        (Created, Add { .. }) => &[2],
        (Created, Activate) => &[3],
        (Active, Add { .. }) => &[4],
        (Active, Update { .. }) => &[5],
        (Active, Link { .. }) => &[6],
        (AwaitingInput, Add { .. }) => &[7],
        (AwaitingInput, Update { .. }) => &[8],
        (AwaitingInput, Link { .. }) => &[9],
        (Active, Advance { .. }) => &[10, 11],
        (AwaitingInput, Answer { .. }) => &[12, 13],
        (Advancing, Commit) => &[15, 16],
        (Advancing, Observe) => match gate {
            Some(GateState::AutoAcknowledged) => &[14],
            Some(GateState::Deferred | GateState::AwaitingAcknowledgement) => &[17],
            _ => &[],
        },
        (AwaitingGate, Observe) => match gate {
            Some(GateState::Acknowledged | GateState::Refused) => &[18, 19],
            Some(GateState::Expired) => &[20],
            _ => &[],
        },
        (Active, Hold { .. }) => &[21],
        (AwaitingInput, Hold { .. }) => &[22],
        (AwaitingGate, Hold { .. }) => &[23],
        (Held, Resume { .. }) => &[24],
        (Created, Cancel { .. }) => &[25],
        (Active, Cancel { .. }) => &[26],
        (AwaitingInput, Cancel { .. }) => &[27],
        (AwaitingGate, Cancel { .. }) => &[28],
        (Held, Cancel { .. }) => &[29],
        (Advancing, Cancel { .. }) => &[44],
        (Advancing, Seed { .. }) => &[37],
        (Advancing, Link { .. }) => &[38],
        (Advancing, Answer { .. }) => &[39],
        (Advancing | Active | Completed, Recover) => {
            if r.committed.as_ref().is_some_and(|(p, _)| {
                r.pending.as_ref().is_some_and(|x| p.same(x))
                    || r.pending.is_none() && r.gate.as_ref().is_some_and(|g| p.same(&g.original))
            }) {
                return &[33, 34];
            }
            match (r.state, gate) {
                (Advancing, None) => &[30],
                (Advancing, Some(GateState::Deferred | GateState::AwaitingAcknowledgement)) => {
                    &[31]
                }
                (Advancing, Some(GateState::Acknowledged | GateState::AutoAcknowledged)) => &[32],
                (Active, Some(GateState::Deferred | GateState::AwaitingAcknowledgement)) => &[35],
                (Active, Some(GateState::Acknowledged | GateState::AutoAcknowledged)) => &[36],
                (Active, Some(GateState::Refused)) => &[40],
                (Active, Some(GateState::Expired)) => &[41],
                (Advancing, Some(GateState::Refused)) => &[42],
                (Advancing, Some(GateState::Expired)) => &[43],
                _ => &[],
            }
        }
        _ => &[],
    }
}

#[implements("FR-026-AC-1", "FR-026-AC-3")]
pub(super) fn gate_rows(r: &Run, command: &Command) -> &'static [u8] {
    use Command::*;
    use GateState::*;
    let Some(g) = &r.gate else { return &[] };
    match (g.state, command) {
        (Proposed, Evaluate) => match r
            .pending
            .as_ref()
            .and_then(|p| p.supplemental.as_ref())
            .map(|(name, _)| name.as_str())
        {
            None => &[1],
            Some("item.system_seeded") => &[2, 3],
            Some("items.linked") => &[4, 5],
            Some("interview.answers_recorded") => &[6, 7],
            _ => &[],
        },
        (Open, Decide) => &[8, 9],
        (Deferred, Present { .. }) => &[10],
        (Deferred, Approve { .. } | Refuse { .. }) => &[11, 12],
        (Deferred, Due) => &[13],
        (AwaitingAcknowledgement, Approve { .. } | Refuse { .. }) => &[14, 15],
        (AwaitingAcknowledgement, Due) => &[16],
        (Proposed, Account) => {
            if r.state == State::Cancelled {
                &[17]
            } else {
                &[18]
            }
        }
        (Open, Account) => {
            if r.state == State::Cancelled {
                &[19]
            } else {
                &[20]
            }
        }
        (Deferred, Account) => {
            if r.state == State::Cancelled {
                &[21]
            } else {
                &[22]
            }
        }
        (AwaitingAcknowledgement, Account) => {
            if r.state == State::Cancelled {
                &[23]
            } else {
                &[24]
            }
        }
        (Acknowledged, Account) => &[25],
        (AutoAcknowledged, Account) => &[26],
        _ => &[],
    }
}

pub(super) type Proposal = (Run, u8, Option<crate::event::EventKind>);

/// Guard predicates are evaluated on a private proposal. Selection also
/// runs for a negative decision, before exposing its error or any outputs.
#[implements("FR-026-AC-1", "FR-026-AC-2", "FR-026-AC-3")]
pub(super) fn resolve(
    ctx: &Context<'_>,
    before: &Run,
    rows: &[u8],
    binding: fn(u8) -> Result<Binding>,
    proposal: Result<Proposal>,
) -> Result<receipt::Move> {
    let candidates = rows
        .iter()
        .map(|&n| {
            Ok((
                binding(n)?,
                proposal
                    .as_ref()
                    .is_ok_and(|(_, selected, _)| *selected == n),
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let selected = select(ctx.cut, &candidates, eligibility(before, ctx.cut));
    let (after, _, event) = match proposal {
        Ok(p) => p,
        Err(error) => {
            if let Err(outcome) = selected {
                if outcome.code == ErrorCode::EvidenceUnknown
                    || error.code == ErrorCode::WorkflowBlocked
                {
                    return Err(outcome);
                }
            }
            return Err(error);
        }
    };
    ctx.finish(after, selected?, event)
}
