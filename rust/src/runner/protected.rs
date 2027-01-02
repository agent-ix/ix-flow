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

    /// Compose the production read-only Board assignment authority around
    /// the host's Board M12 current-assignment callback. A missing or refused
    /// callback keeps the protected read unavailable.
    #[implements("FR-026-AC-6", "FR-026-AC-7", "FR-026-AC-8")]
    pub fn with_m12_assignment_readback(
        mut self,
        readback: Box<dyn workflow::M12AssignmentReadback>,
    ) -> Self {
        if let Some(store) = self.protected_store.as_ref() {
            self.authority = Some(Box::new(workflow::BoardAssignmentAuthority::new(
                store.clone(),
                readback,
            )));
        }
        self
    }

    /// Compose the production M71-backed M70 assurance authority. Flow
    /// resolves the persisted E284 admission and current E287/E288 before
    /// acquiring the M70 owner's enrollment fence. Missing enrollment refuses.
    #[implements("FR-026-AC-6", "FR-026-AC-7", "FR-026-AC-8")]
    pub fn with_m70_assurance_enrollment(
        mut self,
        enrollment: Box<dyn workflow::M70AssuranceEnrollment>,
    ) -> Self {
        if let Some(store) = self.protected_store.as_ref() {
            self.authority = Some(Box::new(workflow::M71AssuranceAuthority::new(
                store.clone(),
                enrollment,
            )));
        }
        self
    }

    /// Supply original operation coordinates to the next Runner call.
    #[implements("FR-026-AC-8")]
    pub fn with_request(mut self, key: String, revision: u64, gate: Option<Compare>) -> Self {
        self.coordinates = Some((key, revision, gate));
        self
    }

    /// Visit the exact M72 gate named by the authenticated M70 observation
    /// source. `gate_proof` comes from `Observation::Source` and is distinct
    /// from the M70 locator original carried opaquely in `query`. Flow resolves
    /// the M71 admission and read requests from its ledger before visiting.
    #[implements("FR-026-AC-8")]
    pub fn with_assurance_readback<Q, T>(
        &self,
        gate_proof: &workflow::Proof,
        query: &Q,
        visit: impl FnOnce(
            &workflow::AssuranceReadCut,
            &workflow::Reply,
            &Q,
            &workflow::AssuranceEvent,
        ) -> T,
    ) -> Result<T> {
        let authority = self
            .authority
            .as_deref()
            .ok_or_else(|| workflow::unknown("owner fence"))?;
        let store = self
            .protected_store
            .as_ref()
            .ok_or_else(|| workflow::unknown("protected store"))?;
        workflow::assurance_readback(store, authority, gate_proof, query, visit)
    }

    /// Visit exact Flow originals for M76 qualification while keeping the
    /// owner fence held through M76's read-only observation.
    #[implements("FR-026-AC-8")]
    pub fn with_qualification_readback<Q, T>(
        &self,
        request: &workflow::QualificationReadRequest,
        query: &Q,
        visit: impl FnOnce(
            &workflow::QualificationReadCut,
            &workflow::Reply,
            &Q,
            &workflow::QualificationReadback,
        ) -> T,
    ) -> Result<T> {
        let authority = self
            .authority
            .as_deref()
            .ok_or_else(|| workflow::unknown("owner fence"))?;
        let store = self
            .protected_store
            .as_ref()
            .ok_or_else(|| workflow::unknown("protected store"))?;
        workflow::qualification_readback(store, authority, request, query, visit)
    }

    /// Visit an immutable M71 E284 original selected by an exact Flow proof.
    /// The owner resolves the run and key from protected records and holds its
    /// fence through the visitor; the opaque query cannot select authority.
    #[implements("FR-026-AC-8")]
    pub fn with_m71_original_readback<Q, T>(
        &self,
        proof: &workflow::Proof,
        query: &Q,
        visit: impl FnOnce(&workflow::M71OriginalReadCut, &workflow::M71OriginalReceipt, &Q) -> T,
    ) -> Result<T> {
        let authority = self
            .authority
            .as_deref()
            .ok_or_else(|| workflow::unknown("owner fence"))?;
        let store = self
            .protected_store
            .as_ref()
            .ok_or_else(|| workflow::unknown("protected store"))?;
        workflow::m71_original_readback(store, authority, proof, query, visit)
    }

    /// Visit the immutable M71 E284 original selected by an exact Flow proof
    /// under an authenticated initiating M68 duty consumer.
    #[implements("FR-026-AC-8")]
    pub fn with_m71_duty_readback<Q, T>(
        &self,
        proof: &workflow::Proof,
        query: &Q,
        visit: impl FnOnce(&workflow::M71DutyReadCut, &workflow::M71OriginalReceipt, &Q) -> T,
    ) -> Result<T> {
        let authority = self
            .authority
            .as_deref()
            .ok_or_else(|| workflow::unknown("owner fence"))?;
        let store = self
            .protected_store
            .as_ref()
            .ok_or_else(|| workflow::unknown("protected store"))?;
        workflow::m71_duty_readback(store, authority, proof, query, visit)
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
