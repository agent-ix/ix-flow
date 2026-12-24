//! One JSON file per run under a state directory, plus an index.

use std::fs;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;
use serde::Serialize;
use serde_json::json;

use crate::error::{node_message, CoreError, ErrorCode, Result};
use crate::event::Event;
use crate::instance::{Instance, Summary};
use crate::js::explain;
use crate::json;
use crate::shapes;

/// Where runs live: the local files, or a host's own store.
pub trait Runs {
    /// Writes a new run; an existing id is refused.
    fn create(&self, instance: &Instance) -> Result<()>;
    /// Reads a run.
    fn get(&self, id: &str) -> Result<Instance>;
    /// Appends `events` and replaces the run's state with `next`, if the
    /// stored version is still `expected`.
    fn append_and_save(
        &self,
        id: &str,
        events: &[Event],
        next: Instance,
        expected: u64,
    ) -> Result<()>;
}

impl Runs for Store {
    fn create(&self, instance: &Instance) -> Result<()> {
        Store::create(self, instance)
    }

    fn get(&self, id: &str) -> Result<Instance> {
        Store::get(self, id)
    }

    fn append_and_save(
        &self,
        id: &str,
        events: &[Event],
        next: Instance,
        expected: u64,
    ) -> Result<()> {
        Store::append_and_save(self, id, events, next, expected)
    }
}

/// The order `String.prototype.localeCompare` gives in the TypeScript runner,
/// for the locale of the environment.
fn collator() -> Option<icu_collator::CollatorBorrowed<'static>> {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default();
    let tag = locale
        .split(['.', '@'])
        .next()
        .unwrap_or_default()
        .replace('_', "-");
    let preferences = icu_locale_core::Locale::try_from_str(&tag)
        .map(|locale| (&locale).into())
        .unwrap_or_default();
    icu_collator::Collator::try_new(preferences, Default::default()).ok()
}

/// The local run store.
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

fn io_error(path: &Path, error: &std::io::Error) -> CoreError {
    CoreError::command_failed(node_message(error, "open", path))
}

fn make_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(|e| CoreError::command_failed(node_message(&e, "mkdir", path)))
}

/// Refuses a run id that would name a file outside `instances/`.
#[implements("FR-023-AC-5")]
pub fn check_id(id: &str) -> Result<()> {
    if id.is_empty() || id == "." || id == ".." || id.contains(['/', '\\', '\0']) {
        return Err(CoreError::new(
            ErrorCode::InstanceIdInvalid,
            format!("Workflow instance id '{id}' is not a valid file name."),
            json!({ "id": id }),
        ));
    }
    Ok(())
}

impl Store {
    /// A store rooted at `root`.
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn instance_path(&self, id: &str) -> PathBuf {
        self.root.join("instances").join(format!("{id}.json"))
    }

    /// Takes the writer lock. It is released when the file is dropped.
    #[implements("FR-021-AC-1", "FR-023-AC-8")]
    fn lock(&self) -> Result<fs::File> {
        make_dir(&self.root)?;
        let path = self.root.join(".lock");
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|e| io_error(&path, &e))?;
        file.lock().map_err(|e| io_error(&path, &e))?;
        Ok(file)
    }

    fn maybe_get(&self, id: &str) -> Result<Option<Instance>> {
        check_id(id)?;
        let path = self.instance_path(id);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io_error(&path, &e)),
        };
        let mut parsed = json::parse_stored(&text).map_err(|e| {
            CoreError::command_failed(
                explain("json", &text).unwrap_or_else(|| format!("{}: {e}", path.display())),
            )
        })?;
        let instance: Instance = shapes::read_run(&mut parsed)
            .and_then(|()| json::typed(parsed))
            .map_err(|e| CoreError::command_failed(format!("{}: {e}", path.display())))?;
        Ok(Some(instance))
    }

    /// Reads a run.
    #[implements("FR-012-AC-1", "FR-012-AC-4")]
    pub fn get(&self, id: &str) -> Result<Instance> {
        self.maybe_get(id)?.ok_or_else(|| {
            CoreError::new(
                ErrorCode::InstanceNotFound,
                format!("Workflow instance '{id}' was not found."),
                json!({ "id": id }),
            )
        })
    }

    /// Writes a new run; an existing id is refused.
    #[implements("FR-021-AC-2")]
    pub fn create(&self, instance: &Instance) -> Result<()> {
        self.maybe_get(&instance.id)?;
        let _lock = self.lock()?;
        if let Some(existing) = self.maybe_get(&instance.id)? {
            if shapes::is_array(&existing.extra) {
                return Err(CoreError::new(
                    ErrorCode::StateVersionMismatch,
                    format!(
                        "Workflow instance '{}' has version undefined, expected 0.",
                        instance.id
                    ),
                    json!({ "id": instance.id, "expectedVersion": 0 }),
                ));
            }
            return Err(conflict(&instance.id, 0, existing.state_version));
        }
        write_json(&self.instance_path(&instance.id), instance)?;
        self.write_index()
    }

    /// Appends `events` to the stored log and replaces the run's state with
    /// `next`, if the stored version is still `expected`. The file written is
    /// the one `id` names, so `id` is checked as a file name here too: it may
    /// come from inside a run file.
    #[implements("FR-021-AC-1", "FR-021-AC-3", "FR-023-AC-8")]
    pub fn append_and_save(
        &self,
        id: &str,
        events: &[Event],
        mut next: Instance,
        expected: u64,
    ) -> Result<()> {
        self.maybe_get(id)?;
        let _lock = self.lock()?;
        let current = self.get(id)?;
        if current.state_version != expected {
            return Err(conflict(id, expected, current.state_version));
        }
        next.id = id.to_owned();
        next.events = current.events;
        next.events.extend_from_slice(events);
        next.state_version = expected + 1;
        write_json(&self.instance_path(id), &next)?;
        self.write_index()
    }

    /// The entries of the current index; those that do not read are dropped.
    fn listed(&self) -> Vec<Summary> {
        let text = fs::read_to_string(self.root.join("index.json")).unwrap_or_default();
        let index = json::parse_stored(&text).unwrap_or_default();
        index["instances"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| json::typed(entry.clone()).ok())
            .collect()
    }

    #[implements("FR-012-AC-1")]
    fn write_index(&self) -> Result<()> {
        let dir = self.root.join("instances");
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(io_error(&dir, &e)),
        };
        let listed = self.listed();
        let mut summaries = Vec::new();
        for entry in entries {
            let name = entry.map_err(|e| io_error(&dir, &e))?.file_name();
            let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".json")) else {
                continue;
            };
            // The index is derived: one unreadable run must not fail the
            // write that already happened. It keeps the entry it had.
            match self.maybe_get(id) {
                // An array holds no summary.
                Ok(Some(instance)) if shapes::is_array(&instance.extra) => {}
                Ok(Some(instance)) => summaries.push(instance.summary()),
                Ok(None) => {}
                Err(_) => summaries.extend(listed.iter().find(|s| s.id == id).cloned()),
            }
        }
        match collator() {
            Some(order) => summaries.sort_by(|a, b| order.compare(&a.id, &b.id)),
            None => summaries.sort_by(|a, b| a.id.cmp(&b.id)),
        }
        write_json(
            &self.root.join("index.json"),
            &json!({ "instances": summaries }),
        )
    }
}

fn conflict(id: &str, expected: u64, actual: u64) -> CoreError {
    CoreError::new(
        ErrorCode::StateVersionMismatch,
        format!("Workflow instance '{id}' has version {actual}, expected {expected}."),
        json!({ "id": id, "expectedVersion": expected, "actualVersion": actual }),
    )
}

/// Writes through a temporary file renamed into place, mode `0600`.
#[implements("FR-012-AC-3")]
fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let value = serde_json::to_value(value)
        .map_err(|e| CoreError::command_failed(format!("{}: {e}", path.display())))?;
    if let Some(parent) = path.parent() {
        make_dir(parent)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(
        ".tmp.{}.{}",
        std::process::id(),
        uuid::Uuid::new_v4().simple()
    ));
    let tmp = PathBuf::from(tmp);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    // Node names the temporary file when the write fails, and both names when
    // the rename does.
    let written = options
        .open(&tmp)
        .and_then(|mut file| file.write_all(format!("{}\n", json::pretty(&value)).as_bytes()))
        .map_err(|e| io_error(&tmp, &e))
        .and_then(|()| {
            fs::rename(&tmp, path).map_err(|e| {
                let from = node_message(&e, "rename", &tmp);
                CoreError::command_failed(format!("{from} -> '{}'", path.display()))
            })
        });
    written.inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}
