//! Moving a run to its next phase.

use super::*;

impl Runner {
    #[implements("FR-006-AC-1", "FR-006-AC-4", "FR-023-AC-3", "FR-026-AC-8")]
    pub(super) fn try_advance(&self, id: &str, to: &str) -> Result<Outcome> {
        let mut current = self.store.read(id, "skillPath")?;
        let workflow = self.resolve(&current)?;
        let transition = self.check_transition(&workflow, &mut current, to)?;
        let key = transition.key();
        let chosen = jsv::read(current.get("gateConfig"), &key)?;
        let mode = match chosen.as_deref() {
            None | Some(Value::Null) => Some(transition.default_gate),
            Some(Value::String(mode)) => GateMode::deserialize(Value::from(mode.as_str())).ok(),
            Some(_) => None,
        };
        let mode = mode.ok_or_else(|| CoreError::command_failed("Invalid gate mode"))?;
        let confirmed = if mode == GateMode::Hitl {
            gate_with(listed(&current, "satisfiedGates")?, "transitionKey", &key)?
        } else {
            None
        };
        if crate::workflow::local_gate(mode, transition, confirmed)?
            == crate::workflow::Route::Defer
        {
            let open = listed(&current, "openGates")?;
            let (saved, events) = if let Some(existing) = gate_with(open, "transitionKey", &key)? {
                crate::workflow::local_gate(mode, transition, Some(existing))?;
                (current, Vec::new())
            } else {
                let gate = Gate {
                    extra: Map::new(),
                    token: format!("ack_{}", self.new_id()?),
                    transition_key: key.clone(),
                    from: transition.from.clone(),
                    to: transition.to.clone(),
                    kind: key,
                    issued_at: self.now()?,
                };
                let gate = encode(&gate)?;
                let mut gates = open.to_vec();
                gates.push(gate.clone());
                let prev = last_hash(&current)?;
                let event = self.event(self.now()?, EventKind::GateDeferred, gate, prev)?;
                let next = with(&current, "openGates", Value::Array(gates));
                let events = vec![event];
                (self.commit(&current, &events, next, "id")?, events)
            };
            let mut outcome = Outcome::instance(saved, events);
            outcome.ok = false;
            outcome.state = RunState::GateDeferred;
            return Ok(outcome);
        }

        let mut next = with(&current, "phase", Value::from(to));
        for field in ["openGates", "satisfiedGates"] {
            let gates = listed(&next, field)?;
            let rest = gates_without(gates, "transitionKey", &key)?;
            next = with(&next, field, Value::Array(rest));
        }
        if let Some(artifacts) = self.render_artifacts(&workflow, &next)? {
            next = with(&next, "artifacts", Value::Array(artifacts));
        }
        let mut events = Vec::new();
        let mut prev = last_hash(&current)?;
        // The phase as the run holds it: a module may have rewritten it.
        let from = current.get("phase");
        let target = Value::from(to);
        // No person reviewed a gate the definition asked one for.
        if mode == GateMode::FullAuto && transition.default_gate == GateMode::Hitl {
            let event = self.event(
                self.now()?,
                EventKind::GateAutoAcked,
                jsv::object(&[
                    ("transitionKey", Some(&Value::from(key.as_str()))),
                    ("from", from),
                    ("to", Some(&target)),
                    ("defaultGate", Some(&encode(&transition.default_gate)?)),
                ]),
                prev,
            )?;
            prev = Value::from(event.hash.as_str());
            events.push(event);
        }
        events.push(self.event(
            self.now()?,
            EventKind::PhaseAdvanced,
            jsv::object(&[("from", from), ("to", Some(&target))]),
            prev,
        )?);
        // The follow-ups of declared interviews read the phase before the id.
        let key = match workflow.pinned.def.interviews {
            Some(_) => "phase",
            None => "id",
        };
        let saved = self.commit(&current, &events, next, key)?;
        let followups = follow_ups(&workflow.pinned.def, &saved)?;
        let mut outcome = Outcome::instance(saved, events);
        outcome.interview_followups = Some(followups);
        Ok(outcome)
    }

    pub(super) fn render_artifacts(
        &self,
        workflow: &Workflow,
        advanced: &Instance,
    ) -> Result<Option<Vec<Value>>> {
        let eligible: Vec<_> = workflow
            .pinned
            .def
            .artifact_templates
            .iter()
            .flatten()
            .filter(|(_, t)| {
                let phase = advanced.get("phase").and_then(Value::as_str);
                t.phase.as_ref().is_none_or(|p| Some(p.as_str()) == phase)
            })
            .collect();
        if eligible.is_empty() {
            return Ok(None);
        }
        let reference = advanced.get("skillPath");
        let skill = if jsv::truthy(reference) {
            Some(self.skill_root(reference)?)
        } else {
            None
        };
        let skill = skill
            .filter(|path| !path.as_os_str().is_empty())
            .ok_or_else(|| {
                CoreError::new(
                    ErrorCode::TemplateSourceMissing,
                    "Workflows that declare artifactTemplates must be loaded via path-mode (skillPath).",
                    jsv::object(&[
                        ("defName", advanced.get("defName")),
                        ("phase", advanced.get("phase")),
                    ]),
                )
            })?;
        // A run written under an id that is no file name is refused before an
        // artifact of it is written.
        check_id(&advanced.text("id"))?;
        let scope = Scope {
            instance: jsv::object(&[
                ("id", advanced.get("id")),
                ("phase", advanced.get("phase")),
                ("defName", advanced.get("defName")),
            ]),
            items: template::index_items(advanced.get("items"))?,
            now: self.now()?,
            uuid: self.new_id()?,
        };
        // Records that do not have the record shape are dropped.
        let recorded = match advanced.get("artifacts") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(records)) => records.clone(),
            Some(Value::String(_)) => Vec::new(),
            Some(_) => {
                return Err(CoreError::command_failed(
                    "'artifacts' in the run file is not a list",
                ));
            }
        };
        let mut prior: IndexMap<String, ArtifactRecord> = recorded
            .iter()
            .filter(|v| v.is_object())
            .filter_map(|v| json::typed::<ArtifactRecord>(v.clone()).ok())
            .map(|r| (r.template_id.clone(), r))
            .collect();
        let roots = Roots {
            skill: &skill,
            project: self.state_parent.as_deref().unwrap_or(&self.cwd),
        };
        let mut records = Vec::new();
        for (template_id, definition) in eligible {
            let record = template::render(
                template_id,
                definition,
                roots,
                &scope,
                prior.get(template_id),
            )
            .map_err(|mut e| {
                e.details
                    .insert("templateId".to_owned(), Value::from(template_id.as_str()));
                e
            })?;
            prior.shift_remove(template_id);
            records.push(record);
        }
        records.extend(prior.into_values());
        records.iter().map(encode).collect::<Result<_>>().map(Some)
    }
}
