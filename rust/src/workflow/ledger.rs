//! One writer and one durable history for both machines. The current run and
//! gate are the last committed snapshot for that run, never a second cache.
use super::M12AssignmentReadback;
use super::*;
use crate::event::{verify_chain, Event, GENESIS_HASH};
use crate::instance::Instance;
use crate::store::{self, Store};
use receipt::Move;
use std::fs::{self, File};
use std::io;
use std::path::Path;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Refusal {
    code: String,
    message: String,
    details: Map<String, Value>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    request: Request,
    issuer: String,
    principal: String,
    authorization: Proof,
    cause: Proof,
    evaluators: BTreeMap<String, Verdict>,
    // Delayed accounting applies to the exact prior receipt. The current
    // run and the actual disposition of that generation remain immutable.
    accounted: Option<Gate>,
    invocation: String,
    assignment: Option<Assignment>,
    definition_hash: String,
    original: String,
    at: String,
    definition: Option<Definition>,
    evidence: BTreeMap<String, Proof>,
    input: Option<input::Qualified>,
    row: String,
    run: Option<Run>,
    event: Option<Event>,
    refusal: Option<Refusal>,
    previous: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ledger {
    version: u8,
    head: String,
    records: Vec<Record>,
}

/// Read-only Board assignment authority used by the production M29 receipt
/// reader. The host supplies exactly one Board-owned held M12 readback callback.
/// This fence does not join a M29 E160 to the M71 invocation or definition hash.
pub(crate) struct BoardAssignmentAuthority {
    store: Store,
    readback: Box<dyn M12AssignmentReadback>,
}

impl BoardAssignmentAuthority {
    pub(crate) fn new(store: Store, readback: Box<dyn M12AssignmentReadback>) -> Self {
        Self { store, readback }
    }
}

impl Authority for BoardAssignmentAuthority {
    #[implements("FR-026-AC-6", "FR-026-AC-7")]
    fn acquire(&self, run: &str, key: &str) -> Result<Box<dyn Fence + '_>> {
        let assignment = {
            let _lock = self.store.lock()?;
            let ledger = Ledger::open(self.store.root(), &synchronize)?;
            let mut admissions = ledger.records.iter().filter(|record| {
                record.row == "M71-admission"
                    && record.request.run == run
                    && record.request.key == key
                    && matches!(record.request.command, Command::Create)
                    && record
                        .event
                        .as_ref()
                        .is_some_and(|event| event.payload["event_kind"] == "E284")
            });
            let admission = admissions
                .next()
                .ok_or_else(|| unknown("M71 admission for Board assignment read"))?;
            if admissions.next().is_some() {
                return Err(unknown("ambiguous M71 admission for Board assignment read"));
            }
            let current = ledger
                .current(run)
                .ok_or_else(|| unknown("M71 current run for Board assignment read"))?;
            if current.assignment != admission.assignment
                || current.definition != admission.definition_hash
                || current.invocation != admission.invocation
            {
                return Err(unknown("M71 current assignment binding"));
            }
            let assignment = admission
                .assignment
                .clone()
                .ok_or_else(|| unknown("M71 assignment binding"))?;
            assignment
        };
        let fence = self
            .readback
            .acquire_current_assignment(run, key, &assignment)
            .ok_or_else(|| unknown("Board M12 current assignment readback"))?;
        let cut = fence.cut();
        let assignment_matches = cut.assignment.as_ref() == Some(&assignment)
            && cut.current_assignment.as_ref() == Some(&assignment)
            && matches!(
                cut.consumer.as_ref(),
                Some(Consumer::Board(current)) if current == &assignment
            );
        if cut.original.run != run
            || cut.original.key != key
            || cut.original.command != Command::Read
            || !cut.read
            || cut.read_token
            || !assignment_matches
        {
            return Err(unknown("Board M12 assignment mismatch"));
        }
        Ok(fence)
    }
}

/// Production M70 read authority. Flow resolves the exact E284 and current
/// E287/E288 from its protected ledger, then asks the M70 owner for its held
/// enrollment fence. The final M71 current-record check runs again while that
/// fence is held.
pub(crate) struct M71AssuranceAuthority<'a, Q> {
    store: Store,
    enrollment: &'a dyn M70AssuranceEnrollment<Q>,
    query: &'a Q,
}

struct M71AssuranceFence<'a> {
    cut: Cut,
    enrollment: Box<dyn Fence + 'a>,
}

impl Fence for M71AssuranceFence<'_> {
    fn cut(&self) -> &Cut {
        &self.cut
    }

    fn now(&self) -> Result<String> {
        self.enrollment.now()
    }
}

impl<'a, Q> M71AssuranceAuthority<'a, Q> {
    fn new(store: Store, enrollment: &'a dyn M70AssuranceEnrollment<Q>, query: &'a Q) -> Self {
        Self {
            store,
            enrollment,
            query,
        }
    }
}

impl<Q> Authority for M71AssuranceAuthority<'_, Q> {
    #[implements("FR-026-AC-6", "FR-026-AC-7", "FR-026-AC-8")]
    fn acquire(&self, run: &str, key: &str) -> Result<Box<dyn Fence + '_>> {
        let (request, admission, gate, assignment) = {
            let _lock = self.store.lock()?;
            let ledger = Ledger::open(self.store.root(), &synchronize)?;
            let current = ledger
                .current(run)
                .ok_or_else(|| unknown("M70 current workflow run"))?;
            let admission = unique_m71_admission(&ledger, run)?;
            if admission.request.key.trim().is_empty()
                || admission.invocation != current.invocation
                || admission.definition_hash != current.definition
                || admission.assignment != current.assignment
            {
                return Err(unknown("M70 current admission binding"));
            }
            let mut decisions = ledger.records.iter().filter_map(|record| {
                let event = record.event.as_ref()?;
                let event_kind = event.payload["event_kind"].as_str()?;
                (record.row.starts_with("M72-")
                    && record.request.run == run
                    && record.request.key == key
                    && matches!(event_kind, "E287" | "E288")
                    && current_gate_matches(
                        record,
                        current,
                        event,
                        &Proof {
                            authority: "ix-flow".into(),
                            reference: event.id.clone(),
                        },
                    ))
                .then_some((record, event))
            });
            let (_decision, event) = decisions
                .next()
                .ok_or_else(|| unknown("M70 current gate decision"))?;
            if decisions.next().is_some() {
                return Err(unknown("M70 current gate decision"));
            }
            let gate = Proof {
                authority: "ix-flow".into(),
                reference: event.id.clone(),
            };
            let admission_event = admission
                .event
                .as_ref()
                .ok_or_else(|| unknown("M70 E284 admission"))?;
            let receipt = m71_original_receipt(admission, admission_event)?;
            (
                Request {
                    run: current.id.clone(),
                    key: key.to_owned(),
                    revision: current.revision,
                    gate: None,
                    command: Command::Read,
                },
                receipt,
                gate,
                current.assignment.clone(),
            )
        };
        if request.key.trim().is_empty() {
            return Err(unknown("M70 read key"));
        }
        let fence = self
            .enrollment
            .acquire_current_enrollment(&request, &admission, &gate, self.query)
            .ok_or_else(|| unknown("M70 current enrollment"))?;
        let owner_cut = fence.cut();
        if owner_cut.root != *self.store.root()
            || owner_cut.original != request
            || !owner_cut.read
            || owner_cut.read_token
            || !matches!(owner_cut.consumer.as_ref(), Some(Consumer::Assurance))
            || owner_cut.invocation != admission.correlation_id
            || owner_cut.definition_hash != admission.definition_hash
            || owner_cut
                .assignment
                .as_ref()
                .is_some_and(|owner_assignment| Some(owner_assignment) != assignment.as_ref())
            || owner_cut
                .current_assignment
                .as_ref()
                .is_some_and(|owner_assignment| Some(owner_assignment) != assignment.as_ref())
        {
            return Err(unknown("M70 assurance read scope"));
        }
        let cause = Proof {
            authority: "M71".into(),
            reference: admission.id.clone(),
        };
        provenance(
            &request,
            &owner_cut.issuer,
            &owner_cut.authorization,
            &cause,
        )?;
        let cut = Cut {
            root: self.store.root().to_owned(),
            authorization: owner_cut.authorization.clone(),
            cause,
            original: request,
            invocation: admission.correlation_id.clone(),
            definition_hash: admission.definition_hash.clone(),
            principal: owner_cut.principal.clone(),
            actor: owner_cut.actor,
            role: owner_cut.role.clone(),
            issuer: owner_cut.issuer.clone(),
            assignment: assignment.clone(),
            current_assignment: assignment,
            consumer: Some(Consumer::Assurance),
            contracts: owner_cut.contracts.clone(),
            facts: owner_cut.facts.clone(),
            permitted: Some(true),
            read: true,
            read_token: false,
            human: None,
            presentation: None,
            automatic: None,
            capability: None,
            cleared: None,
            delegate_for: None,
            custody: None,
            verdicts: BTreeMap::new(),
            clock: None,
            wait: None,
        };
        Ok(Box::new(M71AssuranceFence {
            cut,
            enrollment: fence,
        }))
    }
}

fn unique_m71_admission<'a>(ledger: &'a Ledger, run: &str) -> Result<&'a Record> {
    let mut admissions = ledger.records.iter().filter(|record| {
        record.row == "M71-admission"
            && record.request.run == run
            && matches!(record.request.command, Command::Create)
            && record
                .event
                .as_ref()
                .is_some_and(|event| event.payload["event_kind"] == "E284")
    });
    let admission = admissions
        .next()
        .ok_or_else(|| unknown("M70 E284 admission"))?;
    if admissions.next().is_some() {
        return Err(unknown("ambiguous M70 E284 admission"));
    }
    Ok(admission)
}

fn io(e: io::Error) -> CoreError {
    CoreError::command_failed(e.to_string())
}

impl Ledger {
    #[implements("FR-026-AC-6")]
    fn open(root: &Path, sync: &dyn Fn(&Path) -> io::Result<()>) -> Result<Self> {
        let path = root.join("governed.json");
        if path.is_symlink() {
            return Err(unknown("ledger location"));
        }
        let bytes = match fs::read(&path) {
            Ok(data) => data,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    version: 1,
                    head: GENESIS_HASH.into(),
                    records: Vec::new(),
                })
            }
            Err(e) => return Err(io(e)),
        };
        let ledger: Self = serde_json::from_slice(&bytes).map_err(|_| unknown("ledger format"))?;
        ledger.verify()?;
        File::open(&path).and_then(|f| f.sync_all()).map_err(io)?;
        sync(root).map_err(io)?;
        if fs::read(path).map_err(io)? != bytes {
            return Err(unknown("ledger head"));
        }
        Ok(ledger)
    }
    #[implements("FR-026-AC-6")]
    fn verify(&self) -> Result<()> {
        if self.version != 1 || self.records.is_empty() {
            return Err(unknown("ledger version"));
        }
        let mut previous = GENESIS_HASH.to_owned();
        let mut keys = BTreeSet::new();
        let mut invocations = BTreeSet::new();
        let mut originals = BTreeMap::new();
        let mut accounted = BTreeSet::new();
        let mut consumed = BTreeSet::new();
        let mut heads = BTreeMap::<&str, &Run>::new();
        let mut events = BTreeMap::<&str, Vec<Value>>::new();
        for (index, record) in self.records.iter().enumerate() {
            let q = &record.request;
            provenance(q, &record.issuer, &record.authorization, &record.cause)?;
            for (name, verdict) in &record.evaluators {
                run::verify_verdict(&record.evidence, name, verdict)?;
            }
            if record.previous != previous
                || !keys.insert((&record.issuer, &q.key))
                || record.original.is_empty()
            {
                return Err(unknown("original record"));
            }
            previous = digest(record)?;
            if record.refusal.is_some() {
                if record.event.is_some() || record.run.is_some() {
                    return Err(unknown("refusal"));
                }
                continue;
            }
            let r = record.run.as_ref().ok_or_else(|| unknown("run"))?;
            if q.run != r.id
                || record.invocation != r.invocation
                || record.assignment != r.assignment
                || record.definition_hash != r.definition
            {
                return Err(unknown("run identity"));
            }
            if let Some(prior) = heads.insert(&q.run, r) {
                if q.command == Command::Account {
                    let id = gate_source(&record.evidence)?;
                    let source = originals
                        .get(id)
                        .copied()
                        .ok_or_else(|| unknown("original gate receipt"))?;
                    let historical = accounting_view(prior, q, source, &self.records[..index])?;
                    let view = historical.as_ref().unwrap_or(prior);
                    let mut expected = view.gate()?.clone();
                    let n = gate::account(view, &mut expected)?;
                    expected.compare.revision = bump(expected.compare.revision)?;
                    let fact = if n.is_multiple_of(2) { "E285" } else { "E504" };
                    let mut live = prior.clone();
                    if historical.is_none() {
                        live.gate = Some(expected.clone());
                    }
                    if r != &live
                        || record.event.is_some()
                        || record.accounted.as_ref() != historical.as_ref().map(|_| &expected)
                        || expected.state != GateState::Superseded
                        || record.row != selection::Binding::gate(n)?.id()
                        || consumed.contains(expected.original.e505.as_str())
                        || !accounted.insert(expected.original.e505.clone())
                        || record.evidence.get(fact).is_none_or(|e| {
                            e.authority != "M71" || Some(&e.reference) != expected.outcome.as_ref()
                        })
                    {
                        return Err(unknown("delayed accounting"));
                    }
                } else if record.accounted.is_some() || prior.compare() != q.gate {
                    return Err(unknown("gate compare"));
                }
                if prior.definition != r.definition
                    || prior.invocation != r.invocation
                    || prior.revision != q.revision
                    || r.revision
                        != if record.row.starts_with("M71-") {
                            bump(prior.revision)?
                        } else {
                            prior.revision
                        }
                {
                    return Err(unknown("run revision"));
                }
                if record.row.starts_with("M72-")
                    && record.row != "M72-admission"
                    && record.accounted.is_none()
                    && r.gate()?.compare.revision != bump(prior.gate()?.compare.revision)?
                {
                    return Err(unknown("gate revision"));
                }
            } else if record.row != "M71-admission"
                || !invocations.insert(&r.invocation)
                || !matches!(q.command, Command::Create)
                || r.revision != 0
                || r.state != State::Created
                || digest(
                    record
                        .definition
                        .as_ref()
                        .ok_or_else(|| unknown("definition"))?,
                )? != r.definition
            {
                return Err(unknown("genesis"));
            }
            if let Some(e) = &record.event {
                if e.id != record.original
                    || e.ts != record.at
                    || e.actor.id != record.principal
                    || e.payload["authority_reference"]
                        != json!({"kind":"authority","issuer":record.authorization.authority,"issued_id":record.authorization.reference})
                    || e.payload["causation_event_id"]
                        != json!({"kind":"event","issuer":record.cause.authority,"issued_id":record.cause.reference})
                    || e.payload["event_id"]["issued_id"] != e.id
                    || e.payload["correlation_id"] != r.invocation
                {
                    return Err(unknown("occurrence"));
                }
                events.entry(&q.run).or_default().push(encode(e)?);
            }
            if originals.insert(record.original.as_str(), record).is_some() {
                return Err(unknown("duplicate receipt"));
            }
            verify_joins(r, &originals)?;
            if let Some((p, _)) = &r.committed {
                consumed.insert(p.e505.as_str());
            }
        }
        if self.head != previous {
            return Err(unknown("ledger head"));
        }
        for chain in events.values() {
            if !verify_chain(chain)?.ok {
                return Err(unknown("FR-013"));
            }
        }
        Ok(())
    }
    fn current(&self, id: &str) -> Option<&Run> {
        self.records
            .iter()
            .rev()
            .filter(|x| x.request.run == id)
            .find_map(|x| x.run.as_ref())
    }
    fn original(&self, q: &Request, cut: &Cut) -> Option<&Record> {
        self.records
            .iter()
            .find(|x| x.issuer == cut.issuer && x.request.key == q.key)
    }
    #[implements("FR-026-AC-6")]
    fn append(
        &mut self,
        root: &Path,
        record: Record,
        sync: &dyn Fn(&Path) -> io::Result<()>,
    ) -> Result<()> {
        self.head = digest(&record)?;
        self.records.push(record);
        self.verify()?;
        let bytes = serde_json::to_vec(self).map_err(|_| unknown("ledger encoding"))?;
        // Verify that what we are about to publish can be read back.
        serde_json::from_slice::<Self>(&bytes)
            .map_err(|_| unknown("ledger format"))?
            .verify()?;
        store::replace(&root.join("governed.json"), &bytes, true)?;
        sync(root).map_err(io)
    }
}

#[implements("FR-026-AC-3", "FR-026-AC-6")]
fn gate_source(facts: &BTreeMap<String, Proof>) -> Result<&str> {
    facts
        .get("M72-GateBinding")
        .filter(|p| p.authority == "M72")
        .map(|p| p.reference.as_str())
        .ok_or_else(|| unknown("M72-GateBinding"))
}

/// A delayed pending view is reconstructed from the independently named
/// M72 receipt at the current M71 cut. Never install it as the active gate.
#[implements("FR-026-AC-3", "FR-026-AC-6")]
fn accounting_view(
    current: &Run,
    q: &Request,
    source: &Record,
    history: &[Record],
) -> Result<Option<Run>> {
    let old = source
        .run
        .as_ref()
        .ok_or_else(|| unknown("pending gate receipt"))?;
    let g = old.current_gate()?;
    if q.command != Command::Account
        || q.gate.as_ref() != Some(&g.compare)
        || !source.row.starts_with("M72-")
        || source.accounted.is_some()
        || current.id != old.id
        || current.definition != old.definition
        || current.invocation != old.invocation
        || current.revision < old.revision
    {
        return Err(unknown("displaced gate"));
    }
    // An earlier pending snapshot is never authority over the actual head.
    // A spent or deferred gate cannot qualify for an unapplied B30 release.
    let head = history
        .iter()
        .rev()
        .filter_map(|rec| rec.run.as_ref())
        .filter(|run| run.id == current.id)
        .filter_map(|run| run.gate.as_ref())
        .find(|gate| gate.original.same(&g.original));
    if head != Some(g) {
        return Err(unknown("current gate revision"));
    }
    if current.compare() == q.gate
        && (current.pending.is_some()
            || matches!(
                g.state,
                GateState::Acknowledged | GateState::AutoAcknowledged
            ))
    {
        return if current.gate()? == g {
            Ok(None)
        } else {
            Err(unknown("original gate receipt"))
        };
    }
    let release = history
        .iter()
        .find(|rec| {
            rec.row == "M71-B30"
                && rec.request.run == q.run
                && rec.request.gate == q.gate
                && rec
                    .run
                    .as_ref()
                    .is_some_and(|run| run.gate.as_ref() == Some(g) && run.pending.is_none())
        })
        .and_then(|rec| rec.run.as_ref())
        .ok_or_else(|| unknown("original release"))?;
    if !matches!(g.state, GateState::Proposed | GateState::Open)
        || g.deferred.is_some()
        || g.outcome.is_some()
    {
        return Err(unknown("original release"));
    }
    if current.compare() == q.gate && current.state == State::Cancelled && current.gate()? == g {
        return Ok(None);
    }
    if current.state == State::Cancelled
        || current
            .committed
            .as_ref()
            .is_none_or(|(p, _)| p.predecessor < release.revision)
    {
        return Err(unknown("displacing E285"));
    }
    let mut view = current.clone();
    view.gate = Some(g.clone());
    Ok(Some(view))
}

#[implements("FR-026-AC-3", "FR-026-AC-6")]
fn expose_account(reply: &mut Reply, gate: Option<&Gate>) {
    if let Some(g) = gate {
        reply.instance.0["accountedGate"] =
            json!({"gate":g.compare,"state":g.state,"advance":g.original.e505,"outcome":g.outcome});
    }
}

/// Each live reservation, decision and phase must be backed by its own
/// original protected occurrence, even when a later snapshot looks complete.
#[implements("FR-026-AC-6")]
fn verify_joins(r: &Run, records: &BTreeMap<&str, &Record>) -> Result<()> {
    let issued = |id: &str, number: &str| -> Result<&Record> {
        records
            .get(id)
            .copied()
            .filter(|v| {
                v.request.run == r.id
                    && v.event
                        .as_ref()
                        .is_some_and(|e| e.payload["event_kind"] == number)
            })
            .ok_or_else(|| unknown(number))
    };
    let reserve = |p: &Reservation| -> Result<()> {
        let record = issued(&p.e505, "E505")?;
        if record.request.key != p.key
            || record.request.revision != p.predecessor
            || !record
                .run
                .as_ref()
                .and_then(|x| x.pending.as_ref())
                .is_some_and(|original| p.same(original))
        {
            return Err(unknown("reservation"));
        }
        Ok(())
    };
    if let Some(p) = &r.pending {
        reserve(p)?;
    }
    if let Some(id) = &r.cancellation {
        issued(id, "E504")?;
    }
    if let Some((p, id)) = &r.committed {
        reserve(p)?;
        let phase = issued(id, "E285")?;
        if phase
            .run
            .as_ref()
            .and_then(|x| x.committed.as_ref())
            .map(|(original, _)| original)
            != Some(p)
            || p.observed.is_none()
            || p.to != r.phase
        {
            return Err(unknown("phase consumption"));
        }
    }
    if let Some(g) = &r.gate {
        reserve(&g.original)?;
        let matched = |id: &str, number: &str| -> Result<()> {
            let source = issued(id, number)?;
            if source
                .run
                .as_ref()
                .and_then(|x| x.gate.as_ref())
                .is_none_or(|original| !original.original.same(&g.original))
            {
                return Err(unknown("foreign gate"));
            }
            Ok(())
        };
        if g.compare.generation != g.original.generation || g.compare.advance != g.original.key {
            return Err(unknown("gate binding"));
        }
        if let Some(id) = &g.deferred {
            matched(id, "E286")?;
        }
        if let Some(id) = &g.presented {
            matched(id, "E506")?;
        }
        let result = match g.state {
            GateState::Acknowledged | GateState::Refused => Some("E287"),
            GateState::AutoAcknowledged => Some("E288"),
            GateState::Expired => Some("E507"),
            _ => None,
        };
        if let Some(number) = result {
            matched(g.outcome.as_deref().ok_or_else(|| unknown(number))?, number)?;
        }
        for (id, row) in [
            (&g.registration, "M72-GateDeadlineArmed"),
            (&g.closed, "M72-GateDeadlineClosed"),
        ] {
            if let Some(id) = id {
                if records.get(id.as_str()).is_none_or(|source| {
                    source.request.run != r.id
                        || source.row != row
                        || source
                            .request
                            .gate
                            .as_ref()
                            .is_none_or(|x| x.generation != g.compare.generation)
                }) {
                    return Err(unknown(row));
                }
            }
        }
    }
    Ok(())
}

#[implements("FR-026-AC-6")]
fn synchronize(root: &Path) -> io::Result<()> {
    for path in root.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        File::open(path)?.sync_all()?;
    }
    Ok(())
}

#[implements("FR-026-AC-7", "FR-026-AC-8")]
pub(crate) fn check_local(root: &Path, id: &str) -> Result<()> {
    if Ledger::open(root, &synchronize)?.current(id).is_some() {
        return Err(unknown("governed request required"));
    }
    Ok(())
}

fn operation(command: &Command) -> Option<&'static str> {
    match command {
        Command::Hold { .. } => Some("hold"),
        Command::Resume { .. } => Some("resume"),
        Command::Cancel { .. } => Some("cancel"),
        _ => None,
    }
}
#[implements("FR-026-AC-5")]
fn refuse(
    q: &Request,
    code: ErrorCode,
    current: Option<&Run>,
    evidence: Option<&str>,
) -> CoreError {
    let mut details = json!({"code":code,"operation":operation(&q.command),"run":{"id":q.run},"request_key":{"id":q.key},"expected_revision":{"value":q.revision}});
    if let Some(reference) = evidence {
        details["capability_evidence"] = json!({"id":reference})
    }
    if let Some(r) = current {
        details["current_revision"] = json!({"value":r.revision});
        if code == ErrorCode::WorkflowControlCustodyPending {
            let Some(p) = &r.pending else {
                return unknown("original effect custody");
            };
            details["pending_reservation"] = json!({"id":p.e505});
        }
    }
    CoreError::new(code, code.as_str(), details)
}

/// These are immutable owner records scoped by the fence, independent of
/// the client's deduplication key and the generated result identity.
#[implements("FR-026-AC-1", "FR-026-AC-6", "FR-026-AC-7")]
fn provenance(q: &Request, issuer: &str, grant: &Proof, cause: &Proof) -> Result<()> {
    use Command::*;
    let owner = match q.command {
        Create => "Board",
        Due | Arm | Close => "M72-DeadlineClockAuthority",
        Decide | Approve { .. } | Refuse { .. } | Present { .. } => "M72",
        Observe => "M72",
        _ => "M71",
    };
    if grant.authority != issuer || grant.reference.trim().is_empty() || grant.reference == q.key {
        return Err(unknown("authority_reference"));
    }
    if cause.authority != owner
        || cause.reference.trim().is_empty()
        || cause.reference == q.key
        || (cause.authority == grant.authority && cause.reference == grant.reference)
    {
        return Err(unknown("causation_event_id"));
    }
    Ok(())
}

#[implements("FR-026-AC-6", "FR-026-AC-7")]
fn validate_scope(q: &Request, c: &Cut, r: Option<&Run>) -> Result<()> {
    selection::approved(c)?;
    if c.principal.trim().is_empty()
        || c.issuer.trim().is_empty()
        || c.invocation.trim().is_empty()
        || !c.read
    {
        return Err(unknown("reader authority"));
    }
    if c.assignment != c.current_assignment
        || c.assignment.as_ref().is_some_and(|a| {
            [
                &a.role.0,
                &a.role.1,
                &a.task.0,
                &a.task.1,
                &a.case.0,
                &a.case.1,
                &a.case.2,
                &a.assignment.0,
            ]
            .iter()
            .any(|s| s.trim().is_empty())
        })
    {
        return Err(unknown("M29 assignment"));
    }
    if let Some(r) = r {
        if c.invocation != r.invocation
            || c.assignment != r.assignment
            || c.definition_hash != r.definition
        {
            return Err(unknown("invocation scope"));
        }
    }
    if q.key.trim().is_empty() || c.original.key != q.key || c.original.run != q.run {
        return Err(unknown("original request"));
    }
    if let Some(observer) = &c.consumer {
        let bound = match observer {
            Consumer::Board(a) => c.assignment.as_ref() == Some(a),
            Consumer::Duty(id, invocation) => !id.trim().is_empty() && invocation == &c.invocation,
            Consumer::Assurance | Consumer::Qualification => true,
        };
        if !bound || q.command != Command::Read || c.read_token {
            return Err(unknown("observation scope"));
        }
    }
    Ok(())
}

#[implements("FR-026-AC-5", "FR-026-AC-6")]
fn compare(ctx: &Context<'_>, r: &Run) -> Result<()> {
    let q = ctx.request;
    let control = operation(&q.command).is_some();
    if control {
        match &ctx.cut.capability {
            Some(Capability::Enabled {
                implementation,
                approval,
            }) if implementation == env!("IX_FLOW_SOURCE_REVISION")
                && implementation.len() == 40
                && !approval.is_empty() => {}
            Some(Capability::Disabled(proof)) if !proof.is_empty() => {
                return Err(refuse(
                    q,
                    ErrorCode::WorkflowControlUnsupported,
                    None,
                    Some(proof),
                ))
            }
            _ => {
                return Err(refuse(
                    q,
                    ErrorCode::WorkflowControlCapabilityUnverified,
                    None,
                    None,
                ))
            }
        }
    }
    if r.revision != q.revision {
        return Err(if control {
            refuse(q, ErrorCode::StateVersionMismatch, Some(r), None)
        } else {
            CoreError::new(
                ErrorCode::StateVersionMismatch,
                "run revision changed",
                json!({"current_revision":r.revision,"reservation":r.pending.as_ref().map(|p|&p.e505),"outcome":r.gate.as_ref().and_then(|g|g.outcome.as_ref().or(g.deferred.as_ref())),"committed":r.committed.as_ref().map(|(_,id)|id)}),
            )
        });
    }
    let expected = r.compare();
    if expected != q.gate {
        if matches!(q.command, Command::Approve { .. } | Command::Refuse { .. })
            && expected
                .as_ref()
                .zip(q.gate.as_ref())
                .is_none_or(|(a, b)| a.generation != b.generation || a.advance != b.advance)
        {
            return Err(error(ErrorCode::GateTokenInvalid));
        }
        if control {
            return Err(refuse(q, ErrorCode::StateVersionMismatch, Some(r), None));
        }
        return Err(CoreError::new(
            ErrorCode::StateVersionMismatch,
            "gate revision changed",
            json!({"current_revision":r.revision,"current_gate":expected}),
        ));
    }
    Ok(())
}

fn gate_action(command: &Command) -> bool {
    use Command::*;
    matches!(
        command,
        Propose
            | Evaluate
            | Decide
            | Present { .. }
            | Approve { .. }
            | Refuse { .. }
            | Arm
            | Due
            | Close
            | Account
    )
}

/// T17 retains processed denials, including permission decisions made
/// before row selection. A missing precondition is still retryable.
#[implements("FR-026-AC-1", "FR-026-AC-3", "FR-026-AC-6")]
fn definitive(c: &Cut, err: &CoreError) -> bool {
    let command = &c.original.command;
    if err.code == ErrorCode::EvidenceUnknown
        || err.details.get("selection").and_then(Value::as_str) == Some("waiting")
    {
        return false;
    }
    if operation(command).is_some()
        || *command == Command::Create
        || matches!(
            err.code,
            ErrorCode::GateTokenInvalid | ErrorCode::StateVersionMismatch
        )
    {
        return true;
    }
    gate_action(command)
        && err.code == ErrorCode::WorkflowBlocked
        && (c.permitted == Some(false) || !matches!(command, Command::Evaluate))
}

#[implements("FR-026-AC-1", "FR-026-AC-5", "FR-026-AC-7")]
fn decide(ctx: &Context<'_>, r: Option<&Run>) -> Result<Move> {
    use Command::*;
    let q = ctx.request;
    if ctx.cut.permitted != Some(true) {
        if operation(&q.command).is_some() {
            return Err(refuse(
                q,
                if ctx.cut.permitted.is_none() {
                    ErrorCode::WorkflowControlAuthorityUnverified
                } else {
                    ErrorCode::WorkflowControlDenied
                },
                None,
                None,
            ));
        }
        if ctx.cut.permitted.is_none() {
            return Err(unknown("actor permission"));
        }
        return Err(if matches!(q.command, Approve { .. } | Refuse { .. }) {
            error(ErrorCode::GateTokenInvalid)
        } else {
            blocked()
        });
    }
    if q.command == Create {
        if r.is_some() {
            return Err(error(ErrorCode::StateVersionMismatch));
        }
        return run::admit(ctx);
    }
    let r = r.ok_or_else(|| error(ErrorCode::InstanceNotFound))?;
    if matches!(q.command, Read | Recipe { .. }) {
        return ctx.movement(r.clone(), "read".into(), None);
    }
    compare(ctx, r)?;
    if gate_action(&q.command) {
        gate::transition(ctx, r)
    } else {
        run::transition(ctx, r).map_err(|e| {
            if operation(&q.command).is_none() || e.code == ErrorCode::EvidenceUnknown {
                return e;
            }
            let code = if e.code == ErrorCode::WorkflowControlCustodyPending {
                ErrorCode::WorkflowControlCustodyPending
            } else {
                ErrorCode::WorkflowControlInapplicable
            };
            refuse(q, code, Some(r), None)
        })
    }
}

/// Native projection returned by a workflow operation.
#[derive(Debug)]
pub struct Reply {
    /// Projected current run state.
    pub instance: Instance,
    /// Newly committed event receipts visible to this reader.
    pub events: Vec<Event>,
    /// Whether the selected operation ended at a declared gate deferral.
    pub deferred: bool,
    /// Native recipe steps when the request selected a recipe read.
    pub steps: Vec<crate::definition::RecipeStep>,
}
#[implements("FR-026-AC-6", "FR-026-AC-7")]
fn project(
    run: &Run,
    row: &str,
    c: &Cut,
    events: Vec<Event>,
    replay: bool,
    receipt: Option<(&str, &BTreeMap<String, Proof>)>,
) -> Result<Reply> {
    let gate = run.gate.as_ref();
    let live = gate.filter(|g| {
        matches!(
            g.state,
            GateState::Deferred | GateState::AwaitingAcknowledgement
        ) && run.state != State::Cancelled
    });
    let deferred = matches!(row, "M71-B17" | "M71-B31" | "M71-B35" | "M72-B09");
    if deferred && !c.read_token {
        return Err(unknown("gate reference access"));
    }
    let mut open = Vec::new();
    if let Some(g) = live.filter(|_| c.read_token) {
        open.push(
            json!({"token":g.token,"from":g.original.from,"to":g.original.to,"state":g.state}),
        );
    }
    let display = run.compare();
    let mut instance = Instance(
        json!({"id":run.id,"phase":run.phase,"stateVersion":run.revision,"lifecycle":run.state,"binding":row,"gate":display,"gateState":gate.map(|g|g.state),"openGates":open,"defHash":run.definition,"missing":run.missing,"prerequisites":gate.map(|g|&g.missing),"replay":replay}),
    );
    if let Some((id, evidence)) = receipt {
        instance.0["receipt"] = json!({"id":id,"evidence":evidence});
    }
    instance.0["records"] = json!({
        "advance":run.pending.as_ref().map(|p|&p.e505),
        "deferred":gate.and_then(|g|g.deferred.as_ref()),
        "outcome":gate.and_then(|g|g.outcome.as_ref()),
        "phase":run.committed.as_ref().map(|(_,id)|id),
        "cancellation":run.cancellation,
    });
    let events = if replay {
        Vec::new()
    } else {
        events
            .into_iter()
            .filter(|e| {
                c.read_token
                    || !matches!(
                        e.kind.as_str(),
                        "gate.deferred" | "gate.presented" | "gate.acknowledged"
                    )
            })
            .collect()
    };
    Ok(Reply {
        instance,
        events,
        deferred,
        steps: Vec::new(),
    })
}

#[implements("FR-026-AC-8")]
pub(crate) fn execute(
    store: &Store,
    authority: &dyn Authority,
    q: &Request,
    definition: Option<&Pinned>,
) -> Result<Reply> {
    transact(store, authority, q, definition, &synchronize)
}

/// Read the workflow decision named by an authenticated assurance source
/// while keeping the owner fence held through the caller's observation.
pub(crate) fn assurance_readback<Q, T>(
    store: &Store,
    gate_proof: &Proof,
    query: &Q,
    enrollment: &dyn M70AssuranceEnrollment<Q>,
    visit: impl FnOnce(&AssuranceReadCut, &Reply, &Q, &AssuranceEvent) -> T,
) -> Result<T> {
    let located = locate_decision(store, gate_proof, &synchronize)?;
    let request = located.read_request;
    let admission_request = located.admission_request;
    let decision = located.decision;
    let mut result = None;
    let mut visit = Some(visit);
    let authority = M71AssuranceAuthority::new(store.clone(), enrollment, query);
    let mut observe = |cut: &Cut, reply: &Reply, _decision: &Proof| {
        if let Some(visit) = visit.take() {
            let safe_cut = AssuranceReadCut::from_owner(cut, admission_request.clone());
            result = Some(visit(&safe_cut, reply, query, &decision));
        }
    };
    transact_inner(
        store,
        &authority,
        &request,
        None,
        &synchronize,
        Some(gate_proof),
        Some(&mut observe),
        None,
        None,
    )?;
    result.ok_or_else(|| unknown("assurance readback callback"))
}

/// Read the persisted M71 E284 original selected by an exact Flow EventId.
/// The owner resolves the record before invoking the authenticated M29 owner,
/// then keeps both the owner fence and ledger lock through the visitor.
#[implements("FR-026-AC-6", "FR-026-AC-8")]
pub(crate) fn m71_original_readback<Q, T>(
    store: &Store,
    authority: &dyn Authority,
    proof: &Proof,
    query: &Q,
    visit: impl FnOnce(&M71OriginalReadCut, &M71OriginalReceipt, &Q) -> T,
) -> Result<T> {
    if proof.authority != "ix-flow" || proof.reference.trim().is_empty() {
        return Err(unknown("M71 admission identity"));
    }
    if !store.root().is_absolute()
        || store.root().is_symlink()
        || (store.root().try_exists().map_err(io)?
            && fs::canonicalize(store.root()).map_err(io)? != store.root())
    {
        return Err(unknown("owner state directory"));
    }
    let (read_request, admission_request) = {
        let ledger = Ledger::open(store.root(), &synchronize)?;
        let admission = m71_admission_record(&ledger, proof)?;
        let current = ledger
            .current(&admission.request.run)
            .ok_or_else(|| unknown("M71 workflow run"))?;
        (
            Request {
                run: current.id.clone(),
                key: admission.request.key.clone(),
                revision: current.revision,
                gate: None,
                command: Command::Read,
            },
            admission.request.clone(),
        )
    };

    let fence = authority.acquire(&read_request.run, &read_request.key)?;
    let cut = fence.cut();
    validate_scope(&read_request, cut, None)?;
    let assignment = match cut.consumer.as_ref() {
        Some(Consumer::Board(assignment)) if !cut.read_token => assignment,
        _ => return Err(unknown("M29 observation scope")),
    };
    provenance(&read_request, &cut.issuer, &cut.authorization, &cut.cause)?;
    if cut.assignment.as_ref() != Some(assignment)
        || cut.current_assignment.as_ref() != Some(assignment)
        || cut.original != read_request
        || !cut.read
        || cut.invocation.trim().is_empty()
        || cut.definition_hash.trim().is_empty()
    {
        return Err(unknown("M29 original request"));
    }
    if !cut.root.is_absolute()
        || store.root() != cut.root
        || (cut.root.try_exists().map_err(io)?
            && fs::canonicalize(&cut.root).map_err(io)? != cut.root)
    {
        return Err(unknown("owner state directory"));
    }
    if store
        .instance_path(&read_request.run)
        .try_exists()
        .map_err(io)?
    {
        return Err(unknown("store identity"));
    }

    let _lock = store.lock()?;
    let ledger = Ledger::open(store.root(), &synchronize)?;
    let admission = m71_admission_record(&ledger, proof)?;
    let current = ledger
        .current(&read_request.run)
        .ok_or_else(|| unknown("M71 workflow run"))?;
    let event = admission
        .event
        .as_ref()
        .ok_or_else(|| unknown("M71 E284 original"))?;
    if admission.request != admission_request
        || admission.request.run != read_request.run
        || admission.request.key != read_request.key
        || admission.assignment.as_ref() != Some(assignment)
        || admission.invocation != cut.invocation
        || admission.definition_hash != cut.definition_hash
        || current.invocation != cut.invocation
        || current.definition != cut.definition_hash
        || current.assignment.as_ref() != Some(assignment)
        || current.revision != read_request.revision
    {
        return Err(unknown("M29 admission binding"));
    }
    let receipt = m71_original_receipt(admission, event)?;
    Ok(visit(
        &M71OriginalReadCut {
            original: read_request,
            admission_request,
            authorization: cut.authorization.clone(),
            cause: cut.cause.clone(),
            invocation: cut.invocation.clone(),
            definition_hash: cut.definition_hash.clone(),
            principal: cut.principal.clone(),
            actor: cut.actor.clone(),
            role: cut.role.clone(),
            issuer: cut.issuer.clone(),
            assignment: assignment.clone(),
            current_assignment: assignment.clone(),
            consumer: Consumer::Board(assignment.clone()),
            read: true,
            read_token: false,
        },
        &receipt,
        query,
    ))
}

/// Read an immutable M71 E284 original under the authenticated initiating
/// duty consumer. Flow resolves the run and key from that protected original.
pub(crate) fn m71_duty_readback<Q, T>(
    store: &Store,
    authority: &dyn Authority,
    proof: &Proof,
    query: &Q,
    visit: impl FnOnce(&M71DutyReadCut, &M71OriginalReceipt, &Q) -> T,
) -> Result<T> {
    if proof.authority != "ix-flow" || proof.reference.trim().is_empty() {
        return Err(unknown("M71 admission identity"));
    }
    if !store.root().is_absolute()
        || store.root().is_symlink()
        || (store.root().try_exists().map_err(io)?
            && fs::canonicalize(store.root()).map_err(io)? != store.root())
    {
        return Err(unknown("owner state directory"));
    }
    let (read_request, admission_request) = {
        let ledger = Ledger::open(store.root(), &synchronize)?;
        let admission = m71_admission_record(&ledger, proof)?;
        let current = ledger
            .current(&admission.request.run)
            .ok_or_else(|| unknown("M71 workflow run"))?;
        (
            Request {
                run: current.id.clone(),
                key: admission.request.key.clone(),
                revision: current.revision,
                gate: None,
                command: Command::Read,
            },
            admission.request.clone(),
        )
    };

    let fence = authority.acquire(&read_request.run, &read_request.key)?;
    let cut = fence.cut();
    validate_scope(&read_request, cut, None)?;
    let duty = match cut.consumer.as_ref() {
        Some(Consumer::Duty(duty, invocation))
            if !cut.read_token && !duty.trim().is_empty() && invocation == &cut.invocation =>
        {
            duty
        }
        _ => return Err(unknown("M68 observation scope")),
    };
    provenance(&read_request, &cut.issuer, &cut.authorization, &cut.cause)?;
    if cut.assignment != cut.current_assignment
        || cut.original != read_request
        || !cut.read
        || cut.invocation.trim().is_empty()
        || cut.definition_hash.trim().is_empty()
    {
        return Err(unknown("M68 original request"));
    }
    if !cut.root.is_absolute()
        || store.root() != cut.root
        || (cut.root.try_exists().map_err(io)?
            && fs::canonicalize(&cut.root).map_err(io)? != cut.root)
    {
        return Err(unknown("owner state directory"));
    }
    if store
        .instance_path(&read_request.run)
        .try_exists()
        .map_err(io)?
    {
        return Err(unknown("store identity"));
    }

    let _lock = store.lock()?;
    let ledger = Ledger::open(store.root(), &synchronize)?;
    let admission = m71_admission_record(&ledger, proof)?;
    let current = ledger
        .current(&read_request.run)
        .ok_or_else(|| unknown("M71 workflow run"))?;
    let event = admission
        .event
        .as_ref()
        .ok_or_else(|| unknown("M71 E284 original"))?;
    if admission.request != admission_request
        || admission.request.run != read_request.run
        || admission.request.key != read_request.key
        || admission.assignment != cut.assignment
        || admission.invocation != cut.invocation
        || admission.definition_hash != cut.definition_hash
        || current.invocation != cut.invocation
        || current.definition != cut.definition_hash
        || current.assignment != cut.assignment
        || current.revision != read_request.revision
    {
        return Err(unknown("M68 admission binding"));
    }
    let receipt = m71_original_receipt(admission, event)?;
    Ok(visit(
        &M71DutyReadCut {
            original: read_request,
            admission_request,
            authorization: cut.authorization.clone(),
            cause: cut.cause.clone(),
            invocation: cut.invocation.clone(),
            definition_hash: cut.definition_hash.clone(),
            principal: cut.principal.clone(),
            actor: cut.actor.clone(),
            role: cut.role.clone(),
            issuer: cut.issuer.clone(),
            assignment: cut.assignment.clone(),
            current_assignment: cut.current_assignment.clone(),
            duty: duty.clone(),
            consumer: Consumer::Duty(duty.clone(), cut.invocation.clone()),
            read: true,
            read_token: false,
        },
        &receipt,
        query,
    ))
}

fn m71_admission_record<'a>(ledger: &'a Ledger, proof: &Proof) -> Result<&'a Record> {
    let mut records = ledger.records.iter().filter(|record| {
        record.row == "M71-admission"
            && record.event.as_ref().is_some_and(|event| {
                event.id == proof.reference
                    && event.payload["event_kind"] == "E284"
                    && event.payload["event_id"]["kind"] == "event"
                    && event.payload["event_id"]["issuer"] == proof.authority
                    && event.payload["event_id"]["issued_id"] == proof.reference
            })
    });
    let record = records.next().ok_or_else(|| unknown("M71 E284 original"))?;
    if records.next().is_some() || !matches!(record.request.command, Command::Create) {
        return Err(unknown("ambiguous M71 E284 original"));
    }
    Ok(record)
}

#[implements("FR-026-AC-6")]
fn m71_original_receipt(record: &Record, event: &Event) -> Result<M71OriginalReceipt> {
    let wire = &event.payload;
    let issued = |value: &Value, kind: &str, issuer: &str| {
        value["kind"] == kind && value["issuer"] == issuer
    };
    let subject = &wire["subject_id"];
    let run_identity = &wire["payload"]["run_identity"];
    let definition = &wire["payload"]["definition"];
    let effect_intent = &wire["effect_intent_id"];
    let case_revision = &wire["case_revision"];
    let assignment_epoch = &wire["assignment_epoch"];
    let assignment = record.assignment.as_ref();
    let revision = wire["subject_revision"]["value"]
        .as_u64()
        .ok_or_else(|| unknown("M71 E284 subject revision"))?;
    let subject_id = subject["issued_id"]
        .as_str()
        .ok_or_else(|| unknown("M71 E284 run identity"))?;
    let definition_id = definition["issued_id"]
        .as_str()
        .ok_or_else(|| unknown("M71 E284 definition"))?;
    let invocation = effect_intent["issued_id"]
        .as_str()
        .ok_or_else(|| unknown("M71 E284 invocation"))?;
    if wire["event_kind"] != "E284"
        || wire["schema_version"] != "1"
        || wire["event_id"]["kind"] != "event"
        || wire["event_id"]["issuer"] != "ix-flow"
        || wire["event_id"]["issued_id"] != event.id
        || event.kind != "workflow.created"
        || wire["subject_kind"] != "workflow_run"
        || !issued(subject, "workflow_run", "ix-flow")
        || subject_id != record.request.run
        || !issued(run_identity, "workflow_run", "ix-flow")
        || run_identity["issued_id"] != subject_id
        || revision != 0
        || !issued(definition, "definition", "ix-flow")
        || definition_id != record.definition_hash
        || !issued(effect_intent, "effect_intent", "Board")
        || invocation != record.invocation
        || wire["correlation_id"] != record.invocation
        || match assignment {
            Some(assignment) => {
                !issued(case_revision, "case_revision", "Board")
                    || case_revision["issued_id"] != assignment.case.2
                    || assignment_epoch["value"] != assignment.assignment.1
            }
            None => !case_revision.is_null() || !assignment_epoch.is_null(),
        }
        || record.original != event.id
    {
        return Err(unknown("M71 E284 receipt binding"));
    }
    Ok(M71OriginalReceipt {
        id: event.id.clone(),
        kind: event.kind.clone(),
        issuer: wire["event_id"]["issuer"].as_str().unwrap().to_owned(),
        event_kind: "E284".into(),
        schema_version: wire["schema_version"].as_str().unwrap().to_owned(),
        hash: event.hash.clone(),
        subject_id: subject_id.to_owned(),
        subject_revision: revision,
        case_revision: assignment.map(|assignment| assignment.case.2.clone()),
        assignment_epoch: assignment.map(|assignment| assignment.assignment.1),
        correlation_id: record.invocation.clone(),
        effect_intent_kind: effect_intent["kind"].as_str().unwrap().to_owned(),
        effect_intent_issuer: effect_intent["issuer"].as_str().unwrap().to_owned(),
        effect_intent_id: invocation.to_owned(),
        definition_id: definition_id.to_owned(),
        definition_hash: record.definition_hash.clone(),
        canonical_bytes: crate::json::canonical(wire).into_bytes(),
    })
}

/// Read exact qualification originals while retaining the Flow owner fence
/// through the caller's M76 observation. The visitor receives no event payload
/// or gate token.
#[implements("FR-026-AC-6", "FR-026-AC-8")]
pub(crate) fn qualification_readback<Q, T>(
    store: &Store,
    authority: &dyn Authority,
    requested: &QualificationReadRequest,
    query: &Q,
    visit: impl FnOnce(&QualificationReadCut, &Reply, &Q, &QualificationReadback) -> T,
) -> Result<T> {
    let located = locate_qualification(store, requested, &synchronize)?;
    let mut result = None;
    let mut visit = Some(visit);
    let mut observe = |cut: &Cut, reply: &Reply, readback: &QualificationReadback| {
        if let Some(visit) = visit.take() {
            let safe_cut = QualificationReadCut::from_owner(cut, located.admission_request.clone());
            result = Some(visit(&safe_cut, reply, query, readback));
        }
    };
    transact_inner(
        store,
        authority,
        &located.read_request,
        None,
        &synchronize,
        None,
        None,
        Some(requested),
        Some(&mut observe),
    )?;
    result.ok_or_else(|| unknown("qualification readback callback"))
}

struct LocatedQualification {
    read_request: Request,
    admission_request: Request,
}

fn locate_qualification(
    store: &Store,
    requested: &QualificationReadRequest,
    sync: &dyn Fn(&Path) -> io::Result<()>,
) -> Result<LocatedQualification> {
    let _lock = store.lock()?;
    let ledger = Ledger::open(store.root(), sync)?;
    let (run_id, gate_key) = if let Some(gate) = &requested.gate {
        let gate_record = qualification_record(&ledger, gate)?;
        let gate_event = gate_record
            .event
            .as_ref()
            .ok_or_else(|| unknown("qualification gate original"))?;
        if !matches!(
            gate_event.payload["event_kind"].as_str(),
            Some("E286" | "E287" | "E288" | "E507")
        ) || !gate_record.row.starts_with("M72-")
        {
            return Err(unknown("qualification gate original"));
        }
        (
            gate_record.request.run.clone(),
            gate_record.request.key.clone(),
        )
    } else {
        let first = requested
            .accounting_for
            .first()
            .ok_or_else(|| unknown("qualification locator"))?;
        let (_, source) = qualification_accounting_source(&ledger, first)?;
        (source.request.run.clone(), source.request.key.clone())
    };
    let run_id = run_id.as_str();
    for reservation in &requested.accounting_for {
        let (_, source) = qualification_accounting_source(&ledger, reservation)?;
        if source.request.run != run_id {
            return Err(unknown("qualification accounting run binding"));
        }
    }
    let run = ledger
        .current(run_id)
        .ok_or_else(|| unknown("qualification workflow run"))?;
    let admission = qualification_admission(&ledger, run_id)?;
    Ok(LocatedQualification {
        read_request: Request {
            run: run.id.clone(),
            key: gate_key,
            revision: run.revision,
            gate: None,
            command: Command::Read,
        },
        admission_request: admission.request.clone(),
    })
}

fn qualification_admission<'a>(ledger: &'a Ledger, run_id: &str) -> Result<&'a Record> {
    let mut admissions = ledger
        .records
        .iter()
        .filter(|record| record.row == "M71-admission" && record.request.run == run_id);
    let admission = admissions
        .next()
        .ok_or_else(|| unknown("qualification M71 admission"))?;
    if admissions.next().is_some() {
        return Err(unknown("ambiguous qualification M71 admission"));
    }
    let event = admission
        .event
        .as_ref()
        .ok_or_else(|| unknown("qualification M71 admission"))?;
    if event.payload["event_kind"] != "E284"
        || !matches!(admission.request.command, Command::Create)
    {
        return Err(unknown("qualification M71 admission"));
    }
    Ok(admission)
}

fn qualification_record<'a>(ledger: &'a Ledger, proof: &Proof) -> Result<&'a Record> {
    if proof.authority != "ix-flow" || proof.reference.trim().is_empty() {
        return Err(unknown("qualification original identity"));
    }
    let mut records = ledger.records.iter().filter(|record| {
        record.event.as_ref().is_some_and(|event| {
            event.id == proof.reference
                && event.payload["event_id"]["kind"] == "event"
                && event.payload["event_id"]["issuer"] == proof.authority
                && event.payload["event_id"]["issued_id"] == proof.reference
        })
    });
    let record = records
        .next()
        .ok_or_else(|| unknown("qualification original"))?;
    if records.next().is_some() {
        return Err(unknown("ambiguous qualification original"));
    }
    Ok(record)
}

fn qualification_accounting_source<'a>(
    ledger: &'a Ledger,
    reservation: &Proof,
) -> Result<(&'a Record, &'a Record)> {
    let reserve = qualification_record(ledger, reservation)?;
    let event = reserve
        .event
        .as_ref()
        .ok_or_else(|| unknown("qualification E505 reservation"))?;
    let reserved = reserve
        .run
        .as_ref()
        .and_then(|run| run.pending.as_ref())
        .ok_or_else(|| unknown("qualification E505 reservation"))?;
    if event.payload["event_kind"] != "E505"
        || reserve.request.run.trim().is_empty()
        || reserved.e505 != event.id
        || reserved.e505 != reservation.reference
    {
        return Err(unknown("qualification E505 reservation"));
    }
    let source_rows = ["M72-B18", "M72-B20", "M72-B21", "M72-B23"];
    let mut sources = ledger.records.iter().filter(|candidate| {
        source_rows.contains(&candidate.row.as_str())
            && candidate.request.run == reserve.request.run
            && (candidate
                .accounted
                .as_ref()
                .or_else(|| candidate.run.as_ref().and_then(|run| run.gate.as_ref())))
            .is_some_and(|gate| gate.original.e505 == reservation.reference)
    });
    let source = sources
        .next()
        .ok_or_else(|| unknown("qualification accounting source"))?;
    if sources.next().is_some() {
        return Err(unknown("ambiguous qualification accounting source"));
    }
    let gate = source
        .accounted
        .as_ref()
        .or_else(|| source.run.as_ref().and_then(|run| run.gate.as_ref()))
        .ok_or_else(|| unknown("qualification accounting gate"))?;
    if gate.original.e505 != reservation.reference
        || gate.original.generation != reserved.generation
        || gate.original.key != reserved.key
    {
        return Err(unknown("qualification accounting reservation binding"));
    }
    Ok((reserve, source))
}

fn qualification_accounting_receipt(
    ledger: &Ledger,
    reservation: &Proof,
    read: &Request,
) -> Result<QualificationAccountingReceipt> {
    let (reserve, source) = qualification_accounting_source(ledger, reservation)?;
    // Accounting records are keyed by the operation that produced their
    // reservation, while `read` is keyed by the requested gate (or the
    // accounting lookup when no gate was supplied). A cross-generation
    // read therefore cannot require these operation keys to match. The
    // protected source lookup above already binds the exact reservation,
    // run, and gate generation.
    if source.request.run != read.run {
        return Err(unknown("qualification accounting read binding"));
    }
    let gate = source
        .accounted
        .as_ref()
        .or_else(|| source.run.as_ref().and_then(|run| run.gate.as_ref()))
        .ok_or_else(|| unknown("qualification accounting gate"))?;
    let gate_identity = QualificationGateIdentity {
        id: format!("{}/{}", source.request.run, gate.compare.generation),
        generation: gate.compare.generation,
    };
    let release = if matches!(source.row.as_str(), "M72-B18" | "M72-B20") {
        let mut releases = ledger.records.iter().filter(|candidate| {
            candidate.row == "M71-B30"
                && candidate.request.run == source.request.run
                && candidate
                    .run
                    .as_ref()
                    .and_then(|run| run.gate.as_ref())
                    .is_some_and(|original| {
                        original.original.e505 == reservation.reference
                            && original.compare.generation == gate.compare.generation
                    })
        });
        let release = releases
            .next()
            .ok_or_else(|| unknown("qualification accounting release"))?;
        if releases.next().is_some() {
            return Err(unknown("ambiguous qualification accounting release"));
        }
        Some(accounting_record(release))
    } else {
        None
    };
    let (expected_disposition, disposition_record, state_matches) = match source.row.as_str() {
        "M72-B18" | "M72-B20" => {
            let release_record = ledger
                .records
                .iter()
                .find(|candidate| {
                    candidate.row == "M71-B30"
                        && release
                            .as_ref()
                            .is_some_and(|value| candidate.original == value.record_id)
                })
                .ok_or_else(|| unknown("qualification accounting release"))?;
            let release_pos = ledger
                .records
                .iter()
                .position(|candidate| candidate.original == release_record.original)
                .ok_or_else(|| unknown("qualification accounting release"))?;
            let (next_reservation, committed_id) = source
                .run
                .as_ref()
                .and_then(|run| run.committed.as_ref())
                .ok_or_else(|| unknown("qualification accounting E285"))?;
            if next_reservation.generation <= gate.compare.generation
                || next_reservation.e505 == reservation.reference
                || next_reservation.from != gate.original.from
                || next_reservation.to == gate.original.to
            {
                return Err(unknown("qualification accounting E285 reservation"));
            }
            let commit = qualification_record(
                ledger,
                &Proof {
                    authority: "ix-flow".into(),
                    reference: committed_id.clone(),
                },
            )?;
            if commit.request.run != source.request.run
                || commit
                    .run
                    .as_ref()
                    .and_then(|run| run.committed.as_ref())
                    .is_none_or(|(reserved, _)| {
                        reserved.e505 != next_reservation.e505
                            || reserved.generation != next_reservation.generation
                            || reserved.key != next_reservation.key
                    })
            {
                return Err(unknown("qualification accounting E285 reservation binding"));
            }
            if ledger
                .records
                .iter()
                .position(|candidate| candidate.original == commit.original)
                .is_none_or(|commit_pos| commit_pos <= release_pos)
            {
                return Err(unknown("qualification accounting E285 order"));
            }
            (
                QualificationDecision::PhaseCommitted,
                commit,
                gate.state == GateState::Superseded,
            )
        }
        "M72-B21" | "M72-B23" => {
            let mut cancellations = ledger.records.iter().filter(|candidate| {
                candidate.request.run == source.request.run
                    && candidate.event.as_ref().is_some_and(|event| {
                        event.payload["event_kind"] == "E504"
                            && candidate
                                .run
                                .as_ref()
                                .and_then(|run| run.gate.as_ref())
                                .is_some_and(|original| {
                                    original.original.e505 == reservation.reference
                                        && original.compare.generation == gate.compare.generation
                                })
                    })
            });
            let cancellation = cancellations
                .next()
                .ok_or_else(|| unknown("qualification accounting E504"))?;
            if cancellations.next().is_some() {
                return Err(unknown("ambiguous qualification accounting E504"));
            }
            (
                QualificationDecision::Cancelled,
                cancellation,
                gate.state == GateState::Superseded,
            )
        }
        _ => return Err(unknown("unsupported qualification accounting row")),
    };
    let disposition_event = disposition_record
        .event
        .as_ref()
        .ok_or_else(|| unknown("qualification accounting disposition"))?;
    let disposition = qualification_receipt(disposition_record, disposition_event)?;
    if disposition.decision != expected_disposition
        || !state_matches
        || (expected_disposition == QualificationDecision::Cancelled
            && (disposition.gate.as_ref() != Some(&gate_identity)
                || disposition.reservation.as_ref() != Some(reservation)))
        || (expected_disposition == QualificationDecision::PhaseCommitted
            && disposition
                .gate
                .as_ref()
                .is_none_or(|identity| identity.generation <= gate_identity.generation))
    {
        return Err(unknown("qualification accounting disposition state"));
    }
    let reservation_event = reserve
        .event
        .as_ref()
        .ok_or_else(|| unknown("qualification E505 reservation"))?;
    if reservation_event.payload["event_kind"] != "E505" {
        return Err(unknown("qualification E505 reservation"));
    }
    Ok(QualificationAccountingReceipt {
        reservation: reservation.clone(),
        gate: gate_identity,
        gate_state: qualification_gate_state(gate.state),
        gate_revision: gate.compare.revision,
        source: accounting_record(source),
        release,
        disposition,
    })
}

fn accounting_record(record: &Record) -> QualificationAccountingRecord {
    QualificationAccountingRecord {
        row: record.row.clone(),
        record_id: record.original.clone(),
        request: record.request.clone(),
    }
}

fn qualification_gate_state(state: GateState) -> QualificationAccountingGateState {
    match state {
        GateState::Proposed => QualificationAccountingGateState::Proposed,
        GateState::Open => QualificationAccountingGateState::Open,
        GateState::Deferred => QualificationAccountingGateState::Deferred,
        GateState::AwaitingAcknowledgement => {
            QualificationAccountingGateState::AwaitingAcknowledgement
        }
        GateState::Acknowledged => QualificationAccountingGateState::Acknowledged,
        GateState::AutoAcknowledged => QualificationAccountingGateState::AutoAcknowledged,
        GateState::Refused => QualificationAccountingGateState::Refused,
        GateState::Expired => QualificationAccountingGateState::Expired,
        GateState::Superseded => QualificationAccountingGateState::Superseded,
    }
}

fn qualification_readback_from_ledger(
    ledger: &Ledger,
    requested: &QualificationReadRequest,
    read: &Request,
    cut: &Cut,
) -> Result<QualificationReadback> {
    let gate_record = requested
        .gate
        .as_ref()
        .map(|proof| qualification_record(ledger, proof))
        .transpose()?;
    if gate_record.is_some_and(|record| {
        record.request.run != read.run
            || record.request.key != read.key
            || !record.row.starts_with("M72-")
    }) {
        return Err(unknown("qualification gate read binding"));
    }
    let admission = qualification_admission(ledger, &read.run)?;
    if admission.invocation != cut.invocation
        || admission.definition_hash != cut.definition_hash
        || admission.issuer != cut.issuer
        || admission.request.run != read.run
    {
        return Err(unknown("qualification admission binding"));
    }
    let admission_event = admission
        .event
        .as_ref()
        .ok_or_else(|| unknown("qualification M71 admission"))?;
    let admission_receipt = qualification_receipt(admission, admission_event)?;

    let mut identities = BTreeSet::new();
    let mut receipts = Vec::with_capacity(requested.receipts.len());
    for proof in &requested.receipts {
        if !identities.insert(proof.reference.as_str()) {
            return Err(unknown("duplicate qualification receipt"));
        }
        let record = qualification_record(ledger, proof)?;
        if record.request.run != read.run
            || record.definition_hash != admission.definition_hash
            || record.invocation != admission.invocation
        {
            return Err(unknown("qualification receipt run binding"));
        }
        let event = record
            .event
            .as_ref()
            .ok_or_else(|| unknown("qualification receipt event"))?;
        receipts.push(qualification_receipt(record, event)?);
    }
    if let Some(gate) = &requested.gate {
        if !identities.contains(gate.reference.as_str()) {
            return Err(unknown("qualification gate receipt missing"));
        }
    }

    let mut accounting_ids = BTreeSet::new();
    let mut accounting = Vec::with_capacity(requested.accounting_for.len());
    for reservation in &requested.accounting_for {
        if !accounting_ids.insert(reservation.reference.as_str()) {
            return Err(unknown("duplicate qualification accounting reservation"));
        }
        accounting.push(qualification_accounting_receipt(ledger, reservation, read)?);
    }

    let mut expected_reservations = requested
        .accounting_for
        .iter()
        .map(|proof| proof.reference.as_str())
        .collect::<BTreeSet<_>>();
    if let Some(gate) = &requested.gate {
        let gate_receipt = receipts
            .iter()
            .find(|receipt| receipt.event == *gate)
            .ok_or_else(|| unknown("qualification gate receipt missing"))?;
        let reservation = gate_receipt
            .reservation
            .as_ref()
            .ok_or_else(|| unknown("qualification gate reservation"))?;
        expected_reservations.insert(reservation.reference.as_str());
    }
    for accounted in &accounting {
        if let Some(reservation) = &accounted.disposition.reservation {
            expected_reservations.insert(reservation.reference.as_str());
        }
    }
    for receipt in &receipts {
        if receipt.decision == QualificationDecision::Admission {
            continue;
        }
        let reservation = receipt
            .reservation
            .as_ref()
            .ok_or_else(|| unknown("qualification receipt reservation"))?;
        if !expected_reservations.contains(reservation.reference.as_str()) {
            return Err(unknown("qualification receipt reservation mismatch"));
        }
    }

    let mut no_phase_ids = BTreeSet::new();
    let mut no_phase_commits = Vec::with_capacity(requested.no_phase_commit_for.len());
    for deferred in &requested.no_phase_commit_for {
        if !no_phase_ids.insert(deferred.reference.as_str())
            || !identities.contains(deferred.reference.as_str())
        {
            return Err(unknown("qualification deferred proof missing"));
        }
        let record = qualification_record(ledger, deferred)?;
        let event = record
            .event
            .as_ref()
            .ok_or_else(|| unknown("qualification deferred original"))?;
        if record.request.run != read.run || event.payload["event_kind"] != "E286" {
            return Err(unknown("qualification deferred original"));
        }
        let run = record
            .run
            .as_ref()
            .ok_or_else(|| unknown("qualification deferred run"))?;
        let gate = run.gate()?;
        if gate.deferred.as_deref() != Some(event.id.as_str()) {
            return Err(unknown("qualification deferred binding"));
        }
        let gate_identity = QualificationGateIdentity {
            id: format!("{}/{}", run.id, gate.compare.generation),
            generation: gate.compare.generation,
        };
        let phase_commit = ledger.records.iter().any(|candidate| {
            candidate.request.run == read.run
                && candidate
                    .event
                    .as_ref()
                    .is_some_and(|candidate_event| candidate_event.payload["event_kind"] == "E285")
                && candidate
                    .run
                    .as_ref()
                    .and_then(|candidate_run| candidate_run.committed.as_ref())
                    .is_some_and(|(reservation, _)| {
                        reservation.generation == gate.original.generation
                            && reservation.e505 == gate.original.e505
                    })
        });
        if phase_commit {
            return Err(unknown("qualification deferred phase commit exists"));
        }
        no_phase_commits.push(QualificationNoPhaseCommit {
            deferred: deferred.clone(),
            run: run.id.clone(),
            gate: gate_identity,
            reservation: Proof {
                authority: "ix-flow".into(),
                reference: gate.original.e505.clone(),
            },
            ledger_head: ledger.head.clone(),
        });
    }
    let deferred_receipts = receipts
        .iter()
        .filter(|receipt| receipt.event_kind == "E286")
        .map(|receipt| receipt.event.reference.clone())
        .collect::<BTreeSet<_>>();
    let requested_deferred = requested
        .no_phase_commit_for
        .iter()
        .map(|proof| proof.reference.clone())
        .collect::<BTreeSet<_>>();
    if deferred_receipts != requested_deferred {
        return Err(unknown("qualification deferred proof required"));
    }

    Ok(QualificationReadback {
        admission: admission_receipt,
        receipts,
        accounting,
        no_phase_commits,
    })
}

fn qualification_receipt(record: &Record, event: &Event) -> Result<QualificationReceipt> {
    let run = record
        .run
        .as_ref()
        .ok_or_else(|| unknown("qualification source run"))?;
    let wire = &event.payload;
    let event_kind = wire["event_kind"]
        .as_str()
        .ok_or_else(|| unknown("qualification event kind"))?;
    let issuer = wire["event_id"]["issuer"]
        .as_str()
        .ok_or_else(|| unknown("qualification event issuer"))?;
    let event_id = wire["event_id"]["issued_id"]
        .as_str()
        .ok_or_else(|| unknown("qualification event identity"))?;
    let schema_version = wire["schema_version"]
        .as_str()
        .ok_or_else(|| unknown("qualification event version"))?;
    let producer = wire["producer"]
        .as_str()
        .ok_or_else(|| unknown("qualification event producer"))?;
    let producer_identity = Principal {
        issuer: wire["producer_identity"]["issuer"]
            .as_str()
            .ok_or_else(|| unknown("qualification producer issuer"))?
            .to_owned(),
        id: wire["producer_identity"]["issued_id"]
            .as_str()
            .ok_or_else(|| unknown("qualification producer identity"))?
            .to_owned(),
    };
    let subject_kind = wire["subject_kind"]
        .as_str()
        .ok_or_else(|| unknown("qualification subject kind"))?;
    let subject_id = wire["subject_id"]["issued_id"]
        .as_str()
        .ok_or_else(|| unknown("qualification subject identity"))?;
    let subject_revision = wire["subject_revision"]["value"]
        .as_u64()
        .ok_or_else(|| unknown("qualification subject revision"))?;
    let model_revision = wire["model_revision"]["issued_id"]
        .as_str()
        .ok_or_else(|| unknown("qualification model revision"))?;
    let correlation_id = wire["correlation_id"]
        .as_str()
        .ok_or_else(|| unknown("qualification correlation"))?;
    if issuer != "ix-flow"
        || event_id != event.id
        || schema_version != "1"
        || event.id.is_empty()
        || event.hash.is_empty()
        || model_revision != selection::MODEL
        || record.definition_hash != run.definition
        || record.invocation != run.invocation
        || correlation_id != run.invocation
        || wire["model_revision"]["kind"] != "model_revision"
        || wire["model_revision"]["issuer"] != "ix-flow"
        || wire["subject_id"]["kind"] != subject_kind
        || wire["subject_id"]["issuer"] != "ix-flow"
        || !producer_identity.valid()
    {
        return Err(unknown("qualification event binding"));
    }
    let (decision, gate, reservation) = match event_kind {
        "E284" => {
            if record.row != "M71-admission"
                || event.kind != "workflow.created"
                || !matches!(record.request.command, Command::Create)
                || subject_kind != "workflow_run"
                || subject_id != run.id
            {
                return Err(unknown("qualification admission original"));
            }
            (QualificationDecision::Admission, None, None)
        }
        "E285" => {
            if !record.row.starts_with("M71-")
                || event.kind != "phase.advanced"
                || subject_kind != "workflow_run"
                || subject_id != run.id
                || run.committed.as_ref().is_none_or(|(_, id)| id != &event.id)
            {
                return Err(unknown("qualification phase original"));
            }
            let reserved = run
                .committed
                .as_ref()
                .map(|(reserved, _)| reserved)
                .ok_or_else(|| unknown("qualification phase reservation"))?;
            (
                QualificationDecision::PhaseCommitted,
                Some(QualificationGateIdentity {
                    id: format!("{}/{}", run.id, reserved.generation),
                    generation: reserved.generation,
                }),
                Some(Proof {
                    authority: "ix-flow".into(),
                    reference: reserved.e505.clone(),
                }),
            )
        }
        "E504" => {
            if !record.row.starts_with("M71-")
                || event.kind != "workflow.cancelled"
                || subject_kind != "workflow_run"
                || subject_id != run.id
                || run.cancellation.as_deref() != Some(event.id.as_str())
            {
                return Err(unknown("qualification cancellation original"));
            }
            let gate = run
                .gate
                .as_ref()
                .ok_or_else(|| unknown("qualification cancellation reservation"))?;
            (
                QualificationDecision::Cancelled,
                Some(QualificationGateIdentity {
                    id: format!("{}/{}", run.id, gate.compare.generation),
                    generation: gate.compare.generation,
                }),
                Some(Proof {
                    authority: "ix-flow".into(),
                    reference: gate.original.e505.clone(),
                }),
            )
        }
        "E286" | "E287" | "E288" | "E507" => {
            let expected_kind = match event_kind {
                "E286" => "gate.deferred",
                "E287" => "gate.acknowledged",
                "E288" => "gate.auto_acked",
                "E507" => "gate.expired",
                _ => return Err(unknown("unsupported qualification event version")),
            };
            if !record.row.starts_with("M72-")
                || event.kind != expected_kind
                || subject_kind != "workflow_gate"
            {
                return Err(unknown("qualification gate original"));
            }
            let gate = run.gate()?;
            let expected_id = format!("{}/{}", run.id, gate.compare.generation);
            if subject_id != expected_id {
                return Err(unknown("qualification gate generation"));
            }
            let decision = match event_kind {
                "E286" if gate.deferred.as_deref() == Some(event.id.as_str()) => {
                    QualificationDecision::Deferred
                }
                "E287"
                    if gate.outcome.as_deref() == Some(event.id.as_str())
                        && wire["payload"]["response"]["decision"] == "approved"
                        && gate.state == GateState::Acknowledged =>
                {
                    QualificationDecision::HumanAcknowledged
                }
                "E287"
                    if gate.outcome.as_deref() == Some(event.id.as_str())
                        && wire["payload"]["response"]["decision"] == "refused"
                        && gate.state == GateState::Refused =>
                {
                    QualificationDecision::HumanRefused
                }
                "E288"
                    if gate.outcome.as_deref() == Some(event.id.as_str())
                        && gate.state == GateState::AutoAcknowledged =>
                {
                    QualificationDecision::AutomaticAcknowledgement
                }
                "E507"
                    if gate.outcome.as_deref() == Some(event.id.as_str())
                        && gate.state == GateState::Expired =>
                {
                    QualificationDecision::Expired
                }
                _ => return Err(unknown("qualification gate decision")),
            };
            (
                decision,
                Some(QualificationGateIdentity {
                    id: expected_id,
                    generation: gate.compare.generation,
                }),
                Some(Proof {
                    authority: "ix-flow".into(),
                    reference: gate.original.e505.clone(),
                }),
            )
        }
        _ => return Err(unknown("unsupported qualification event version")),
    };
    Ok(QualificationReceipt {
        event: Proof {
            authority: issuer.to_owned(),
            reference: event.id.clone(),
        },
        kind: event.kind.clone(),
        event_kind: event_kind.to_owned(),
        schema_version: schema_version.to_owned(),
        issuer: issuer.to_owned(),
        hash: event.hash.clone(),
        producer: producer.to_owned(),
        producer_identity,
        subject_kind: subject_kind.to_owned(),
        subject_id: subject_id.to_owned(),
        subject_revision,
        run: run.id.clone(),
        definition_hash: record.definition_hash.clone(),
        model_revision: model_revision.to_owned(),
        invocation: record.invocation.clone(),
        correlation_id: correlation_id.to_owned(),
        gate,
        reservation,
        decision,
    })
}

struct LocatedDecision {
    read_request: Request,
    admission_request: Request,
    decision: AssuranceEvent,
}

fn locate_decision(
    store: &Store,
    gate_proof: &Proof,
    sync: &dyn Fn(&Path) -> io::Result<()>,
) -> Result<LocatedDecision> {
    if gate_proof.authority != "ix-flow" || gate_proof.reference.trim().is_empty() {
        return Err(unknown("workflow decision identity"));
    }
    let _lock = store.lock()?;
    let ledger = Ledger::open(store.root(), sync)?;
    let mut found = ledger.records.iter().filter_map(|record| {
        let event = record.event.as_ref()?;
        let wire = &event.payload;
        let decision = matches!(wire["event_kind"].as_str(), Some("E287" | "E288"));
        (record.row.starts_with("M72-")
            && event.id == gate_proof.reference
            && wire["event_id"]["kind"] == "event"
            && wire["event_id"]["issuer"] == gate_proof.authority
            && wire["event_id"]["issued_id"] == gate_proof.reference
            && wire["subject_kind"] == "workflow_gate"
            && decision)
            .then_some(record)
    });
    let Some(record) = found.next() else {
        return Err(unknown("workflow decision original"));
    };
    if found.next().is_some() {
        return Err(unknown("ambiguous workflow decision original"));
    }
    let current = ledger
        .current(&record.request.run)
        .ok_or_else(|| unknown("workflow run"))?;
    let event = record
        .event
        .as_ref()
        .ok_or_else(|| unknown("workflow decision original"))?;
    if !current_gate_matches(record, current, event, gate_proof) {
        return Err(unknown("workflow decision is no longer current"));
    }
    let mut admissions = ledger.records.iter().filter(|candidate| {
        candidate.row == "M71-admission" && candidate.request.run == record.request.run
    });
    let admission = admissions
        .next()
        .ok_or_else(|| unknown("workflow admission original"))?;
    if admissions.next().is_some() {
        return Err(unknown("ambiguous workflow admission original"));
    }
    let admission_event = admission
        .event
        .as_ref()
        .ok_or_else(|| unknown("workflow admission original"))?;
    if admission_event.payload["event_kind"] != "E284"
        || admission.definition_hash != record.definition_hash
        || admission.invocation != record.invocation
        || admission.request.run != record.request.run
    {
        return Err(unknown("workflow admission binding"));
    }
    let admission_receipt = m71_original_receipt(admission, admission_event)?;
    Ok(LocatedDecision {
        read_request: Request {
            run: record.request.run.clone(),
            key: record.request.key.clone(),
            revision: current.revision,
            gate: None,
            command: Command::Read,
        },
        admission_request: admission.request.clone(),
        decision: AssuranceEvent {
            id: event.id.clone(),
            kind: event.kind.clone(),
            event_kind: event.payload["event_kind"]
                .as_str()
                .ok_or_else(|| unknown("workflow decision original"))?
                .to_owned(),
            hash: event.hash.clone(),
            subject_id: event.payload["subject_id"]["issued_id"]
                .as_str()
                .ok_or_else(|| unknown("workflow decision subject"))?
                .to_owned(),
            subject_revision: event.payload["subject_revision"]["value"]
                .as_u64()
                .ok_or_else(|| unknown("workflow decision revision"))?,
            admission: admission_receipt,
        },
    })
}

fn current_gate_matches(record: &Record, current: &Run, event: &Event, original: &Proof) -> bool {
    let Some(decision_run) = record.run.as_ref() else {
        return false;
    };
    let Some(decision_gate) = decision_run.gate.as_ref() else {
        return false;
    };
    let Some(current_gate) = current.gate.as_ref() else {
        return false;
    };
    let subject = format!("{}/{}", decision_run.id, decision_gate.compare.generation);
    let event_kind = event.payload["event_kind"].as_str();
    decision_run.id == record.request.run
        && current.id == record.request.run
        && decision_gate.compare == current_gate.compare
        && decision_gate.outcome.as_deref() == Some(original.reference.as_str())
        && current_gate.outcome.as_deref() == Some(original.reference.as_str())
        && event.id == original.reference
        && event.payload["event_id"]["kind"] == "event"
        && event.payload["event_id"]["issuer"] == original.authority
        && event.payload["event_id"]["issued_id"] == original.reference
        && event.payload["subject_kind"] == "workflow_gate"
        && event.payload["subject_id"]["kind"] == "workflow_gate"
        && event.payload["subject_id"]["issuer"] == "ix-flow"
        && event.payload["subject_id"]["issued_id"] == subject
        && match event_kind {
            Some("E287") => {
                matches!(
                    decision_gate.state,
                    GateState::Acknowledged | GateState::Refused
                ) && decision_gate.state == current_gate.state
            }
            Some("E288") => {
                decision_gate.state == GateState::AutoAcknowledged
                    && current_gate.state == GateState::AutoAcknowledged
            }
            _ => false,
        }
}

#[implements("FR-026-AC-6", "FR-026-AC-7")]
pub(super) fn transact(
    store: &Store,
    authority: &dyn Authority,
    q: &Request,
    definition: Option<&Pinned>,
    sync: &dyn Fn(&Path) -> io::Result<()>,
) -> Result<Reply> {
    transact_inner(
        store, authority, q, definition, sync, None, None, None, None,
    )
}

fn transact_inner(
    store: &Store,
    authority: &dyn Authority,
    q: &Request,
    definition: Option<&Pinned>,
    sync: &dyn Fn(&Path) -> io::Result<()>,
    expected_decision: Option<&Proof>,
    mut observe: Option<&mut dyn FnMut(&Cut, &Reply, &Proof)>,
    expected_qualification: Option<&QualificationReadRequest>,
    mut observe_qualification: Option<&mut dyn FnMut(&Cut, &Reply, &QualificationReadback)>,
) -> Result<Reply> {
    store::check_id(&q.run)?;
    if expected_decision.is_some() && q.command != Command::Read {
        return Err(unknown("assurance read command"));
    }
    if expected_qualification.is_some() && q.command != Command::Read {
        return Err(unknown("qualification read command"));
    }
    if expected_decision.is_some() && expected_qualification.is_some() {
        return Err(unknown("ambiguous workflow readback"));
    }
    let fence = authority.acquire(&q.run, &q.key)?;
    let c = fence.cut();
    validate_scope(q, c, None)?;
    if !c.root.is_absolute()
        || store.root() != c.root
        || (c.root.try_exists().map_err(io)? && fs::canonicalize(&c.root).map_err(io)? != c.root)
    {
        return Err(unknown("owner state directory"));
    }
    let _lock = store.lock()?;
    let root = store.root();
    if root.is_symlink() || store.instance_path(&q.run).try_exists().map_err(io)? {
        return Err(unknown("store identity"));
    }
    let mut ledger = Ledger::open(root, sync)?;
    let decision = expected_decision
        .map(|original| {
            if original.authority != "ix-flow" {
                return Err(unknown("workflow decision identity"));
            }
            let mut found = ledger.records.iter().filter_map(|record| {
                let event = record.event.as_ref()?;
                let wire = &event.payload;
                (record.request.run == q.run
                    && record.request.key == q.key
                    && record.row.starts_with("M72-")
                    && event.id == original.reference
                    && matches!(wire["event_kind"].as_str(), Some("E287" | "E288")))
                .then_some((record, event))
            });
            let (record, event) = found
                .next()
                .ok_or_else(|| unknown("workflow decision original"))?;
            if found.next().is_some()
                || event.payload["event_id"]["kind"] != "event"
                || event.payload["event_id"]["issuer"] != original.authority
                || event.payload["event_id"]["issued_id"] != original.reference
                || event.payload["subject_kind"] != "workflow_gate"
            {
                return Err(unknown("workflow decision original"));
            }
            let current = ledger
                .current(&q.run)
                .ok_or_else(|| unknown("workflow run"))?;
            if !current_gate_matches(record, current, event, original) {
                return Err(unknown("workflow decision is no longer current"));
            }
            Ok(original.clone())
        })
        .transpose()?;
    let current = ledger.current(&q.run);
    validate_scope(q, c, current)?;
    if expected_decision.is_some()
        && (!matches!(c.consumer.as_ref(), Some(Consumer::Assurance)) || c.read_token)
    {
        return Err(unknown("assurance observation scope"));
    }
    if expected_decision.is_some()
        && (current.is_none_or(|run| run.revision != q.revision) || c.original != *q)
    {
        return Err(CoreError::new(
            ErrorCode::StateVersionMismatch,
            "assurance read revision changed",
            json!({"requested_revision":q.revision,"current_revision":current.map(|run|run.revision)}),
        ));
    }
    if expected_qualification.is_some()
        && (!matches!(c.consumer.as_ref(), Some(Consumer::Qualification)) || c.read_token)
    {
        return Err(unknown("qualification observation scope"));
    }
    if expected_qualification.is_some() && current.is_none_or(|run| run.revision != q.revision) {
        let current_revision = current.map(|run| run.revision);
        return Err(CoreError::new(
            ErrorCode::StateVersionMismatch,
            "qualification read revision changed",
            json!({"requested_revision":q.revision,"current_revision":current_revision}),
        ));
    }
    let qualification = expected_qualification
        .map(|request| qualification_readback_from_ledger(&ledger, request, q, c))
        .transpose()?;
    if operation(&q.command).is_some()
        && c.permitted != Some(true)
        && ledger.original(q, c).is_some()
    {
        return Err(refuse(
            q,
            if c.permitted.is_none() {
                ErrorCode::WorkflowControlAuthorityUnverified
            } else {
                ErrorCode::WorkflowControlDenied
            },
            None,
            None,
        ));
    }
    // The assurance observation uses the decision record's original key to
    // locate its run, but is a read of the current projection, not a replay of
    // the M72 decision operation stored under that key. Its exact gate event
    // was independently requalified above while the owner fence is held.
    let replayed = if expected_decision.is_some() || expected_qualification.is_some() {
        None
    } else {
        ledger.original(q, c)
    };
    if let Some(original) = replayed {
        if original.request != *q
            || original.principal != c.principal
            || original.invocation != c.invocation
            || original.assignment != c.assignment
            || original.definition_hash != c.definition_hash
            || definition.is_some_and(|p| p.content_hash != c.definition_hash)
        {
            return Err(if operation(&q.command).is_some() {
                refuse(q, ErrorCode::WorkflowControlKeyConflict, None, None)
            } else {
                error(ErrorCode::WorkflowKeyConflict)
            });
        }
        if c.original != *q {
            return Err(unknown("original request"));
        }
        if let Some(refusal) = &original.refusal {
            let code = ErrorCode::parse(&refusal.code).ok_or_else(|| unknown("refusal code"))?;
            return Err(CoreError::new(
                code,
                &refusal.message,
                Value::Object(refusal.details.clone()),
            ));
        }
        let mut replay = project(
            original
                .run
                .as_ref()
                .ok_or_else(|| unknown("original receipt"))?,
            &original.row,
            c,
            Vec::new(),
            true,
            Some((&original.original, &original.evidence)),
        )?;
        expose_account(&mut replay, original.accounted.as_ref());
        if let Some(visit) = observe.as_deref_mut() {
            let decision = decision
                .as_ref()
                .ok_or_else(|| unknown("workflow decision original"))?;
            visit(c, &replay, decision);
        }
        if let (Some(visit), Some(qualification)) =
            (observe_qualification.as_deref_mut(), qualification.as_ref())
        {
            visit(c, &replay, qualification);
        }
        return Ok(replay);
    }
    if c.original != *q {
        return Err(unknown("original request"));
    }
    provenance(q, &c.issuer, &c.authorization, &c.cause)?;
    if q.command == Command::Create
        && ledger.records.iter().any(|prior| {
            prior.row == "M71-admission"
                && prior.invocation == c.invocation
                && prior.request.run != q.run
        })
    {
        return Err(error(ErrorCode::WorkflowKeyConflict));
    }
    let original_definition = ledger
        .records
        .iter()
        .find(|record| record.request.run == q.run && record.definition.is_some())
        .and_then(|record| record.definition.as_ref());
    let def = definition
        .map(|p| &p.def)
        .or(original_definition)
        .ok_or_else(|| error(ErrorCode::InstanceNotFound))?;
    let pinned =
        crate::definition::parse_definition(encode(def)?).map_err(|_| unknown("definition"))?;
    let policy = pinned
        .def
        .governance
        .as_ref()
        .ok_or_else(|| unknown("governance"))?;
    if pinned.content_hash != c.definition_hash {
        return Err(error(ErrorCode::DefinitionHashMismatch));
    }
    let previous = ledger
        .records
        .iter()
        .rev()
        .filter(|x| x.request.run == q.run)
        .find_map(|x| x.event.as_ref())
        .map_or(GENESIS_HASH, |e| e.hash.as_str());
    let id = format!("evt_{}", uuid::Uuid::new_v4());
    // Public receipt identities and access-scoped gate references are independent.
    let gate_reference = format!("ack_{}", uuid::Uuid::new_v4());
    let now = fence.now()?;
    if !instant(&now) {
        return Err(unknown("UTC clock"));
    }
    let ctx = Context {
        request: q,
        cut: c,
        pinned: &pinned,
        policy,
        now: &now,
        id: &id,
        gate_reference: &gate_reference,
        previous,
    };
    let mut record = Record {
        request: q.clone(),
        issuer: c.issuer.clone(),
        principal: c.principal.clone(),
        authorization: c.authorization.clone(),
        cause: c.cause.clone(),
        evaluators: BTreeMap::new(),
        accounted: None,
        invocation: c.invocation.clone(),
        assignment: c.assignment.clone(),
        definition_hash: c.definition_hash.clone(),
        original: id.clone(),
        at: now.clone(),
        definition: None,
        evidence: BTreeMap::new(),
        input: None,
        row: String::new(),
        run: None,
        event: None,
        refusal: None,
        previous: ledger.head.clone(),
    };
    // Only a displaced generation may use a historical gate compare. A
    // stale same-generation revision takes the ordinary T14/T17 path.
    let delayed = if let Some(r) = current.filter(|r| {
        q.command == Command::Account
            && c.permitted == Some(true)
            && q.revision == r.revision
            && q.gate.as_ref().is_some_and(|expected| {
                expected.generation < r.generation || r.compare().as_ref() == Some(expected)
            })
    }) {
        let id = gate_source(&c.facts)?;
        let source = ledger
            .records
            .iter()
            .find(|rec| rec.original == id)
            .ok_or_else(|| unknown("original gate receipt"))?;
        let view = accounting_view(r, q, source, &ledger.records)?;
        let original = &view.as_ref().unwrap_or(r).gate()?.original.e505;
        if ledger.records.iter().any(|rec| {
            (rec.request.command == Command::Account
                && rec.request.run == q.run
                && rec.run.is_some()
                && rec.request.gate.as_ref().map(|g| g.generation)
                    == q.gate.as_ref().map(|g| g.generation))
                || (view.is_some()
                    && rec
                        .run
                        .as_ref()
                        .and_then(|r| r.committed.as_ref())
                        .is_some_and(|(p, _)| &p.e505 == original))
        }) {
            return Err(blocked());
        }
        view
    } else {
        None
    };
    let result = match decide(&ctx, delayed.as_ref().or(current)) {
        Ok(mut movement) => {
            if matches!(movement.row.as_str(), "M71-B33" | "M71-B34") {
                let (_, committed) = movement
                    .run
                    .committed
                    .as_ref()
                    .ok_or_else(|| unknown("E285"))?;
                let original = ledger
                    .records
                    .iter()
                    .find(|record| record.original == *committed)
                    .ok_or_else(|| unknown("original E285 receipt"))?;
                let original_run = original
                    .run
                    .as_ref()
                    .ok_or_else(|| unknown("original E285 run"))?;
                if original.event.as_ref().is_none_or(|event| {
                    event.payload["event_kind"] != "E285"
                        || event.payload["payload"]["revision"]["value"] != original_run.revision
                }) || original_run.committed.as_ref() != movement.run.committed.as_ref()
                {
                    return Err(unknown("original E285 receipt"));
                }
                movement.run = original_run.clone();
            }
            if delayed.is_some() {
                if movement.run.gate()?.state != GateState::Superseded {
                    return Err(unknown("supersession"));
                }
                record.accounted = movement.run.gate.take();
                movement.run = current.cloned().ok_or_else(|| unknown("current run"))?;
            }
            if !movement.effects.is_empty() {
                return Err(unknown("unauthorized effect"));
            }
            let mut projected = project(
                &movement.run,
                &movement.row,
                c,
                movement.event.iter().cloned().collect(),
                false,
                (!movement.projection).then_some((&id, &movement.evidence)),
            )?;
            expose_account(&mut projected, record.accounted.as_ref());
            if movement.projection {
                if let Command::Recipe { name } = &q.command {
                    projected.steps = pinned
                        .def
                        .recipes
                        .as_ref()
                        .and_then(|m| m.get(name))
                        .ok_or_else(|| error(ErrorCode::RecipeNotFound))?
                        .steps
                        .clone();
                }
                if let Some(visit) = observe.as_deref_mut() {
                    let decision = decision
                        .as_ref()
                        .ok_or_else(|| unknown("workflow decision original"))?;
                    visit(c, &projected, decision);
                }
                if let (Some(visit), Some(qualification)) =
                    (observe_qualification.as_deref_mut(), qualification.as_ref())
                {
                    visit(c, &projected, qualification);
                }
                return Ok(projected);
            }
            record.input = input::qualify(&ctx, current, &movement)?;
            if q.command == Command::Create {
                record.definition = Some(pinned.def)
            }
            record.row = movement.row;
            record.event = movement.event;
            record.run = Some(movement.run);
            record.evidence = movement.evidence;
            for (name, verdict) in &c.verdicts {
                if record.evidence.contains_key(&format!("evaluator/{name}")) {
                    record.evaluators.insert(name.clone(), verdict.clone());
                }
            }
            Ok(projected)
        }
        Err(e) if definitive(c, &e) => {
            record.refusal = Some(Refusal {
                code: e.code.as_str().into(),
                message: e.message.clone(),
                details: e.details.clone(),
            });
            Err(e)
        }
        Err(e) => return Err(e),
    };
    ledger.append(root, record, sync)?;
    let reply = result?;
    if let Some(visit) = observe.as_deref_mut() {
        let decision = decision
            .as_ref()
            .ok_or_else(|| unknown("workflow decision original"))?;
        visit(c, &reply, decision);
    }
    if let (Some(visit), Some(qualification)) =
        (observe_qualification.as_deref_mut(), qualification.as_ref())
    {
        visit(c, &reply, qualification);
    }
    Ok(reply)
}
