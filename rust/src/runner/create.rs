//! Creating a run and finding its workflow and skill.

use super::*;

impl Runner {
    #[implements("FR-026-AC-2", "FR-026-AC-8")]
    pub(super) fn try_create(&self, input: &CreateInput) -> Result<Outcome> {
        let (workflow, skill_root) = self.resolve_for_create(input)?;
        let def = &workflow.pinned.def;
        if self.coordinates.is_some() || def.governance.is_some() {
            if input.gate_mode.is_some() || !input.gates.is_empty() {
                return Err(crate::workflow::blocked());
            }
            return self.protected(
                input.id.as_deref().unwrap_or_default(),
                Command::Create,
                Some(&workflow.pinned),
            );
        }
        let gate_config = gate_config(&workflow.pinned, input)?;
        let id = match &input.id {
            Some(id) => id.clone(),
            None => self.new_id()?,
        };
        let created = self.event(
            self.now()?,
            EventKind::WorkflowCreated,
            json!({ "definitionName": def.name }),
            Value::from(GENESIS_HASH),
        )?;
        let new = NewRun {
            id,
            def_name: def.name.clone(),
            def_version: def.version.clone(),
            def_hash: workflow.pinned.content_hash.clone(),
            writer_version: WRITER_VERSION.to_owned(),
            name: input.name.clone().unwrap_or_else(|| def.name.clone()),
            targets: input.targets.clone(),
            phase: def.initial_phase.clone(),
            gate_config,
            open_gates: Vec::new(),
            satisfied_gates: Vec::new(),
            items: IndexMap::new(),
            links: Vec::new(),
            artifacts: Vec::new(),
            open_questions: Vec::new(),
            events: vec![created.clone()],
            state_version: 0,
            skill_path: skill_root.map(|root| self.record_skill_path(&root)),
        };
        let instance = Instance(encode(&new)?);
        self.store.create(&instance)?;
        Ok(Outcome::instance(instance, vec![created]))
    }

    #[implements("FR-026-AC-7")]
    pub(super) fn resolve_for_create(
        &self,
        input: &CreateInput,
    ) -> Result<(Workflow, Option<PathBuf>)> {
        let not_found = |name: &str, message: String, path: Option<&Path>| {
            let mut details = json!({ "definitionName": name });
            if let Some(path) = path {
                details["path"] = Value::from(path.to_string_lossy());
            }
            CoreError::new(ErrorCode::DefinitionNotFound, message, details)
        };
        let Some(skill) = &input.skill_path else {
            let name = input.definition_name.as_deref().unwrap_or("workflow");
            let (_, workflow) = self.registry.get(name).ok_or_else(|| {
                not_found(
                    name,
                    format!("Workflow definition '{name}' was not found."),
                    None,
                )
            })?;
            return Ok((workflow.clone(), None));
        };
        let root = template::resolve(&self.cwd, skill);
        let mut workflows = crate::skill::load_selected(
            &root,
            &self.js,
            input.definition_name.as_deref(),
            self.coordinates.is_some(),
            None,
        )?;
        let shown = root.to_string_lossy().into_owned();
        if workflows.is_empty() {
            return Err(CoreError::new(
                ErrorCode::SkillFormatInvalid,
                format!("Skill at {shown} contains no workflows."),
                json!({ "path": shown }),
            ));
        }
        let index = match &input.definition_name {
            Some(name) => workflows
                .iter()
                .position(|w| &w.pinned.def.name == name)
                .ok_or_else(|| {
                    not_found(
                        name,
                        format!("Workflow '{name}' was not found in skill at {shown}."),
                        Some(&root),
                    )
                })?,
            None if workflows.len() == 1 => 0,
            None => {
                let available: Vec<&str> = workflows
                    .iter()
                    .map(|w| w.pinned.def.name.as_str())
                    .collect();
                return Err(CoreError::new(
                    ErrorCode::WorkflowAmbiguous,
                    format!("Skill at {shown} contains multiple workflows; specify one by name."),
                    json!({ "path": shown, "available": available }),
                ));
            }
        };
        Ok((workflows.swap_remove(index), Some(root)))
    }

    /// Loads the definition a run is pinned to.
    #[implements("FR-003-AC-5", "FR-026-AC-7", "FR-026-AC-8")]
    pub(super) fn resolve(&self, instance: &Instance) -> Result<Workflow> {
        let name = instance.get("defName").and_then(Value::as_str);
        let reference = instance.get("skillPath");
        let hash = instance.get("defHash").and_then(Value::as_str);
        let found = if jsv::truthy(reference) {
            crate::skill::load_selected(
                &self.skill_root(reference)?,
                &self.js,
                name,
                name.is_none() || hash.is_none(),
                hash,
            )?
            .into_iter()
            .find(|w| Some(w.pinned.def.name.as_str()) == name)
        } else {
            name.and_then(|name| self.registry.get(name))
                .map(|(_, w)| w.clone())
        };
        found
            .filter(|w| Some(w.pinned.content_hash.as_str()) == hash)
            .filter(|w| w.pinned.def.governance.is_none())
            .ok_or_else(|| {
                CoreError::new(
                    ErrorCode::DefinitionHashMismatch,
                    format!(
                        "Workflow definition '{}' does not match instance hash.",
                        instance.text("defName")
                    ),
                    jsv::object(&[
                        ("id", instance.get("id")),
                        ("defName", instance.get("defName")),
                    ]),
                )
            })
    }

    #[implements("FR-003-AC-4")]
    pub(super) fn record_skill_path(&self, absolute: &Path) -> SkillPathRef {
        let relative = self
            .state_parent
            .as_ref()
            .and_then(|parent| absolute.strip_prefix(parent).ok())
            .filter(|r| !r.as_os_str().is_empty())
            .map(|r| r.to_string_lossy().into_owned());
        SkillPathRef {
            extra: Map::new(),
            relative,
            absolute: absolute.to_string_lossy().into_owned(),
        }
    }

    /// Prefers the relative form, so a moved project still loads.
    pub(super) fn skill_root(&self, reference: Option<&Value>) -> Result<PathBuf> {
        let not_a_path = |field: &str| {
            CoreError::command_failed(format!("'{field}' of the run's skill path is not a string"))
        };
        let relative = jsv::prop(reference, "relative");
        if let Some(parent) = &self.state_parent {
            if jsv::truthy(relative.as_deref()) {
                let Some(Value::String(relative)) = relative.as_deref() else {
                    return Err(not_a_path("relative"));
                };
                let candidate = template::resolve(parent, Path::new(relative));
                if candidate.exists() {
                    return Ok(candidate);
                }
            }
        }
        match jsv::read(reference, "absolute")?.as_deref() {
            Some(Value::String(absolute)) => Ok(PathBuf::from(absolute)),
            _ => Err(not_a_path("absolute")),
        }
    }
}
