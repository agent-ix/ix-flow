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

    #[implements("FR-008-AC-1", "FR-008-AC-2", "FR-008-AC-3")]
    pub(super) fn try_recipe(&self, id: &str, name: &str) -> Result<Outcome> {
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
