//! One writer and one durable history for both machines. The current run and
//! gate are the last committed snapshot for that run, never a second cache.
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
struct Record {
    request: Request,
    issuer: String,
    principal: String,
    invocation: String,
    assignment: Option<Assignment>,
    definition_hash: String,
    original: String,
    at: String,
    definition: Option<Definition>,
    evidence: BTreeMap<String, Proof>,
    row: String,
    run: Option<Run>,
    event: Option<Event>,
    refusal: Option<(String, Map<String, Value>)>,
    previous: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ledger {
    version: u8,
    head: String,
    records: Vec<Record>,
}

fn io(e: io::Error) -> CoreError {
    CoreError::command_failed(e.to_string())
}

impl Ledger {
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
    fn verify(&self) -> Result<()> {
        if self.version != 1 || self.records.is_empty() {
            return Err(unknown("ledger version"));
        }
        let mut previous = GENESIS_HASH.to_owned();
        let mut keys = BTreeSet::new();
        let mut heads = BTreeMap::<&str, &Run>::new();
        let mut events = BTreeMap::<&str, Vec<Value>>::new();
        for record in &self.records {
            let q = &record.request;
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
            if q.run != r.id {
                return Err(unknown("run identity"));
            }
            if let Some(prior) = heads.insert(&q.run, r) {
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
                    && r.gate()?.compare.revision != bump(prior.gate()?.compare.revision)?
                {
                    return Err(unknown("gate revision"));
                }
            } else if record.row != "M71-admission"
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
                if e.id != record.original || e.ts != record.at {
                    return Err(unknown("occurrence"));
                }
                events.entry(&q.run).or_default().push(encode(e)?);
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

fn synchronize(root: &Path) -> io::Result<()> {
    for path in root.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        File::open(path)?.sync_all()?;
    }
    Ok(())
}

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
            details["pending_reservation"] =
                json!({"id":r.pending.as_ref().map_or(&r.invocation,|p|&p.e505)});
        }
    }
    CoreError::new(code, code.as_str(), details)
}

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
            a.task.0 != a.case.0
                || [
                    &a.role.0,
                    &a.role.1,
                    &a.task.0,
                    &a.task.1,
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
    Ok(())
}

fn compare(ctx: &Context<'_>, r: &Run) -> Result<()> {
    let q = ctx.request;
    let control = operation(&q.command).is_some();
    if control {
        match &ctx.cut.capability {
            Some(Capability::Enabled {
                implementation,
                approval,
            }) if implementation == env!("IX_FLOW_SOURCE_REVISION") && implementation.len()==40 && !approval.is_empty() => (),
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
                json!({"current_revision":r.revision}),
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
    if q.command == Read {
        return ctx.movement(r.clone(), "read".into(), None);
    }
    compare(ctx, r)?;
    if matches!(
        q.command,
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
    ) {
        gate::transition(ctx, r)
    } else {
        run::transition(ctx, r).map_err(|e| {
            if operation(&q.command).is_none() {
                return e;
            }
            let code = if matches!(
                e.code,
                ErrorCode::EvidenceUnknown | ErrorCode::WorkflowControlCustodyPending
            ) {
                ErrorCode::WorkflowControlCustodyPending
            } else {
                ErrorCode::WorkflowControlInapplicable
            };
            refuse(q, code, Some(r), None)
        })
    }
}

#[derive(Debug)]
pub(crate) struct Reply {
    pub instance: Instance,
    pub events: Vec<Event>,
    pub deferred: bool,
}
fn project(run: &Run, row: &str, c: &Cut, events: Vec<Event>, replay: bool) -> Result<Reply> {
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
    let instance = Instance(
        json!({"id":run.id,"phase":run.phase,"stateVersion":run.revision,"lifecycle":run.state,"binding":row,"gate":display,"gateState":gate.map(|g|g.state),"openGates":open,"defHash":run.definition,"missing":run.missing,"prerequisites":gate.map(|g|&g.missing),"replay":replay}),
    );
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
    })
}

pub(crate) fn execute(
    store: &Store,
    authority: &dyn Authority,
    q: &Request,
    definition: Option<&Pinned>,
) -> Result<Reply> {
    transact(store, authority, q, definition, &synchronize)
}

pub(super) fn transact(
    store: &Store,
    authority: &dyn Authority,
    q: &Request,
    definition: Option<&Pinned>,
    sync: &dyn Fn(&Path) -> io::Result<()>,
) -> Result<Reply> {
    store::check_id(&q.run)?;
    let fence = authority.acquire(&q.run, &q.key)?;
    let c = fence.cut();
    validate_scope(q, c, None)?;
    let _lock = store.lock()?;
    let root = store.root();
    if root.is_symlink() || store.instance_path(&q.run).try_exists().map_err(io)? {
        return Err(unknown("store identity"));
    }
    let mut ledger = Ledger::open(root, sync)?;
    let current = ledger.current(&q.run);
    validate_scope(q, c, current)?;
    if operation(&q.command).is_some() && c.permitted!=Some(true) {
        return Err(refuse(q,if c.permitted.is_none(){ErrorCode::WorkflowControlAuthorityUnverified}else{ErrorCode::WorkflowControlDenied},None,None))
    }
    if let Some(original) = ledger.original(q, c) {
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
        if let Some((name, details)) = &original.refusal {
            let code = ErrorCode::parse(name).ok_or_else(|| unknown("refusal code"))?;
            return Err(CoreError::new(code, name, Value::Object(details.clone())));
        }
        return project(
            original
                .run
                .as_ref()
                .ok_or_else(|| unknown("original receipt"))?,
            &original.row,
            c,
            Vec::new(),
            true,
        );
    }
    if c.original != *q {
        return Err(unknown("original request"));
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
        previous,
    };
    let mut record = Record {
        request: q.clone(),
        issuer: c.issuer.clone(),
        principal: c.principal.clone(),
        invocation:c.invocation.clone(),
        assignment:c.assignment.clone(),
        definition_hash:c.definition_hash.clone(),
        original: id.clone(),
        at: now.clone(),
        definition: None,
        evidence: c.facts.clone(),
        row: String::new(),
        run: None,
        event: None,
        refusal: None,
        previous: ledger.head.clone(),
    };
    let result = match decide(&ctx, current) {
        Ok(movement) => {
            if !movement.effects.is_empty() {
                return Err(unknown("unauthorized effect"));
            }
            let projected = project(
                &movement.run,
                &movement.row,
                c,
                movement.event.iter().cloned().collect(),
                false,
            )?;
            if movement.projection {
                return Ok(projected);
            }
            if q.command == Command::Create {
                record.definition = Some(pinned.def)
            }
            record.row = movement.row;
            record.event = movement.event;
            record.run = Some(movement.run);
            record.evidence = movement.evidence;
            Ok(projected)
        }
        Err(e) if operation(&q.command).is_some() || q.command == Command::Create => {
            record.refusal = Some((e.code.as_str().into(), e.details.clone()));
            Err(e)
        }
        Err(e) => return Err(e),
    };
    ledger.append(root, record, sync)?;
    result
}
