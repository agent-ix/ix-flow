//! Governed execution. Only the embedding supplies authority. Client commands
//! carry references and expected coordinates, never an authenticated verdict.
use crate::definition::{Definition, GateMode, Pinned};
use crate::error::{CoreError, ErrorCode, Result};
use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

mod gate;
mod input;
mod ledger;
mod receipt;
mod run;
mod selection;
pub(crate) use gate::{local_gate, matches_reference, Route};
pub(crate) use ledger::BoardAssignmentAuthority;
pub use ledger::Reply;
pub(crate) use ledger::{
    assurance_readback, check_local, execute, m71_duty_readback, m71_original_readback,
    qualification_readback,
};
pub(crate) use run::edge;

/// The approved workflow binding. Only the definition reader constructs this.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Policy {
    format: u8,
    revision: String,
    participants: BTreeSet<Principal>,
    #[serde(
        default,
        deserialize_with = "crate::definition::present",
        skip_serializing_if = "Option::is_none"
    )]
    bootstrap: Option<String>,
    edges: BTreeMap<String, Rule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Rule {
    #[serde(
        default,
        deserialize_with = "crate::definition::present",
        skip_serializing_if = "Option::is_none"
    )]
    human: Option<Principal>,
    #[serde(
        default,
        deserialize_with = "crate::definition::present",
        skip_serializing_if = "Option::is_none"
    )]
    automatic: Option<String>,
    #[serde(
        default,
        deserialize_with = "crate::definition::present",
        skip_serializing_if = "Option::is_none"
    )]
    deadline: Option<String>,
    #[serde(default)]
    prerequisites: BTreeSet<Prerequisite>,
    #[serde(default)]
    evaluators: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum Prerequisite {
    Seed(String),
    Link {
        kind: String,
        source: String,
        target: String,
    },
    Interview(String),
}

#[implements("FR-026-AC-4")]
fn instant(s: &str) -> bool {
    chrono::DateTime::parse_from_rfc3339(s).is_ok_and(|t| {
        t.to_utc()
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            == s
    })
}

impl Policy {
    #[implements("FR-026-AC-2", "FR-026-AC-3", "FR-026-AC-4", "FR-026-AC-7")]
    pub(crate) fn check(&self, def: &Definition) -> bool {
        let mut phases = BTreeSet::new();
        let mut keys = BTreeSet::new();
        self.format == 1
            && !self.revision.trim().is_empty()
            && !self.participants.is_empty()
            && self.participants.iter().all(Principal::valid)
            && self
                .bootstrap
                .as_ref()
                .is_none_or(|name| def.is_system_owned(name))
            && def.phases.iter().all(|p| phases.insert(&p.name))
            && self.edges.len() == def.transitions.len()
            && def.transitions.iter().all(|e| {
                let Some(rule) = self.edges.get(&e.key()) else {
                    return false;
                };
                keys.insert(e.key())
                    && def.phases.iter().any(|p| p.name == e.from && !p.terminal)
                    && match e.default_gate {
                        GateMode::Hitl => {
                            rule.human.as_ref().is_some_and(Principal::valid)
                                && rule.automatic.is_none()
                                && rule.deadline.as_deref().is_none_or(instant)
                        }
                        GateMode::Auto | GateMode::FullAuto => {
                            rule.human.is_none()
                                && rule.deadline.is_none()
                                && rule
                                    .automatic
                                    .as_ref()
                                    .is_some_and(|p| !p.trim().is_empty())
                        }
                    }
                    && e.invariants.iter().all(|name| {
                        rule.evaluators
                            .get(name)
                            .is_some_and(|id| !id.trim().is_empty())
                    })
                    && rule.prerequisites.iter().all(|p| match p {
                        Prerequisite::Seed(k) => def.is_system_owned(k),
                        Prerequisite::Link {
                            kind,
                            source,
                            target,
                        } => {
                            def.link_schemas.contains_key(kind)
                                && !source.is_empty()
                                && !target.is_empty()
                        }
                        Prerequisite::Interview(k) => {
                            def.interviews.as_ref().is_some_and(|v| v.contains_key(k))
                        }
                    })
            })
    }
}

/// Gate coordinates read from a previous protected response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compare {
    /// Original E505 request key.
    pub advance: String,
    /// Never reused within this run.
    pub generation: u64,
    /// Current gate revision.
    pub revision: u64,
}

/// Exact operation offered to the owning controller. Internal continuations
/// have their own request keys and always reference an existing reservation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    /// Admit an original invocation.
    Create,
    /// Activate when no bootstrap is required.
    Activate,
    /// Supply the declared bootstrap or supplemental seed.
    Seed {
        /// Declared item type.
        kind: String,
        /// Item with a stable ID.
        item: Map<String, Value>,
    },
    /// Add a participant item.
    Add {
        /// Declared type.
        kind: String,
        /// Item with a stable ID.
        item: Map<String, Value>,
    },
    /// Merge an item patch.
    Update {
        /// Declared type.
        kind: String,
        /// Existing item.
        id: String,
        /// Fields to change.
        patch: Map<String, Value>,
    },
    /// Link existing scoped items.
    Link {
        /// Declared relationship.
        kind: String,
        /// Source item ID.
        source: String,
        /// Target item ID.
        target: String,
    },
    /// Merge validated answers.
    Answer {
        /// Declared interview.
        interview: String,
        /// Exact proposed responses.
        answers: Map<String, Value>,
    },
    /// Reserve a declared advance.
    Advance {
        /// Target phase.
        to: String,
    },
    /// Admit one generation from the committed E505.
    Propose,
    /// Reevaluate original prerequisites.
    Evaluate,
    /// Apply the declared gate mode.
    Decide,
    /// Independently verified presentation.
    Present {
        /// Application reference.
        token: String,
    },
    /// Approve the pending gate.
    Approve {
        /// Application reference.
        token: String,
    },
    /// Decline the pending gate.
    Refuse {
        /// Application reference.
        token: String,
        /// Required explanation.
        reason: String,
    },
    /// Register the original deadline.
    Arm,
    /// Offer a registered deadline to M72.
    Due,
    /// Retire the original registration.
    Close,
    /// Project an existing M72 decision to M71.
    Observe,
    /// Compare and consume the original settled gate.
    Commit,
    /// Project parent cancellation, displacement or consumption to M72.
    Account,
    /// Resume original reconciliation without redispatch.
    Recover,
    /// Suspend a run without moving its phase.
    Hold {
        /// Reason for suspension.
        cause: String,
        /// Exact release condition.
        condition: String,
    },
    /// Release the original hold.
    Resume {
        /// Original hold key.
        hold: String,
    },
    /// End a run.
    Cancel {
        /// Required explanation.
        reason: String,
    },
    /// Read a scoped current projection.
    Read,
    /// Resolve the steps of an enrolled recipe for the native runner.
    Recipe {
        /// Exact recipe in the pinned definition.
        name: String,
    },
}

/// Client-supplied coordinates. A command cannot enroll itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// Scoped run identity.
    pub run: String,
    /// Issuer-scoped original key.
    pub key: String,
    /// Expected M71 revision.
    pub revision: u64,
    /// Exact original gate when applicable.
    pub gate: Option<Compare>,
    /// Original operation.
    pub command: Command,
}

/// Versioned assignment coordinates from the invoking owner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    /// Role definition and revision.
    pub role: (String, String),
    /// Task kind and revision.
    pub task: (String, String),
    /// Case kind, identity and revision.
    pub case: (String, String, String),
    /// Current assignment and ownership epoch.
    pub assignment: (String, u64),
}

/// Owner callback for a guarded Board M12 current-assignment readback.
///
/// The host adapter must retain Board's authenticated owner guard through the
/// returned Flow fence. A copied `CaseAuthorityCut` from
/// `plan::assign::protected_readback` is insufficient to authorize a read
/// after the assignment can change. The returned cut must carry independent
/// current reader authorization and identity as well as the exact assignment.
/// It must return `None` on any unavailable or refused source; `None` never
/// means that an assignment is absent. Until Board exports the held callback,
/// this boundary must refuse.
pub trait M12AssignmentReadback {
    /// Acquire the Board assignment fence for the exact M71 run and key.
    fn acquire_current_assignment<'a>(
        &'a self,
        run: &str,
        key: &str,
        admitted: &Assignment,
    ) -> Option<Box<dyn Fence + 'a>>;
}

/// The M70 owner supplies a call-scoped, held enrollment fence for one exact
/// Flow read and opaque caller query. Flow resolves the M71 request, E284 and
/// current M72 decision first. The callback must authenticate its own M70
/// Locator, plan, scope and required-method relation; Flow does not infer
/// those facts from the workflow phase or decision. The returned cut must
/// affirm the read grant and must include the exact current assignment when
/// the M71 admission is assignment-backed. Returning `None` refuses the read.
pub trait M70AssuranceEnrollment<Q> {
    /// Acquire the M70 enrollment fence for this exact current Flow original.
    fn acquire_current_enrollment<'a>(
        &'a self,
        request: &Request,
        admission: &M71OriginalReceipt,
        gate: &Proof,
        query: &Q,
    ) -> Option<Box<dyn Fence + 'a>>;
}

/// External consumers receive scoped readback only. The owner binds the
/// assignment or initiating duty to this invocation before supplying the cut.
#[derive(Debug, Clone)]
pub enum Consumer {
    /// M29, Board assignment readback.
    Board(Assignment),
    /// M68, initiating duty and original invocation.
    Duty(String, String),
    /// M70, assurance receipt observation.
    Assurance,
    /// M76, qualification receipt observation.
    Qualification,
}

/// A principal is meaningful only inside its issuing identity domain.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Principal {
    /// Independent identity domain.
    pub issuer: String,
    /// Local identity within that domain.
    pub id: String,
}
impl Principal {
    fn valid(&self) -> bool {
        !self.issuer.trim().is_empty() && !self.id.trim().is_empty()
    }
}

/// The independently verified origin of one guard input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proof {
    /// Exact issuing machine.
    pub authority: String,
    /// Immutable reference in this operation's evidence cut.
    pub reference: String,
}

/// Qualified owner capability for one control in this scope.
#[derive(Debug, Clone)]
pub enum Capability {
    /// Disabled, with the governing evidence.
    Disabled(String),
    /// Owner approval and deployed implementation revision.
    Enabled {
        /// Effective implementation pin.
        implementation: String,
        /// Owner-approved capability evidence.
        approval: String,
    },
}

/// Independent provider outcome for the exact operation and projected input.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Verdict {
    /// Approved evaluator identity and revision.
    pub evaluator: String,
    /// Canonical digest of the permitted data projection.
    pub input: String,
    /// Positive or negative verdict.
    pub passed: bool,
    /// Issuing provider's original record.
    pub receipt: String,
}

/// Independently authenticated facts scoped by the owner to one original
/// request, acquired together. This type has no wire decoder.
#[derive(Debug, Clone)]
pub struct Cut {
    /// Absolute canonical state directory pinned by the deployment.
    pub root: std::path::PathBuf,
    /// Owner-authenticated grant for this exact actor and original request.
    pub authorization: Proof,
    /// Original owner-issued input occurrence for this exact request.
    pub cause: Proof,
    /// Authenticated original request, independently looked up by key.
    pub original: Request,
    /// Board invocation and immutable effect intent.
    pub invocation: String,
    /// Exact approved definition.
    pub definition_hash: String,
    /// Principal authenticated by the issuing owner.
    pub principal: String,
    /// Actual actor type.
    pub actor: crate::event::ActorKind,
    /// Applicable machine role.
    pub role: String,
    /// Identity of the source issuing this operation.
    pub issuer: String,
    /// Invocation's original assignment when applicable.
    pub assignment: Option<Assignment>,
    /// Independent current assignment read.
    pub current_assignment: Option<Assignment>,
    /// Independent observation scope. Never qualifies as a decision.
    pub consumer: Option<Consumer>,
    /// Approved common contract and revision for each machine.
    pub contracts: BTreeMap<String, (String, String)>,
    /// Independently attributed evidence, indexed by declared fact.
    pub facts: BTreeMap<String, Proof>,
    /// Exact scoped authorization, absent if unverified.
    pub permitted: Option<bool>,
    /// Current right to read this command's result.
    pub read: bool,
    /// Additional right for sensitive gate references.
    pub read_token: bool,
    /// Human action, independent of any presenter or relay.
    pub human: Option<Principal>,
    /// Delivered principal, exact reference and verified next actions.
    pub presentation: Option<(Principal, String, Vec<String>)>,
    /// Effective configured rule and eligible evidence.
    pub automatic: Option<String>,
    /// Scoped control qualification for this operation.
    pub capability: Option<Capability>,
    /// Scoped original resume condition independently established.
    pub cleared: Option<String>,
    /// Verified delegation from the hold owner.
    pub delegate_for: Option<Principal>,
    /// Original effect custody, absent if unresolved.
    pub custody: Option<Custody>,
    /// Attributable immutable evaluator receipts.
    pub verdicts: BTreeMap<String, Verdict>,
    /// Authorized runner clock instance and source revision.
    pub clock: Option<(String, String)>,
    /// Verified waiting registration for this exact cut, if applicable.
    pub wait: Option<Wait>,
}

impl Cut {
    fn identity(&self) -> Principal {
        Principal {
            issuer: self.issuer.clone(),
            id: self.principal.clone(),
        }
    }
}

/// Token-free projection of an authenticated assurance-scoped owner read.
///
/// This type intentionally omits `Cut::presentation` and other fields that
/// are irrelevant to a M70 readback and may carry acknowledgement material.
#[derive(Debug, Clone)]
pub struct AssuranceReadCut {
    /// Authenticated read request for the resolved run and key.
    pub original: Request,
    /// Persisted M71 admission request that created the resolved run.
    pub admission_request: Request,
    /// Owner-authenticated grant for this read.
    pub authorization: Proof,
    /// Original owner-issued input occurrence for this read.
    pub cause: Proof,
    /// Bound Board invocation.
    pub invocation: String,
    /// Exact approved workflow definition.
    pub definition_hash: String,
    /// Authenticated principal.
    pub principal: String,
    /// Authenticated actor type.
    pub actor: crate::event::ActorKind,
    /// Applicable workflow role.
    pub role: String,
    /// Issuer of this owner read.
    pub issuer: String,
    /// Original assignment, when the workflow is assignment-backed.
    pub assignment: Option<Assignment>,
    /// Independently checked current assignment.
    pub current_assignment: Option<Assignment>,
    /// Consumer marker, always `Consumer::Assurance` for this API.
    pub consumer: Consumer,
    /// Whether the owner allows this read.
    pub read: bool,
    /// Whether sensitive gate references are allowed; always false here.
    pub read_token: bool,
    /// Approved common contract and revision for each machine.
    pub contracts: BTreeMap<String, (String, String)>,
}

/// Token-free identity projection of an authenticated persisted M72 decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssuranceEvent {
    /// Exact persisted event id, used as the M72 EventId issued id.
    pub id: String,
    /// Persisted event kind, such as `gate.acknowledged`.
    pub kind: String,
    /// Declared M72 machine event, E287 or E288.
    pub event_kind: String,
    /// Persisted hash of the exact event.
    pub hash: String,
    /// Persisted workflow gate subject id.
    pub subject_id: String,
    /// Persisted subject revision.
    pub subject_revision: u64,
    /// Exact E284 admission original for the same protected run, definition,
    /// invocation and current M71 owner record.
    pub admission: M71OriginalReceipt,
}

/// Token-free authenticated M29 owner cut for reading an immutable M71
/// admission original. The caller supplies no run, key, or assignment.
#[derive(Debug, Clone)]
pub struct M71OriginalReadCut {
    /// Authenticated read request resolved from the persisted E284 original.
    pub original: Request,
    /// Exact M71 admission request that created the run.
    pub admission_request: Request,
    /// Owner-authenticated grant for this read.
    pub authorization: Proof,
    /// Original owner-issued input occurrence for this read.
    pub cause: Proof,
    /// Board invocation bound by the owner.
    pub invocation: String,
    /// Exact workflow definition hash bound by the owner.
    pub definition_hash: String,
    /// Authenticated principal.
    pub principal: String,
    /// Authenticated actor type.
    pub actor: crate::event::ActorKind,
    /// Applicable workflow role.
    pub role: String,
    /// Issuer of this owner read.
    pub issuer: String,
    /// Exact assignment selected by the owner.
    pub assignment: Assignment,
    /// Independently checked current assignment.
    pub current_assignment: Assignment,
    /// Consumer marker, always the owner-authenticated Board assignment.
    pub consumer: Consumer,
    /// Whether the owner allows this read; always true for this callback.
    pub read: bool,
    /// Whether gate tokens may be read; always false for this callback.
    pub read_token: bool,
}

/// Token-free authenticated M68 duty cut for an immutable M71 E284 read.
/// The caller supplies only the exact E284 proof; Flow derives the run/key
/// and requires the owner-authenticated `Consumer::Duty` invocation to match.
#[derive(Debug, Clone)]
pub struct M71DutyReadCut {
    /// Authenticated read request resolved from the persisted E284 original.
    pub original: Request,
    /// Exact M71 admission request that created the run.
    pub admission_request: Request,
    /// Owner-authenticated grant and original M68 request occurrence.
    pub authorization: Proof,
    /// Original owner-issued input occurrence for this read.
    pub cause: Proof,
    /// Invocation bound by the M71 admission and M68 duty consumer.
    pub invocation: String,
    /// Exact workflow definition hash bound by the owner.
    pub definition_hash: String,
    /// Authenticated principal and actor.
    pub principal: String,
    /// Authenticated actor type.
    pub actor: crate::event::ActorKind,
    /// Applicable workflow role.
    pub role: String,
    /// Issuer of this owner read.
    pub issuer: String,
    /// Original assignment, when this duty selected an assignment-backed run.
    pub assignment: Option<Assignment>,
    /// Independently checked current assignment.
    pub current_assignment: Option<Assignment>,
    /// Authenticated initiating M68 duty identity from Consumer::Duty.
    pub duty: String,
    /// Consumer marker, always the owner-authenticated M68 duty.
    pub consumer: Consumer,
    /// Whether the owner allows this read; always true for this callback.
    pub read: bool,
    /// Whether sensitive gate references may be read; always false here.
    pub read_token: bool,
}

/// Immutable, canonical projection of the persisted M71 E284 original.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct M71OriginalReceipt {
    /// E284 EventId issued by ix-flow.
    pub id: String,
    /// Persisted Flow event kind.
    pub kind: String,
    /// Issuer of the immutable EventId, always ix-flow.
    pub issuer: String,
    /// Declared M71 event kind, always E284.
    pub event_kind: String,
    /// Original schema version.
    pub schema_version: String,
    /// Persisted event hash.
    pub hash: String,
    /// Workflow run subject id.
    pub subject_id: String,
    /// Workflow run subject revision.
    pub subject_revision: u64,
    /// Board case revision bound by the original admission, when assigned.
    pub case_revision: Option<String>,
    /// Board assignment epoch bound by the original admission, when assigned.
    pub assignment_epoch: Option<u64>,
    /// M71 invocation correlation identity.
    pub correlation_id: String,
    /// Exact effect intent kind.
    pub effect_intent_kind: String,
    /// Exact effect intent issuer.
    pub effect_intent_issuer: String,
    /// Exact effect intent issued id.
    pub effect_intent_id: String,
    /// Definition reference carried by E284.
    pub definition_id: String,
    /// Definition hash stored by the M71 owner record.
    pub definition_hash: String,
    /// Canonical serialized E284 payload bytes, without a lossy M29 DTO.
    pub canonical_bytes: Vec<u8>,
}

/// Exact Flow original event identities requested by a qualified M76 read.
/// The owner validates every identity against its protected ledger; these
/// coordinates never authorize a workflow mutation.
#[derive(Debug, Clone)]
pub struct QualificationReadRequest {
    /// Exact M72 original gate event used to locate the protected run. Omit it
    /// only when requesting non-event M72 accounting sources by E505 proof.
    pub gate: Option<Proof>,
    /// Exact source originals M76 will compare inside the fenced visitor.
    pub receipts: Vec<Proof>,
    /// Exact M71 E505 reservations whose M72 accounting source is required.
    pub accounting_for: Vec<Proof>,
    /// Deferred E286 originals for which M76 requires an owner-proved absence
    /// of a phase commit in the same gate generation.
    pub no_phase_commit_for: Vec<Proof>,
}

/// Token-free owner cut for a qualification read.
#[derive(Debug, Clone)]
pub struct QualificationReadCut {
    /// Authenticated current read request.
    pub original: Request,
    /// Original M71 E284 admission request for this run.
    pub admission_request: Request,
    /// Authenticated owner grant for this read.
    pub authorization: Proof,
    /// Authenticated owner cause for this read.
    pub cause: Proof,
    /// Owner-bound invocation identity.
    pub invocation: String,
    /// Exact approved workflow definition hash.
    pub definition_hash: String,
    /// Authenticated principal.
    pub principal: String,
    /// Authenticated issuing owner.
    pub issuer: String,
    /// Consumer marker, always `Consumer::Qualification`.
    pub consumer: Consumer,
    /// Whether the owner allows this read; always true for this callback.
    pub read: bool,
    /// Whether gate tokens may be read; always false for this callback.
    pub read_token: bool,
}

/// Gate identity carried by an original M72 receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualificationGateIdentity {
    /// Flow-qualified workflow gate identity.
    pub id: String,
    /// Exact M72 gate generation.
    pub generation: u64,
}

/// Safe source decision represented by an original Flow receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QualificationDecision {
    /// M71 admitted the workflow run.
    Admission,
    /// M72 deferred the gate.
    Deferred,
    /// A human acknowledged the gate.
    HumanAcknowledged,
    /// A human refused the gate.
    HumanRefused,
    /// M72 automatically acknowledged the gate.
    AutomaticAcknowledgement,
    /// M72 independently expired the gate.
    Expired,
    /// M71 committed a phase transition.
    PhaseCommitted,
    /// M71 cancelled the run.
    Cancelled,
}

/// Token-free projection of one exact, persisted Flow original.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualificationReceipt {
    /// Exact event identity, issued by Flow.
    pub event: Proof,
    /// Physical workflow event kind.
    pub kind: String,
    /// Declared catalogue event kind, such as E287.
    pub event_kind: String,
    /// Declared event schema version.
    pub schema_version: String,
    /// Event envelope issuer.
    pub issuer: String,
    /// Hash of the persisted event envelope.
    pub hash: String,
    /// Producer role and principal identity.
    pub producer: String,
    /// Producer principal.
    pub producer_identity: Principal,
    /// Declared subject kind and qualified identity.
    pub subject_kind: String,
    /// Subject identity, including the gate generation for M72 events.
    pub subject_id: String,
    /// Declared subject revision.
    pub subject_revision: u64,
    /// Workflow run identity authenticated by the owner ledger.
    pub run: String,
    /// Exact workflow definition hash in the owner ledger.
    pub definition_hash: String,
    /// Exact common model revision declared by the event envelope.
    pub model_revision: String,
    /// Owner-bound invocation identity.
    pub invocation: String,
    /// Catalogue correlation identity.
    pub correlation_id: String,
    /// Exact gate identity for M72 receipts.
    pub gate: Option<QualificationGateIdentity>,
    /// Exact M71 E505 reservation consumed by this receipt, when applicable.
    pub reservation: Option<Proof>,
    /// Safe source decision derived from the exact original.
    pub decision: QualificationDecision,
}

/// Public state of a protected M72 gate accounting snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualificationAccountingGateState {
    /// Proposed, before prerequisite evaluation.
    Proposed,
    /// Open and eligible for its declared decision.
    Open,
    /// Deferred while waiting for a human decision.
    Deferred,
    /// Awaiting acknowledgement after presentation.
    AwaitingAcknowledgement,
    /// Human acknowledged.
    Acknowledged,
    /// Automatically acknowledged.
    AutoAcknowledged,
    /// Human refused.
    Refused,
    /// Independently expired.
    Expired,
    /// Superseded by an exact later reservation.
    Superseded,
}

/// Identifiable non-event record retained in the protected accounting chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualificationAccountingRecord {
    /// Exact reducer row that produced this record.
    pub row: String,
    /// Protected ledger record identity.
    pub record_id: String,
    /// Original command coordinates for this record.
    pub request: Request,
}

/// Exact B18/B20/B21/B23 accounting source with its E505 and disposition joins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualificationAccountingReceipt {
    /// Exact M71 E505 reservation receipt.
    pub reservation: Proof,
    /// M72 gate identity and generation bound to that reservation.
    pub gate: QualificationGateIdentity,
    /// State of the persisted accounting snapshot.
    pub gate_state: QualificationAccountingGateState,
    /// Gate revision from the exact M72 snapshot.
    pub gate_revision: u64,
    /// Exact non-event source row (M72-B18/B20/B21/B23).
    pub source: QualificationAccountingRecord,
    /// Exact M71 B30 release record for B18/B20.
    pub release: Option<QualificationAccountingRecord>,
    /// Exact E285/E504 disposition receipt joined to this accounting source.
    pub disposition: QualificationReceipt,
}

/// Owner-verified negative proof that a deferred E286 did not receive an
/// E285 phase commit in its gate generation at the protected ledger cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualificationNoPhaseCommit {
    /// Exact deferred original this proof concerns.
    pub deferred: Proof,
    /// Flow workflow run identity.
    pub run: String,
    /// Exact deferred gate identity.
    pub gate: QualificationGateIdentity,
    /// Exact E505 reservation whose generation was checked for an E285.
    pub reservation: Proof,
    /// Protected ledger head against which absence was checked.
    pub ledger_head: String,
}

/// Complete token-free qualification readback observed under the Flow fence.
#[derive(Debug, Clone)]
pub struct QualificationReadback {
    /// Exact M71 E284 admission original.
    pub admission: QualificationReceipt,
    /// Requested M71 and M72 originals in request order.
    pub receipts: Vec<QualificationReceipt>,
    /// Requested original M72 accounting rows, each joined to its E505 and
    /// exact E285/E504 disposition.
    pub accounting: Vec<QualificationAccountingReceipt>,
    /// Explicit owner-verified negative proofs requested for deferred E286s.
    pub no_phase_commits: Vec<QualificationNoPhaseCommit>,
}

impl AssuranceReadCut {
    fn from_owner(cut: &Cut, admission_request: Request) -> Self {
        Self {
            original: cut.original.clone(),
            admission_request,
            authorization: cut.authorization.clone(),
            cause: cut.cause.clone(),
            invocation: cut.invocation.clone(),
            definition_hash: cut.definition_hash.clone(),
            principal: cut.principal.clone(),
            actor: cut.actor,
            role: cut.role.clone(),
            issuer: cut.issuer.clone(),
            assignment: cut.assignment.clone(),
            current_assignment: cut.current_assignment.clone(),
            consumer: Consumer::Assurance,
            read: cut.read,
            read_token: false,
            contracts: cut.contracts.clone(),
        }
    }
}

impl QualificationReadCut {
    fn from_owner(cut: &Cut, admission_request: Request) -> Self {
        Self {
            original: cut.original.clone(),
            admission_request,
            authorization: cut.authorization.clone(),
            cause: cut.cause.clone(),
            invocation: cut.invocation.clone(),
            definition_hash: cut.definition_hash.clone(),
            principal: cut.principal.clone(),
            issuer: cut.issuer.clone(),
            consumer: Consumer::Qualification,
            read: cut.read,
            read_token: false,
        }
    }
}

/// Receipt for the original effect set, including a verified empty set.
#[derive(Debug, Clone)]
pub enum Custody {
    /// All original scopes settled, including execution evidence.
    Settled(String),
    /// Final authoritative non-application, with no possible late effect.
    NeverApplied(String),
    /// Retained by this named owner under a qualified cancellation disposition.
    Retained(String, String),
}

/// Verified registered resume at the current scope.
#[derive(Debug, Clone, Serialize)]
pub struct Wait {
    /// Resume event.
    pub event: String,
    /// Resuming authority.
    pub owner: String,
    /// Exact case.
    pub case: String,
    /// Session generation.
    pub generation: u64,
}

/// Holding this guard must serialize all applicable owner changes through
/// protected persistence and disclosure. Clock reads are local and attributed.
pub trait Fence {
    /// Stable authenticated view, including policy and current disclosure rights.
    fn cut(&self) -> &Cut;
    /// Authorized UTC millisecond sample taken at selection.
    fn now(&self) -> Result<String>;
}

/// An enrolled deployment must fence all live authorities together. Return an
/// error when that guarantee is unavailable. Never construct facts from flags.
pub trait Authority {
    /// Acquire an owner guard for this operation from independent original records.
    fn acquire(&self, run: &str, key: &str) -> Result<Box<dyn Fence + '_>>;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
enum State {
    Created,
    Active,
    AwaitingInput,
    Advancing,
    AwaitingGate,
    Held,
    Completed,
    Cancelled,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
enum GateState {
    Proposed,
    Open,
    Deferred,
    AwaitingAcknowledgement,
    Acknowledged,
    AutoAcknowledged,
    Refused,
    Expired,
    Superseded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reservation {
    key: String,
    from: String,
    to: String,
    predecessor: u64,
    e505: String,
    generation: u64,
    observed: Option<String>,
    supplemental: Option<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Gate {
    compare: Compare,
    state: GateState,
    original: Reservation,
    token: Option<String>,
    deferred: Option<String>,
    presented: Option<String>,
    outcome: Option<String>,
    deadline: Option<String>,
    clock: Option<(String, String)>,
    registration: Option<String>,
    closed: Option<String>,
    evaluated: Option<String>,
    missing: BTreeSet<Prerequisite>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    id: String,
    definition: String,
    invocation: String,
    assignment: Option<Assignment>,
    revision: u64,
    state: State,
    phase: String,
    pending: Option<Reservation>,
    generation: u64,
    gate: Option<Gate>,
    hold: Option<(String, Principal, String)>,
    obligation: Option<String>,
    missing: Vec<String>,
    items: BTreeMap<String, BTreeMap<String, Map<String, Value>>>,
    links: BTreeSet<Prerequisite>,
    answers: BTreeMap<String, Map<String, Value>>,
    committed: Option<(Reservation, String)>,
    cancellation: Option<String>,
}

impl Run {
    #[implements("FR-026-AC-6")]
    fn compare(&self) -> Option<Compare> {
        self.gate.as_ref().map(|g| g.compare.clone()).or_else(|| {
            self.pending.as_ref().map(|p| Compare {
                advance: p.key.clone(),
                generation: p.generation,
                revision: 0,
            })
        })
    }
    fn pending(&self) -> Result<&Reservation> {
        self.pending.as_ref().ok_or_else(|| unknown("E505"))
    }
    fn gate(&self) -> Result<&Gate> {
        self.gate.as_ref().ok_or_else(|| unknown("M72-GateBinding"))
    }
    #[implements("FR-026-AC-2", "FR-026-AC-3")]
    fn current_gate(&self) -> Result<&Gate> {
        let g = self.gate()?;
        let p = self.pending()?;
        if g.compare.generation != p.generation
            || g.compare.advance != p.key
            || !g.original.same(p)
            || self.phase != p.from
        {
            return Err(unknown("E505"));
        }
        Ok(g)
    }
}
impl Reservation {
    #[implements("FR-026-AC-6")]
    fn same(&self, b: &Self) -> bool {
        self.key == b.key
            && self.from == b.from
            && self.to == b.to
            && self.e505 == b.e505
            && self.predecessor == b.predecessor
            && self.generation == b.generation
    }
}
struct Context<'a> {
    request: &'a Request,
    cut: &'a Cut,
    pinned: &'a Pinned,
    policy: &'a Policy,
    now: &'a str,
    id: &'a str,
    gate_reference: &'a str,
    previous: &'a str,
}

impl Context<'_> {
    #[implements("FR-026-AC-2")]
    fn edge(&self, from: &str, to: &str) -> Result<(&crate::definition::Transition, &Rule)> {
        let edge = run::edge(&self.pinned.def, from, to)
            .ok_or_else(|| error(ErrorCode::TransitionNotFound))?;
        Ok((
            edge,
            self.policy
                .edges
                .get(&edge.key())
                .ok_or_else(|| unknown("policy"))?,
        ))
    }
    #[implements("FR-026-AC-7")]
    fn require(&self, role: &str) -> Result<()> {
        if self.cut.role != role || self.cut.permitted != Some(true) {
            return Err(blocked());
        }
        Ok(())
    }
}

fn error(code: ErrorCode) -> CoreError {
    CoreError::new(code, code.as_str(), json!({}))
}
pub(crate) fn unknown(fact: &str) -> CoreError {
    CoreError::new(
        ErrorCode::EvidenceUnknown,
        "unverified workflow evidence",
        json!({"fact":fact}),
    )
}
pub(crate) fn blocked() -> CoreError {
    error(ErrorCode::WorkflowBlocked)
}
fn bump(x: u64) -> Result<u64> {
    x.checked_add(1).ok_or_else(|| unknown("revision"))
}
fn encode<T: Serialize>(x: &T) -> Result<Value> {
    serde_json::to_value(x).map_err(|e| CoreError::command_failed(e.to_string()))
}
fn digest<T: Serialize>(x: &T) -> Result<String> {
    Ok(crate::event::sha256_hex(
        crate::json::canonical(&encode(x)?).as_bytes(),
    ))
}

#[cfg(test)]
mod tests;
