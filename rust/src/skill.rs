//! The on-disk skill: `SKILL.md` plus `workflows/<name>/def.yaml`.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use ix_trace_rs::implements;
use serde_json::{json, Value};

use crate::definition::{parse_definition, Pinned};
use crate::error::{CoreError, ErrorCode, Result};
use crate::js::{NodeHost, Peer};
use crate::provider::{read_declaration, Provider};
use crate::yaml;

/// A loaded workflow.
#[derive(Debug, Clone)]
pub struct Workflow {
    /// The pinned definition.
    pub pinned: Pinned,
    /// The skill's external invariant provider.
    pub provider: Option<Provider>,
    /// JavaScript conditions of the skill or plugin.
    pub(crate) script: Option<Script>,
    /// A host's batch provider.
    pub(crate) batch: Option<Batch>,
}

/// Conditions that live in a JavaScript module.
#[derive(Clone)]
pub(crate) struct Script {
    pub(crate) peer: Rc<dyn Peer>,
    pub(crate) module: u64,
    pub(crate) names: Vec<String>,
}

/// A batch provider object held by a JavaScript host.
#[derive(Clone)]
pub(crate) struct Batch {
    pub(crate) peer: Rc<dyn Peer>,
    pub(crate) provider: u64,
}

impl std::fmt::Debug for Script {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Script")
            .field("names", &self.names)
            .finish()
    }
}

impl std::fmt::Debug for Batch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Batch")
            .field("provider", &self.provider)
            .finish()
    }
}

fn path_error(code: ErrorCode, message: impl Into<String>, path: &Path) -> CoreError {
    CoreError::new(code, message, json!({ "path": path.to_string_lossy() }))
}

fn format_error(message: impl Into<String>, path: &Path) -> CoreError {
    path_error(ErrorCode::SkillFormatInvalid, message, path)
}

/// The text between a leading `---` and the next line that starts with it.
fn frontmatter_text(document: &str) -> Option<&str> {
    let rest = document.strip_prefix("---")?;
    let end = rest.find("\n---")?;
    let text = rest.get(..=end)?;
    Some(
        text.strip_prefix("\r\n")
            .or_else(|| text.strip_prefix('\n'))
            .unwrap_or(text),
    )
}

#[implements("FR-016-AC-5")]
fn declaration<'a>(
    container: Option<&'a Value>,
    key: &str,
    name: &str,
    skill_md: &Path,
) -> Result<Option<&'a str>> {
    match container.and_then(|c| c.get(key)) {
        None => Ok(None),
        Some(Value::String(s)) if !s.is_empty() => Ok(Some(s)),
        Some(_) => Err(format_error(
            format!("SKILL.md frontmatter declaration '{name}' must be a non-empty string"),
            skill_md,
        )),
    }
}

#[implements("FR-016-AC-6")]
fn workflow_directory(root: &Path, relative: &str, skill_md: &Path) -> Result<PathBuf> {
    let confined = || {
        CoreError::new(
            ErrorCode::SkillFormatInvalid,
            "SKILL.md workflow directory must be a relative path contained within the skill",
            json!({ "path": skill_md.to_string_lossy(), "workflowsRel": relative }),
        )
    };
    let path = Path::new(relative);
    if path.is_absolute()
        || relative.starts_with(['/', '\\'])
        || relative.split(['/', '\\']).any(|s| s == "..")
        || path.components().any(|c| matches!(c, Component::Prefix(_)))
    {
        return Err(confined());
    }
    let directory = root.join(path);
    if !directory.is_dir() {
        return Err(format_error(
            format!("Workflows directory not found at {}", directory.display()),
            &directory,
        ));
    }
    let real =
        fs::canonicalize(&directory).map_err(|e| CoreError::command_failed(e.to_string()))?;
    let real_root = fs::canonicalize(root).map_err(|e| CoreError::command_failed(e.to_string()))?;
    if !real.starts_with(&real_root) {
        return Err(confined());
    }
    Ok(real)
}

fn entry_names(directory: &Path) -> Result<Vec<String>> {
    let failed =
        |e: std::io::Error| CoreError::command_failed(format!("{}: {e}", directory.display()));
    let mut names = Vec::new();
    for entry in fs::read_dir(directory).map_err(failed)? {
        names.push(
            entry
                .map_err(failed)?
                .file_name()
                .to_string_lossy()
                .into_owned(),
        );
    }
    names.sort_unstable();
    Ok(names)
}

/// Loads `scripts/invariants.js` when it is the skill's condition provider.
#[implements("FR-015-AC-2", "FR-016-AC-7", "FR-022-AC-3", "FR-023-AC-6")]
fn load_scripts(root: &Path, has_provider: bool, js: &Rc<dyn Peer>) -> Result<Option<Script>> {
    let scripts = root.join("scripts");
    if !scripts.is_dir() {
        return Ok(None);
    }
    let files: Vec<String> = entry_names(&scripts)?
        .into_iter()
        .filter(|name| {
            name.strip_prefix("invariants.")
                .is_some_and(|ext| !ext.is_empty() && !ext.contains('.'))
        })
        .collect();
    let other: Vec<&String> = files.iter().filter(|f| *f != "invariants.js").collect();
    if !other.is_empty() && !has_provider {
        let names = other
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(CoreError::new(
            ErrorCode::SkillScriptUnsupported,
            format!(
                "Skill 'scripts/' contains unsupported invariant files: {names}. Declare an external invariant provider."
            ),
            json!({ "files": other, "path": scripts.to_string_lossy() }),
        ));
    }
    let module = scripts.join("invariants.js");
    if !module.exists() {
        return Ok(None);
    }
    if has_provider {
        return Err(path_error(
            ErrorCode::SkillInvariantProviderConflict,
            "Skill declares both scripts/invariants.js and an external invariant provider.",
            &module,
        ));
    }
    let path = module.to_string_lossy().into_owned();
    let loaded = js
        .call("load", json!({ "path": path }))
        .map_err(|e| match e.code {
            ErrorCode::CommandFailed => path_error(
                ErrorCode::SkillScriptLoadFailed,
                format!("Failed to load {path}: {}", e.message),
                &module,
            ),
            _ => e,
        })?;
    let names = loaded["names"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| n.as_str().map(str::to_owned))
        .collect();
    Ok(Some(Script {
        peer: Rc::clone(js),
        module: loaded["module"].as_u64().unwrap_or_default(),
        names,
    }))
}

/// Loads every workflow of the skill at `root`, an absolute path.
#[implements("FR-016-AC-1", "FR-016-AC-2", "FR-016-AC-3", "FR-016-AC-4")]
pub fn load_skill(root: &Path) -> Result<Vec<Workflow>> {
    let js: Rc<dyn Peer> = Rc::new(NodeHost::default());
    load_skill_with(root, &js)
}

/// [`load_skill`], asking `js` for the skill's JavaScript conditions.
pub(crate) fn load_skill_with(root: &Path, js: &Rc<dyn Peer>) -> Result<Vec<Workflow>> {
    load_selected(root, js, None, false, None)
}

#[implements("FR-026-AC-7")]
pub(crate) fn load_selected(
    root: &Path,
    js: &Rc<dyn Peer>,
    selected: Option<&str>,
    data_only: bool,
    expected_hash: Option<&str>,
) -> Result<Vec<Workflow>> {
    if !root.is_dir() {
        return Err(path_error(
            ErrorCode::SkillNotFound,
            format!("Skill directory not found: {}", root.display()),
            root,
        ));
    }
    let skill_md = root.join("SKILL.md");
    let document = fs::read_to_string(&skill_md).map_err(|_| {
        format_error(
            format!("Skill is missing SKILL.md at {}", skill_md.display()),
            root,
        )
    })?;
    let frontmatter = match frontmatter_text(&document) {
        None => Value::Null,
        Some(text) => yaml::parse(text).map_err(|e| {
            format_error(
                format!(
                    "SKILL.md frontmatter is not valid YAML at {}: {e}",
                    skill_md.display()
                ),
                &skill_md,
            )
        })?,
    };
    let metadata = frontmatter.get("metadata");
    let standard = declaration(
        metadata,
        "ix-flow-workflows",
        "metadata.ix-flow-workflows",
        &skill_md,
    )?;
    let legacy = declaration(
        frontmatter.get("contributes"),
        "workflows",
        "contributes.workflows",
        &skill_md,
    )?;
    if matches!((standard, legacy), (Some(a), Some(b)) if a != b) {
        return Err(format_error(
            "SKILL.md frontmatter declarations 'metadata.ix-flow-workflows' and legacy 'contributes.workflows' must match",
            &skill_md,
        ));
    }
    let relative = standard.or(legacy).ok_or_else(|| {
        format_error(
            "SKILL.md frontmatter must declare 'metadata.ix-flow-workflows: <relative-dir>' or legacy 'contributes.workflows: <relative-dir>'",
            &skill_md,
        )
    })?;
    let directory = workflow_directory(root, relative, &skill_md)?;

    let escapes = |path: &Path| {
        format_error(
            "Workflow entries and definitions must resolve within the declared workflows directory",
            path,
        )
    };
    let mut workflow_dirs = Vec::new();
    for name in entry_names(&directory)? {
        let entry = directory.join(name);
        // Dangling links and files are skipped.
        if !entry.is_dir() {
            continue;
        }
        let real = fs::canonicalize(&entry).map_err(|_| escapes(&entry))?;
        if !real.starts_with(&directory) {
            return Err(escapes(&entry));
        }
        workflow_dirs.push(real);
    }

    let mut workflows = Vec::new();
    for workflow_dir in workflow_dirs {
        let path = workflow_dir.join("def.yaml");
        if !path.exists() {
            continue;
        }
        let real = fs::canonicalize(&path).map_err(|_| escapes(&path))?;
        if !real.starts_with(&directory) {
            return Err(escapes(&path));
        }
        let parse_error = |e: String| {
            path_error(
                ErrorCode::DefinitionYamlParseFailed,
                format!("Failed to parse YAML at {}: {e}", path.display()),
                &path,
            )
        };
        let text = fs::read_to_string(&real)
            .map_err(|e| CoreError::command_failed(format!("{}: {e}", path.display())))?;
        let parsed = yaml::parse(&text).map_err(parse_error);
        let pinned = parsed.and_then(|raw| {
            parse_definition(raw).map_err(|e| {
                path_error(
                    ErrorCode::DefinitionSchemaInvalid,
                    format!(
                        "Workflow definition at {} did not match WorkflowDef schema: {e}",
                        path.display()
                    ),
                    &path,
                )
            })
        })?;
        workflows.push(Workflow {
            pinned,
            provider: None,
            script: None,
            batch: None,
        });
    }
    if !data_only
        && expected_hash.is_none_or(|hash| {
            workflows.iter().any(|w| {
                Some(w.pinned.def.name.as_str()) == selected && w.pinned.content_hash == hash
            })
        })
        && !workflows.iter().any(|w| {
            w.pinned.def.governance.is_some() && selected.is_none_or(|n| n == w.pinned.def.name)
        })
    {
        let provider = read_declaration(metadata, root, &skill_md)?;
        let script = load_scripts(root, provider.is_some(), js)?;
        for workflow in &mut workflows {
            if workflow.pinned.def.governance.is_none() {
                workflow.provider = provider.clone();
                workflow.script = script.clone();
            }
        }
    }
    Ok(workflows)
}
