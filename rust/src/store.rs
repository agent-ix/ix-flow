//! One JSON file per run under a state directory, plus an index.

use std::fs;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;
use serde::Serialize;
use serde_json::{json, Map, Value};

use crate::error::{CoreError, ErrorCode, Result};
use crate::event::GENESIS_HASH;
use crate::instance::Instance;
use crate::json;
use crate::jsv;

/// Where runs live: the local files, or a host's own store.
pub trait Runs {
    /// Writes a new run; an existing id is refused.
    fn create(&self, instance: &Instance) -> Result<()>;
    /// Reads a run.
    fn get(&self, id: &str) -> Result<Instance>;
    /// Reads a run whose `key` is read next. A host's store may return no run,
    /// which fails here as reading `key` from it does.
    fn read(&self, id: &str, _key: &str) -> Result<Instance> {
        self.get(id)
    }
    /// Appends `events` and replaces the run's state with `next`, if the
    /// stored version is still `expected`.
    ///
    /// `id` and `expected` are the fields of the run as it was read, which may
    /// be absent or of any type.
    fn append_and_save(
        &self,
        id: Option<&Value>,
        events: &[Value],
        next: Instance,
        expected: Option<&Value>,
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
        id: Option<&Value>,
        events: &[Value],
        next: Instance,
        expected: Option<&Value>,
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
    CoreError::command_failed(format!("{}: {error}", path.display()))
}

fn make_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(|e| io_error(path, &e))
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

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn instance_path(&self, id: &str) -> PathBuf {
        self.root.join("instances").join(format!("{id}.json"))
    }

    /// Takes the writer lock. It is released when the file is dropped.
    #[implements("FR-021-AC-1", "FR-023-AC-8")]
    pub(crate) fn lock(&self) -> Result<fs::File> {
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
        let parsed = json::parse_stored(&text)
            .map_err(|e| CoreError::command_failed(format!("{}: {e}", path.display())))?;
        // A file holding `null`, `false`, `0` or `""` counts as no run.
        Ok(jsv::truthy(Some(&parsed)).then_some(Instance(parsed)))
    }

    /// Reads a run.
    #[implements("FR-012-AC-1", "FR-012-AC-4", "FR-026-AC-7")]
    pub fn get(&self, id: &str) -> Result<Instance> {
        crate::workflow::check_local(&self.root, id)?;
        self.maybe_get(id)?.ok_or_else(|| {
            CoreError::new(
                ErrorCode::InstanceNotFound,
                format!("Workflow instance '{id}' was not found."),
                json!({ "id": id }),
            )
        })
    }

    /// Writes a new run; an existing id is refused.
    #[implements("FR-021-AC-2", "FR-026-AC-7")]
    pub fn create(&self, instance: &Instance) -> Result<()> {
        let given = instance.get("id");
        let id = jsv::string(given);
        self.maybe_get(&id)?;
        let _lock = self.lock()?;
        crate::workflow::check_local(&self.root, &id)?;
        if let Some(existing) = self.maybe_get(&id)? {
            return Err(conflict(
                given,
                Some(&Value::from(0)),
                existing.get("stateVersion"),
            ));
        }
        write_json(&self.instance_path(&id), instance)?;
        self.write_index()
    }

    /// Appends `events` to the stored log and replaces the run's state with
    /// `next`, if the stored version is still `expected`. The file written is
    /// the one `id` names, so `id` is checked as a file name here too: it may
    /// come from inside a run file.
    #[implements("FR-021-AC-1", "FR-021-AC-3", "FR-023-AC-8")]
    pub fn append_and_save(
        &self,
        id: Option<&Value>,
        events: &[Value],
        next: Instance,
        expected: Option<&Value>,
    ) -> Result<()> {
        let name = jsv::string(id);
        self.maybe_get(&name)?;
        let _lock = self.lock()?;
        let current = self.get(&name).map_err(|mut e| {
            // The error reports the id as the run holds it, which need not be
            // a string.
            if e.code == ErrorCode::InstanceNotFound {
                match id {
                    Some(id) => e.details.insert("id".to_owned(), id.clone()),
                    None => e.details.shift_remove("id"),
                };
            }
            e
        })?;
        if !jsv::same(current.get("stateVersion"), expected) {
            return Err(conflict(id, expected, current.get("stateVersion")));
        }
        let mut log = jsv::elements(current.get("events"), "events")?;
        let version = jsv::plus_one(expected);
        // A version too large to advance cannot show that another writer got
        // in first, so the new events must also chain onto the stored log.
        if jsv::same(Some(&version), expected) {
            if let Some(prev) = events.first().and_then(|event| event.get("prevHash")) {
                let last = log
                    .last()
                    .and_then(|event| event.get("hash"))
                    .filter(|hash| !hash.is_null());
                if last.unwrap_or(&Value::from(GENESIS_HASH)) != prev {
                    return Err(conflict(id, expected, current.get("stateVersion")));
                }
            }
        }
        log.extend_from_slice(events);
        let mut run = jsv::spread(Some(&next.0));
        match id {
            Some(id) => {
                run.insert("id".to_owned(), id.clone());
            }
            None => {
                run.shift_remove("id");
            }
        }
        run.insert("events".to_owned(), Value::Array(log));
        run.insert("stateVersion".to_owned(), version);
        write_json(&self.instance_path(&name), &Value::Object(run))?;
        self.write_index()
    }

    /// The entries of the current index.
    fn listed(&self) -> Vec<Value> {
        let text = fs::read_to_string(self.root.join("index.json")).unwrap_or_default();
        let index = json::parse_stored(&text).unwrap_or_default();
        index["instances"].as_array().cloned().unwrap_or_default()
    }

    #[implements("FR-012-AC-1")]
    fn write_index(&self) -> Result<()> {
        let dir = self.root.join("instances");
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(io_error(&dir, &e)),
        };
        let mut names = Vec::new();
        for entry in entries {
            names.push(entry.map_err(|e| io_error(&dir, &e))?.file_name());
        }
        // Node lists a directory in byte order.
        names.sort_unstable();
        let listed = self.listed();
        let mut summaries = Vec::new();
        for name in names {
            let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".json")) else {
                continue;
            };
            // The index is derived: one unreadable run must not fail the
            // write that already happened. It keeps the entry it had.
            match self.maybe_get(id) {
                Ok(Some(instance)) => summaries.push(instance.summary()),
                Ok(None) => {}
                Err(_) => summaries.extend(
                    listed
                        .iter()
                        .find(|s| s.get("id").and_then(Value::as_str) == Some(id))
                        .cloned(),
                ),
            }
        }
        sort_by_id(&mut summaries)?;
        let mut index = Map::new();
        index.insert("instances".to_owned(), Value::Array(summaries));
        write_json(&self.root.join("index.json"), &Value::Object(index))
    }
}

/// `summaries.sort((a, b) => a.id.localeCompare(b.id))`. The sort hands the
/// comparison a later entry as `a`, so it fails when any but the first entry
/// has no string id, and the first such entry names the failure.
#[implements("FR-012-AC-1")]
fn sort_by_id(summaries: &mut [Value]) -> Result<()> {
    if let Some(entry) = summaries
        .iter()
        .skip(1)
        .find(|s| !s.get("id").is_some_and(Value::is_string))
    {
        jsv::read(entry.get("id"), "id")?;
        return Err(CoreError::command_failed(
            "a run file in the store has an id that is not a string",
        ));
    }
    let id = |s: &Value| jsv::string(s.get("id"));
    match collator() {
        Some(order) => summaries.sort_by(|a, b| order.compare(&id(a), &id(b))),
        None => summaries.sort_by_key(|s| id(s)),
    }
    Ok(())
}

fn conflict(id: Option<&Value>, expected: Option<&Value>, actual: Option<&Value>) -> CoreError {
    CoreError::new(
        ErrorCode::StateVersionMismatch,
        format!(
            "Workflow instance '{}' has version {}, expected {}.",
            jsv::string(id),
            jsv::string(actual),
            jsv::string(expected)
        ),
        jsv::object(&[
            ("id", id),
            ("expectedVersion", expected),
            ("actualVersion", actual),
        ]),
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
    replace(
        path,
        format!("{}\n", json::pretty(&value)).as_bytes(),
        false,
    )
}

#[implements("FR-026-AC-6")]
pub(crate) fn replace(path: &Path, bytes: &[u8], durable: bool) -> Result<()> {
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
        .and_then(|mut file| {
            file.write_all(bytes)?;
            if durable {
                file.sync_all()?
            }
            Ok(())
        })
        .map_err(|e| io_error(&tmp, &e))
        .and_then(|()| {
            fs::rename(&tmp, path).map_err(|e| {
                CoreError::command_failed(format!(
                    "rename '{}' -> '{}': {e}",
                    tmp.display(),
                    path.display()
                ))
            })
        });
    written.inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}
