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
