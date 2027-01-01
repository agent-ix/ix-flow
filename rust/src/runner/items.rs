//! Items, links and interview answers.

use super::*;

impl Runner {
    /// Adds an item.
    #[implements("FR-009-AC-1", "FR-009-AC-2", "FR-026-AC-8")]
    pub fn add_item(&self, id: &str, item_type: &str, item: &Value) -> Envelope {
        if self.coordinates.is_some() {
            return self.governed_object(id, item, |item| Command::Add {
                kind: item_type.into(),
                item,
            });
        }
        let outcome = self.mutate(id, "skillPath", |current| {
            let workflow = self.resolve(current)?;
            // Only a host seeds these, even while the type is empty.
            if workflow.pinned.def.is_system_owned(item_type) {
                return Err(system_owned(id, item_type));
            }
            let existing = items_of(current, item_type)?;
            let new_id = item_id_required(id, item_type, item)?;
            let existing = jsv::array(Some(existing.as_ref()), "items")?;
            if existing.iter().any(|c| item_id(c) == Some(new_id)) {
                return Err(CoreError::new(
                    ErrorCode::ItemAlreadyExists,
                    format!("Workflow item '{new_id}' already exists in '{item_type}'."),
                    json!({ "id": id, "type": item_type, "itemId": new_id }),
                ));
            }
            let mut list = existing.clone();
            list.push(item.clone());
            Ok((
                with_items(current, item_type, list),
                EventKind::ItemAdded,
                json!({ "type": item_type, "itemId": new_id }),
            ))
        });
        self.envelope("add-item", outcome)
    }

    /// Seeds a system-owned item from a trusted host.
    #[implements("FR-022-AC-11", "FR-026-AC-8")]
    pub fn seed_system_owned_item(&self, id: &str, item_type: &str, item: &Value) -> Envelope {
        if self.coordinates.is_some() {
            return self.governed_object(id, item, |item| Command::Seed {
                kind: item_type.into(),
                item,
            });
        }
        let outcome = self.mutate(id, "skillPath", |current| {
            let workflow = self.resolve(current)?;
            let details = json!({ "id": id, "type": item_type });
            if self.actor.kind != ActorKind::Service {
                return Err(CoreError::new(
                    ErrorCode::SystemOwnedItemHostRequired,
                    "Only a trusted host runner can seed a system-owned item.",
                    details,
                ));
            }
            if !workflow.pinned.def.is_system_owned(item_type) {
                return Err(CoreError::new(
                    ErrorCode::ItemTypeNotSystemOwned,
                    format!("Workflow item type '{item_type}' is not system-owned."),
                    details,
                ));
            }
            let existing = items_of(current, item_type)?;
            let length = jsv::prop(Some(existing.as_ref()), "length");
            if length.and_then(|n| n.as_f64()).is_some_and(|n| n > 0.0) {
                return Err(system_owned(id, item_type));
            }
            let new_id = item_id_required(id, item_type, item)?;
            Ok((
                with_items(current, item_type, vec![item.clone()]),
                EventKind::ItemSystemSeeded,
                json!({ "type": item_type, "itemId": new_id }),
            ))
        });
        self.envelope("seed-system-owned-item", outcome)
    }

    /// Overwrites fields of an item.
    #[implements("FR-019-AC-1", "FR-019-AC-2", "FR-019-AC-3", "FR-026-AC-8")]
    pub fn update_item(&self, id: &str, item_type: &str, target: &str, patch: &Value) -> Envelope {
        if self.coordinates.is_some() {
            return self.governed_object(id, patch, |patch| Command::Update {
                kind: item_type.into(),
                id: target.into(),
                patch,
            });
        }
        let outcome = self.mutate(id, "skillPath", |current| {
            let workflow = self.resolve(current)?;
            if workflow.pinned.def.is_system_owned(item_type) {
                return Err(system_owned(id, item_type));
            }
            let patch = require_object(patch, "patch")?;
            let existing = items_of(current, item_type)?;
            let existing = jsv::array(Some(existing.as_ref()), "items")?;
            let Some(at) = existing.iter().position(|c| item_id(c) == Some(target)) else {
                return Err(CoreError::new(
                    ErrorCode::ItemNotFound,
                    format!("Workflow item '{target}' was not found in '{item_type}'."),
                    json!({ "id": id, "type": item_type, "itemId": target }),
                ));
            };
            let mut list = existing.clone();
            let mut merged = require_object(&list[at], "existing item")?.clone();
            merged.extend(patch.clone());
            merged.insert("id".to_owned(), Value::from(target));
            list[at] = Value::Object(merged);
            Ok((
                with_items(current, item_type, list),
                EventKind::ItemUpdated,
                json!({ "type": item_type, "itemId": target }),
            ))
        });
        self.envelope("update-item", outcome)
    }

    /// Records a link.
    #[implements("FR-020-AC-1", "FR-026-AC-8")]
    pub fn link_items(&self, id: &str, link: &Value) -> Envelope {
        if self.coordinates.is_some() {
            let field = |name: &str| {
                link.get(name)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            return self.governed(
                id,
                Command::Link {
                    kind: field("kind"),
                    source: field("from"),
                    target: field("to"),
                },
            );
        }
        self.link(id, Some(link))
    }

    /// A host may name no link, which the TypeScript runner records as
    /// `null` with an empty payload.
    pub(crate) fn link(&self, id: &str, link: Option<&Value>) -> Envelope {
        let outcome = self.mutate(id, "links", |current| {
            let mut links = jsv::elements(current.get("links"), "links")?;
            links.push(link.cloned().unwrap_or(Value::Null));
            let payload = link.map_or_else(|| json!({}), |link| json!({ "link": link }));
            let next = with(current, "links", Value::Array(links));
            Ok((next, EventKind::ItemsLinked, payload))
        });
        self.envelope("link-items", outcome)
    }

    #[implements("FR-007-AC-1", "FR-007-AC-3")]
    pub(super) fn try_record_answers(
        &self,
        id: &str,
        interview_id: &str,
        answers: Option<&Value>,
        merge: bool,
    ) -> Result<Outcome> {
        let current = self.store.read(id, "skillPath")?;
        let workflow = self.resolve(&current)?;
        let def = &workflow.pinned.def;
        let declared = def.interviews.as_ref();
        let interview = declared
            .and_then(|all| all.get(interview_id))
            .ok_or_else(|| {
                CoreError::new(
                    ErrorCode::InterviewIdUnknown,
                    format!(
                        "Interview '{interview_id}' is not declared on workflow '{}'.",
                        def.name
                    ),
                    json!({ "id": id, "interviewId": interview_id }),
                )
            })?;
        let item_type = &interview.item_type;
        if def.is_system_owned(item_type) {
            return Err(system_owned(id, item_type));
        }
        let answers = &object_keys(answers)?;
        validate_answers(interview, answers)?;

        let list = items_of(&current, item_type)?;
        let list = jsv::array(Some(list.as_ref()), "items")?;
        let position = list.iter().position(|c| item_id(c) == Some(interview_id));
        let existing = position.and_then(|i| list[i].as_object());
        let answered_at = self.now()?;
        let mut item = match existing {
            Some(existing) if merge => existing.clone(),
            _ => Map::new(),
        };
        item.extend(answers.clone());
        item.insert("id".to_owned(), Value::from(interview_id));
        item.insert("interviewId".to_owned(), Value::from(interview_id));
        item.insert("answeredAt".to_owned(), Value::from(answered_at.as_str()));

        // The same answers again append nothing.
        let content = |map: &Map<String, Value>| {
            let mut entries: Vec<(String, String)> = map
                .iter()
                .filter(|(k, _)| *k != "answeredAt")
                .map(|(k, v)| (k.clone(), json::compact(v)))
                .collect();
            entries.sort_unstable();
            entries
        };
        if existing.is_some_and(|e| content(e) == content(&item)) {
            return Ok(Outcome::instance(current, Vec::new()));
        }

        let mut list = list.clone();
        match position {
            Some(at) => list[at] = Value::Object(item),
            None => list.push(Value::Object(item)),
        }
        let next = with_items(&current, item_type, list);
        let event = self.event(
            answered_at,
            EventKind::AnswersRecorded,
            json!({
                "interviewId": interview_id,
                "itemType": item_type,
                "itemId": interview_id,
                "merge": merge,
            }),
            last_hash(&current)?,
        )?;
        let events = vec![event];
        let saved = self.commit(&current, &events, next, "id")?;
        Ok(Outcome::instance(saved, events))
    }
}
