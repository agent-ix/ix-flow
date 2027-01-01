//! Running a recipe.

use super::reply::run_of;
use super::*;

impl Runner {
    pub(super) fn run_step(&self, id: &str, step: &RecipeStep) -> Envelope {
        match step {
            RecipeStep::Advance { to } => self.advance(id, to),
            RecipeStep::AddItem { item_type, item } => self.add_item(id, item_type, item),
            RecipeStep::UpdateItem {
                item_type,
                item_id,
                patch,
            } => self.update_item(id, item_type, item_id, patch),
            RecipeStep::LinkItems { link } => self.link_items(id, link),
            RecipeStep::RecordAnswers {
                interview_id,
                answers,
                merge,
            } => self.record_answers(id, interview_id, answers, merge.unwrap_or(false)),
        }
    }

    #[implements("FR-008-AC-1", "FR-008-AC-2", "FR-008-AC-3", "FR-026-AC-8")]
    pub(super) fn try_recipe(&self, id: &str, name: &str) -> Result<Outcome> {
        if let Some((key, revision, gate)) = &self.coordinates {
            let owner = self
                .authority
                .as_deref()
                .ok_or_else(|| crate::workflow::unknown("owner fence"))?;
            let store = self
                .protected_store
                .as_ref()
                .ok_or_else(|| crate::workflow::unknown("protected store"))?;
            let mut request = Request {
                key: key.clone(),
                revision: *revision,
                gate: gate.clone(),
                run: id.to_owned(),
                command: Command::Recipe { name: name.into() },
            };
            let plan = crate::workflow::execute(store, owner, &request, None)?;
            let mut outcome = Outcome::instance(plan.instance, Vec::new());
            let mut steps = Vec::new();
            for (index, step) in plan.steps.iter().enumerate() {
                request.key = format!("{key}/{index}");
                request.command = step_command(step)?;
                let result = crate::workflow::execute(store, owner, &request, None)?;
                outcome.events.extend(result.events);
                outcome = Outcome::instance(result.instance, outcome.events);
                steps.push(RecipeStepRun {
                    index,
                    command: step.command(),
                    ok: true,
                    state: RunState::Ok,
                });
                // An advance is a durable reservation or input obligation.
                // Continuing it requires independent gate and owner inputs.
                if matches!(step, RecipeStep::Advance { .. }) {
                    break;
                }
                request.revision = outcome.run.0["stateVersion"]
                    .as_u64()
                    .ok_or_else(|| crate::workflow::unknown("revision"))?;
                request.gate = serde_json::from_value(outcome.run.0["gate"].clone())
                    .map_err(|_| crate::workflow::unknown("gate compare"))?;
            }
            outcome.recipe_steps = Some(steps);
            return Ok(outcome);
        }
        let mut current = self.store.read(id, "skillPath")?;
        let workflow = self.resolve(&current)?;
        let def = &workflow.pinned.def;
        let declared = def.recipes.as_ref();
        let recipe = declared.and_then(|all| all.get(name)).ok_or_else(|| {
            let available: Vec<&String> = def.recipes.iter().flat_map(IndexMap::keys).collect();
            CoreError::new(
                ErrorCode::RecipeNotFound,
                format!("Workflow recipe '{name}' was not found on '{}'.", def.name),
                json!({ "id": id, "recipe": name, "available": available }),
            )
        })?;
        let mut events = Vec::new();
        let mut steps = Vec::new();
        let mut followups = None;
        for (index, step) in recipe.steps.iter().enumerate() {
            let result = self.run_step(id, step);
            steps.push(RecipeStepRun {
                index,
                command: step.command(),
                ok: result.ok(),
                state: result.state(),
            });
            let ok = result.ok();
            let state = result.state();
            let mut error = result.error().cloned();
            if let Envelope::Completed(completed) = result {
                events.extend(completed.events);
                followups = completed.interview_followups.or(followups);
                let data = encode(&completed.data)?;
                if run_of(&data).is_some() {
                    current = Instance(data);
                }
            }
            if !ok {
                if let Some(error) = &mut error {
                    error.details.insert("recipe".to_owned(), Value::from(name));
                    error.details.insert("step".to_owned(), Value::from(index));
                    error
                        .details
                        .insert("stepCommand".to_owned(), Value::from(step.command()));
                }
                let mut outcome = Outcome::instance(current, events);
                outcome.ok = false;
                outcome.state = state;
                outcome.error = error;
                outcome.recipe_steps = Some(steps);
                return Ok(outcome);
            }
        }
        let mut outcome = Outcome::instance(current, events);
        outcome.recipe_steps = Some(steps);
        outcome.interview_followups = followups;
        Ok(outcome)
    }
}

#[implements("FR-026-AC-8")]
fn step_command(step: &RecipeStep) -> Result<Command> {
    Ok(match step {
        RecipeStep::Advance { to } => Command::Advance { to: to.clone() },
        RecipeStep::AddItem { item_type, item } => Command::Add {
            kind: item_type.clone(),
            item: require_object(item, "item")?.clone(),
        },
        RecipeStep::UpdateItem {
            item_type,
            item_id,
            patch,
        } => Command::Update {
            kind: item_type.clone(),
            id: item_id.clone(),
            patch: require_object(patch, "patch")?.clone(),
        },
        RecipeStep::LinkItems { link } => {
            let field = |key: &str| {
                link[key]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(crate::workflow::blocked)
            };
            Command::Link {
                kind: field("kind")?,
                source: field("from")?,
                target: field("to")?,
            }
        }
        RecipeStep::RecordAnswers {
            interview_id,
            answers,
            ..
        } => Command::Answer {
            interview: interview_id.clone(),
            answers: answers.clone(),
        },
    })
}
