//! Command adapter. Coordinates request protected handling. Only the host
//! injects a deployment authority, independent of command or script input.
use super::*;
use crate::workflow;

impl Runner {
    /// Enroll the owner port for scoped governed operations.
    #[implements("FR-026-AC-7", "FR-026-AC-8")]
    pub fn with_authority(mut self, owner: Box<dyn Authority>) -> Self {
        self.authority = Some(owner);
        self
    }

    /// Supply original operation coordinates to the next Runner call.
    #[implements("FR-026-AC-8")]
    pub fn with_request(mut self, key: String, revision: u64, gate: Option<Compare>) -> Self {
        self.coordinates = Some((key, revision, gate));
        self
    }

    /// Visit an exact M72 workflow decision under the authenticated M70 read
    /// fence. `original` must identify an ix-flow E287/E288 event. `query` is
    /// the caller's typed in-process M70 request; it is never decoded from wire
    /// data or used to choose the workflow run or authority. The callback
    /// receives the current projection and verified event identity, without
    /// the decision event payload, before the Flow owner fence is released.
    #[implements("FR-026-AC-8")]
    pub fn with_assurance_readback<Q, T>(
        &self,
        original: &workflow::Proof,
        query: &Q,
        visit: impl FnOnce(&workflow::AssuranceReadCut, &workflow::Reply, &workflow::Proof, &Q) -> T,
    ) -> Result<T> {
        let authority = self
            .authority
            .as_deref()
            .ok_or_else(|| workflow::unknown("owner fence"))?;
        let store = self
            .protected_store
            .as_ref()
            .ok_or_else(|| workflow::unknown("protected store"))?;
        workflow::assurance_readback(store, authority, original, query, visit)
    }

    /// Submit an explicit internal, control or gate request. No operation
    /// falls back to a local write when owner evidence is unavailable.
    #[implements("FR-026-AC-8")]
    pub fn governed(&self, id: &str, command: Command) -> Envelope {
        let name = match &command {
            Command::Hold { .. } => "hold",
            Command::Resume { .. } => "resume-control",
            Command::Cancel { .. } => "cancel",
            Command::Approve { .. } => "ack",
            Command::Refuse { .. } => "refuse",
            Command::Present { .. } => "present",
            Command::Read => "status",
            Command::Advance { .. } => "advance",
            Command::Recover => "recover",
            _ => "workflow",
        };
        self.envelope(name, self.protected(id, command, None))
    }

    #[implements("FR-026-AC-8")]
    pub(super) fn governed_object(
        &self,
        id: &str,
        value: &Value,
        command: impl FnOnce(Map<String, Value>) -> Command,
    ) -> Envelope {
        match value.as_object() {
            Some(map) => self.governed(id, command(map.clone())),
            None => self.envelope("workflow", Err(workflow::blocked())),
        }
    }

    #[implements("FR-026-AC-7", "FR-026-AC-8")]
    pub(super) fn protected(
        &self,
        id: &str,
        command: Command,
        definition: Option<&Pinned>,
    ) -> Result<Outcome> {
        let (key, revision, gate) = self
            .coordinates
            .as_ref()
            .ok_or_else(|| workflow::unknown("original coordinates"))?;
        let authority = self
            .authority
            .as_deref()
            .ok_or_else(|| workflow::unknown("owner fence"))?;
        let store = self
            .protected_store
            .as_ref()
            .ok_or_else(|| workflow::unknown("protected store"))?;
        let request = Request {
            run: id.into(),
            key: key.clone(),
            revision: *revision,
            gate: gate.clone(),
            command,
        };
        let reply = workflow::execute(store, authority, &request, definition)?;
        let mut outcome = Outcome::instance(reply.instance, reply.events);
        if reply.deferred {
            outcome.ok = false;
            outcome.state = RunState::GateDeferred
        }
        Ok(outcome)
    }
}
