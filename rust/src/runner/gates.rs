//! Deciding the invariants of a transition.

use super::*;

impl Runner {
    /// The evaluator registered under exactly `key`: a host's, then a
    /// caller's, then a built-in, then the skill's.
    pub(super) fn find(&self, workflow: &Workflow, key: &str) -> Option<Found<'_>> {
        let module = workflow.script.as_ref();
        if let Some(evaluator) = self.evaluators.host(key) {
            return Some(Found::Host(evaluator));
        }
        if self.caller.iter().any(|name| name == key) {
            return Some(Found::Script(
                Rc::clone(&self.js),
                module.map(|script| script.module),
            ));
        }
        if let Some(name) = built_in(key) {
            return Some(Found::Core(name));
        }
        module
            .filter(|script| script.names.iter().any(|name| name == key))
            .map(|script| Found::Script(Rc::clone(&script.peer), Some(script.module)))
    }

    /// The evaluator of a reference: of the whole reference, else of its name.
    #[implements("FR-015-AC-2", "FR-015-AC-3")]
    pub(super) fn owner(&self, workflow: &Workflow, reference: &str) -> Option<Found<'_>> {
        let name = reference.split(':').next().unwrap_or(reference);
        self.find(workflow, reference)
            .or_else(|| self.find(workflow, name))
    }

    pub(super) fn evaluate(
        &self,
        workflow: &Workflow,
        found: Found<'_>,
        reference: &str,
        transition: &Transition,
        arg: &str,
        instance: &mut Instance,
    ) -> Result<Verdict> {
        let def = &workflow.pinned.def;
        let context = Context {
            definition: def,
            instance,
            arg,
        };
        match found {
            Found::Host(evaluator) => Ok(evaluator(&context)),
            Found::Core(name) => match run_built_in(name, &Facts::of(&context))? {
                Built::Verdict(verdict) => Ok(verdict),
                Built::Delegate(custom) => match self.find(workflow, &custom) {
                    None => Ok(Err(Failure::new(
                        "invariant_custom_unknown",
                        json!({ "interviewId": arg, "customInvariant": custom }),
                    ))),
                    Some(Found::Core("interview.complete")) => Err(CoreError::command_failed(
                        "Maximum call stack size exceeded",
                    )),
                    Some(next) => {
                        let none = Transition {
                            from: String::new(),
                            to: String::new(),
                            invariants: Vec::new(),
                            default_gate: GateMode::Auto,
                        };
                        self.evaluate(workflow, next, &custom, &none, arg, instance)
                    }
                },
            },
            Found::Script(peer, module) => {
                let reply = peer.call(
                    "evaluate",
                    json!({
                        "module": module,
                        "reference": reference,
                        "definition": shown_definition(&workflow.pinned)?,
                        "instance": encode(instance)?,
                        "transition": encode(transition)?,
                        "arg": arg,
                    }),
                )?;
                adopt(instance, &reply);
                verdict(reply.get("failure"))
            }
        }
    }

    /// The verdicts of a batch provider on `batch`, in order.
    pub(super) fn ask(
        &self,
        workflow: &Workflow,
        transition: &Transition,
        instance: &mut Instance,
        batch: &[String],
    ) -> Result<Vec<Verdict>> {
        if let Some(provider) = &workflow.provider {
            return provider.evaluate(instance, &transition.key(), batch, &self.now()?);
        }
        let Some(host) = &workflow.batch else {
            return Ok(Vec::new());
        };
        let reply = host.peer.call(
            "batch",
            json!({
                "provider": host.provider,
                "module": workflow.script.as_ref().map(|s| s.module),
                "definition": shown_definition(&workflow.pinned)?,
                "instance": encode(instance)?,
                "transition": encode(transition)?,
                "evaluatedAt": self.now()?,
                "references": batch,
            }),
        )?;
        adopt(instance, &reply);
        reply["failures"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|failure| verdict(Some(failure)))
            .collect()
    }

    pub(super) fn owned_by_provider(&self, workflow: &Workflow, reference: &str) -> Result<bool> {
        if let Some(provider) = &workflow.provider {
            return Ok(provider.owns(reference));
        }
        let Some(host) = &workflow.batch else {
            return Ok(false);
        };
        let reply = host.peer.call(
            "owns",
            json!({ "provider": host.provider, "reference": reference }),
        )?;
        Ok(reply.as_bool() == Some(true))
    }

    #[implements("FR-005-AC-1", "FR-005-AC-2", "FR-005-AC-3")]
    pub(super) fn check_transition<'a>(
        &self,
        workflow: &'a Workflow,
        instance: &mut Instance,
        to: &str,
    ) -> Result<&'a Transition> {
        let def = &workflow.pinned.def;
        let (id, from) = (instance.text("id"), instance.text("phase"));
        let phase = instance.get("phase").and_then(Value::as_str);
        let transition = def
            .transitions
            .iter()
            .find(|t| Some(t.from.as_str()) == phase && t.to == to)
            .ok_or_else(|| {
                let target = Value::from(to);
                CoreError::new(
                    ErrorCode::TransitionNotFound,
                    format!("Workflow instance '{id}' cannot transition from '{from}' to '{to}'."),
                    jsv::object(&[
                        ("id", instance.get("id")),
                        ("from", instance.get("phase")),
                        ("to", Some(&target)),
                    ]),
                )
            })?;
        let given_id = instance.get("id").cloned();
        // `{ id, from: transition.from, to: transition.to }`, without an absent id.
        let about = |mut details: Value| {
            if let (Some(given), Some(map)) = (&given_id, details.as_object_mut()) {
                map.shift_insert(0, "id".to_owned(), given.clone());
            }
            details
        };

        // Every reference needs an owner before anything is evaluated or run.
        let mut batch: Vec<String> = Vec::new();
        for reference in &transition.invariants {
            if self.owner(workflow, reference).is_some() {
                continue;
            }
            if !self.owned_by_provider(workflow, reference)? {
                return Err(CoreError::new(
                    ErrorCode::TransitionInvariantUnregistered,
                    format!(
                        "Workflow instance '{id}' cannot transition from '{from}' to '{to}': invariant '{reference}' is not registered."
                    ),
                    about(json!({ "from": from, "to": to, "invariant": reference })),
                ));
            }
            if !batch.contains(reference) {
                batch.push(reference.clone());
            }
        }

        let mut external: Option<Vec<Verdict>> = None;
        for reference in &transition.invariants {
            let judged = if let Some(found) = self.owner(workflow, reference) {
                let arg = reference.split_once(':').map_or("", |(_, arg)| arg);
                self.evaluate(workflow, found, reference, transition, arg, instance)?
            } else {
                let verdicts = match &external {
                    Some(verdicts) => verdicts,
                    None => external.insert(self.ask(workflow, transition, instance, &batch)?),
                };
                batch
                    .iter()
                    .position(|b| b == reference)
                    .and_then(|i| verdicts.get(i))
                    .cloned()
                    .ok_or_else(|| {
                        CoreError::new(
                            ErrorCode::InvariantProviderOutputMalformed,
                            format!("External invariant provider omitted '{reference}'."),
                            json!({ "invariant": reference }),
                        )
                    })?
            };
            if let Err(failure) = judged {
                return Err(CoreError::new(
                    ErrorCode::TransitionInvariantFailed,
                    format!(
                        "Workflow instance '{id}' cannot transition from '{from}' to '{to}': {}",
                        failure.message
                    ),
                    about(json!({
                        "from": from,
                        "to": to,
                        "invariant": reference,
                        "invariantCode": failure.code,
                        "invariantDetails": failure.details,
                    })),
                ));
            }
        }
        Ok(transition)
    }
}
