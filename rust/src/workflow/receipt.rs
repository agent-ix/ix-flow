//! Original catalogue occurrences. The local history spelling is a projection.
use super::*;
use crate::event::{Actor, Event, EventKind};

#[derive(Serialize)]
struct Identity<'a> {
    kind: &'a str,
    issuer: &'a str,
    issued_id: &'a str,
}
#[derive(Serialize)]
struct Revision {
    value: u64,
}
#[derive(Serialize)]
struct Occurrence<'a> {
    instant: &'a str,
    domain: &'a str,
}
#[derive(Serialize)]
struct Wire<'a> {
    event_id: Identity<'a>,
    event_kind: &'a str,
    schema_version: &'a str,
    producer: &'a str,
    producer_identity: Identity<'a>,
    subject_kind: &'a str,
    subject_id: Identity<'a>,
    subject_revision: Revision,
    occurred_at: Occurrence<'a>,
    observed_at: &'a str,
    authority_reference: Identity<'a>,
    model_revision: Identity<'a>,
    correlation_id: &'a str,
    causation_event_id: Identity<'a>,
    evidence_references: Vec<Identity<'a>>,
    effect_intent_id: Identity<'a>,
    payload: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    case_revision: Option<Identity<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    assignment_epoch: Option<Revision>,
}

#[derive(Debug)]
pub(super) struct Move {
    pub run: Run,
    pub row: String,
    pub event: Option<Event>,
    pub effects: Vec<std::convert::Infallible>,
    pub evidence: BTreeMap<String, Proof>,
    pub projection: bool,
}
impl Context<'_> {
    #[implements("FR-026-AC-1", "FR-026-AC-6")]
    pub(super) fn finish(
        &self,
        run: Run,
        chosen: selection::Binding,
        output: Option<EventKind>,
    ) -> Result<Move> {
        let mut evidence = BTreeMap::new();
        for &fact in chosen.facts {
            let proof = self.cut.facts.get(fact).ok_or_else(|| unknown(fact))?;
            let original = match fact {
                "E285" => run.committed.as_ref().map(|(_, id)| id),
                "E504" => run.cancellation.as_ref(),
                "E286" => run.gate()?.deferred.as_ref(),
                "E287" | "E288" | "E507" => run.gate()?.outcome.as_ref(),
                _ => Some(&proof.reference),
            };
            if original != Some(&proof.reference) {
                return Err(unknown(fact));
            }
            evidence.insert(fact.to_owned(), proof.clone());
        }
        if chosen.owner == "M71" && matches!(chosen.number, 10..=13 | 15 | 16) {
            for (name, v) in &self.cut.verdicts {
                run::verify_verdict(&self.cut.facts, name, v)?;
                let key = format!("evaluator/{name}");
                evidence.insert(key.clone(), self.cut.facts[&key].clone());
            }
        }
        self.record(run, chosen.id(), output, evidence)
    }
    pub(super) fn movement(
        &self,
        run: Run,
        row: String,
        output: Option<EventKind>,
    ) -> Result<Move> {
        self.record(run, row, output, BTreeMap::new())
    }
    #[implements("FR-026-AC-1")]
    fn record(
        &self,
        run: Run,
        row: String,
        output: Option<EventKind>,
        evidence: BTreeMap<String, Proof>,
    ) -> Result<Move> {
        let event = output
            .map(|kind| self.event(&run, kind, &evidence))
            .transpose()?;
        let projection = matches!(
            row.as_str(),
            "M72-B25" | "M72-B26" | "M71-B33" | "M71-B34" | "read"
        );
        Ok(Move {
            run,
            row,
            event,
            effects: Vec::new(),
            evidence,
            projection,
        })
    }

    #[implements("FR-026-AC-1", "FR-026-AC-6")]
    fn event(&self, r: &Run, kind: EventKind, evidence: &BTreeMap<String, Proof>) -> Result<Event> {
        let q = self.request;
        let c = self.cut;
        let reference =
            |kind: &str, id: &str| json!({"kind":kind,"issuer":"ix-flow","issued_id":id});
        let principal =
            |p: &Principal| json!({"kind":"principal","issuer":p.issuer,"issued_id":p.id});
        let item_identity = |id: &str| -> Result<String> {
            let mut kinds = r.items.iter().filter(|(_, items)| items.contains_key(id));
            let (kind, _) = kinds.next().ok_or_else(|| unknown("item identity"))?;
            if kinds.next().is_some() {
                return Err(unknown("ambiguous item identity"));
            }
            let escape = |s: &str| s.replace('%', "%25").replace('/', "%2F");
            Ok(format!("{}/{}/{}", escape(&r.id), escape(kind), escape(id)))
        };
        let run = reference("workflow_run", &r.id);
        let mut subject = "workflow_run";
        let mut subject_id = r.id.clone();
        let mut revision = r.revision;
        let gate = || input::binding(r, self.policy);
        let token = || -> Result<Value> {
            Ok(reference(
                "gate_reference",
                r.gate()?.token.as_deref().ok_or_else(|| unknown("token"))?,
            ))
        };
        let (number, mut payload) = match (kind, &q.command) {
            (EventKind::WorkflowCreated, _) => (
                "E284",
                json!({"definition":reference("definition",&r.definition),"run_identity":run,"actor":principal(&c.identity())}),
            ),
            (EventKind::AdvanceRequested, Command::Advance { to }) => (
                "E505",
                json!({"run":run,"target_phase":reference("phase",to),"expected_revision":Revision{value:q.revision}}),
            ),
            (EventKind::PhaseAdvanced, _) => {
                let (p, _) = r.committed.as_ref().ok_or_else(|| unknown("E285"))?;
                (
                    "E285",
                    json!({"prior_phase":reference("phase",&p.from),"target_phase":reference("phase",&r.phase),"revision":Revision{value:r.revision}}),
                )
            }
            (EventKind::GateDeferred, _) => (
                "E286",
                json!({"gate":gate()?,"token":token()?,"required_actor":principal(self.human(r)?)}),
            ),
            (EventKind::GatePresented, _) => (
                "E506",
                json!({"gate":gate()?,"token_reference":token()?,"required_actor":principal(self.human(r)?)}),
            ),
            (EventKind::GateAcknowledged, _) => (
                "E287",
                json!({"gate":gate()?,"token":token()?,"response":match &q.command{Command::Refuse{reason,..}=>json!({"decision":"refused","reason":reason,"actor":principal(&c.identity())}),_=>json!({"decision":"approved","actor":principal(&c.identity())})}}),
            ),
            (EventKind::GateExpired, _) => (
                "E507",
                json!({"gate":gate()?,"declared_expiry":r.gate()?.deadline,"deadline":reference("registration",r.gate()?.registration.as_deref().ok_or_else(||unknown("registration"))?)}),
            ),
            (EventKind::GateAutoAcked, _) => (
                "E288",
                json!({"gate":gate()?,"configured_rule":reference("rule",c.automatic.as_deref().ok_or_else(||unknown("automatic"))?),"evidence":evidence.values().collect::<Vec<_>>()}),
            ),
            (EventKind::WorkflowHeld, Command::Hold { cause, condition }) => (
                "E502",
                json!({"run":run,"cause":reference("cause",cause),"resume_condition":reference("condition",condition)}),
            ),
            (EventKind::WorkflowResumed, Command::Resume { hold }) => (
                "E503",
                json!({"run":run,"cleared_cause":reference("hold",hold)}),
            ),
            (EventKind::WorkflowCancelled, Command::Cancel { reason }) => (
                "E504",
                json!({"run":run,"reason":reference("reason",reason)}),
            ),
            (EventKind::AnswersRecorded, Command::Answer { interview, answers }) => (
                "E289",
                json!({"run":run,"question_identities":answers.keys().map(|key|json!({"interview":interview,"key":key})).collect::<Vec<_>>(),"responses":answers.values().map(|v|json!({"value":v})).collect::<Vec<_>>()}),
            ),
            (
                EventKind::ItemsLinked,
                Command::Link {
                    kind,
                    source,
                    target,
                },
            ) => (
                "E293",
                json!({"source_item":reference("workflow_item",&item_identity(source)?),"target_item":reference("workflow_item",&item_identity(target)?),"relationship":reference("relationship",kind)}),
            ),
            (
                EventKind::ItemAdded | EventKind::ItemSystemSeeded,
                Command::Add { kind, item } | Command::Seed { kind, item },
            ) => {
                subject = "workflow_item";
                subject_id = item_identity(run::item_id(item)?)?;
                let item = reference(subject, &subject_id);
                if matches!(q.command, Command::Seed { .. }) {
                    ("E292", json!({"system_owned_item":item}))
                } else {
                    (
                        "E290",
                        json!({"run":run,"item":item,"type":reference("type",kind)}),
                    )
                }
            }
            (EventKind::ItemUpdated, Command::Update { id, .. }) => {
                subject = "workflow_item";
                subject_id = item_identity(id)?;
                (
                    "E291",
                    json!({"item":reference(subject,&subject_id),"revision":Revision{value:r.revision}}),
                )
            }
            _ => return Err(unknown("event payload")),
        };
        payload["occurred_at"] = Value::from(self.now);
        if matches!(number, "E286" | "E287" | "E288" | "E506" | "E507") {
            let g = r.gate()?;
            subject = "workflow_gate";
            subject_id = format!("{}/{}", r.id, g.compare.generation);
            revision = g.compare.revision;
        }
        let wire = Wire {
            event_id: Identity {
                kind: "event",
                issuer: "ix-flow",
                issued_id: self.id,
            },
            event_kind: number,
            schema_version: "1",
            producer: &c.role,
            producer_identity: Identity {
                kind: "principal",
                issuer: &c.issuer,
                issued_id: &c.principal,
            },
            subject_kind: subject,
            subject_id: Identity {
                kind: subject,
                issuer: "ix-flow",
                issued_id: &subject_id,
            },
            subject_revision: Revision { value: revision },
            occurred_at: Occurrence {
                instant: self.now,
                domain: "UTC",
            },
            observed_at: self.now,
            authority_reference: Identity {
                kind: "authority",
                issuer: &c.authorization.authority,
                issued_id: &c.authorization.reference,
            },
            model_revision: Identity {
                kind: "model_revision",
                issuer: "ix-flow",
                issued_id: selection::MODEL,
            },
            correlation_id: &r.invocation,
            causation_event_id: Identity {
                kind: "event",
                issuer: &c.cause.authority,
                issued_id: &c.cause.reference,
            },
            evidence_references: evidence
                .values()
                .map(|p| Identity {
                    kind: "evidence",
                    issuer: &p.authority,
                    issued_id: &p.reference,
                })
                .collect(),
            effect_intent_id: Identity {
                kind: "effect_intent",
                issuer: "Board",
                issued_id: &r.invocation,
            },
            case_revision: r.assignment.as_ref().map(|a| Identity {
                kind: "case_revision",
                issuer: "Board",
                issued_id: &a.case.2,
            }),
            assignment_epoch: r.assignment.as_ref().map(|a| Revision {
                value: a.assignment.1,
            }),
            payload,
        };
        Ok(Event::new(
            self.id.into(),
            self.now.into(),
            Actor {
                kind: c.actor,
                id: c.principal.clone(),
                ack_token: None,
                extra: Map::new(),
            },
            kind,
            encode(&wire)?,
            Value::from(self.previous),
        ))
    }
}
