//! The on-disk skill: `SKILL.md` plus `workflows/<name>/def.yaml`.

use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use ix_trace_rs::implements;
use serde_json::{json, Map, Number, Value};

use crate::definition::{parse_definition, Pinned};
use crate::error::{CoreError, ErrorCode, Result};
use crate::json::{self, MAX_DEPTH};
use crate::provider::{read_declaration, Provider};

/// A loaded workflow.
#[derive(Debug, Clone)]
pub struct Workflow {
    /// The pinned definition.
    pub pinned: Pinned,
    /// The skill's external invariant provider.
    pub provider: Option<Provider>,
}

fn path_error(code: ErrorCode, message: impl Into<String>, path: &Path) -> CoreError {
    CoreError::new(code, message, json!({ "path": path.to_string_lossy() }))
}

fn format_error(message: impl Into<String>, path: &Path) -> CoreError {
    path_error(ErrorCode::SkillFormatInvalid, message, path)
}

/// Converts YAML to the JSON the TypeScript runner would have hashed.
fn to_json(value: serde_yaml_ng::Value, depth: usize) -> std::result::Result<Value, String> {
    use serde_yaml_ng::Value as Yaml;
    if depth > MAX_DEPTH {
        return Err("nested too deeply".to_owned());
    }
    Ok(match value {
        Yaml::Null => Value::Null,
        Yaml::Bool(b) => Value::Bool(b),
        Yaml::String(s) => Value::String(s),
        Yaml::Number(n) => {
            let number = if let Some(i) = n.as_i64() {
                Some(Number::from(i))
            } else if let Some(u) = n.as_u64() {
                Some(Number::from(u))
            } else {
                n.as_f64().and_then(Number::from_f64)
            };
            Value::Number(number.ok_or("number is not finite")?)
        }
        Yaml::Sequence(items) => Value::Array(
            items
                .into_iter()
                .map(|item| to_json(item, depth + 1))
                .collect::<std::result::Result<_, _>>()?,
        ),
        Yaml::Mapping(mapping) => {
            let mut map = Map::new();
            for (key, item) in mapping {
                let key = match to_json(key, depth + 1)? {
                    Value::String(s) => s,
                    Value::Number(n) => json::number(&n),
                    other @ (Value::Null | Value::Bool(_)) => json::compact(&other),
                    Value::Array(_) | Value::Object(_) => {
                        return Err("mapping keys must be scalars".to_owned())
                    }
                };
                if key == "__proto__" {
                    return Err("the key '__proto__' is not allowed".to_owned());
                }
                if map.insert(key, to_json(item, depth + 1)?).is_some() {
                    return Err("duplicate mapping key".to_owned());
                }
            }
            Value::Object(map)
        }
        Yaml::Tagged(_) => return Err("YAML tags are not supported".to_owned()),
    })
}

fn yaml(text: &str) -> std::result::Result<Value, String> {
    let parsed: serde_yaml_ng::Value = serde_yaml_ng::from_str(text).map_err(|e| e.to_string())?;
    to_json(parsed, 0)
}

/// The text between a first line `---` and the next line `---`.
fn frontmatter_text(document: &str) -> Option<&str> {
    let rest = document
        .strip_prefix("---\n")
        .or_else(|| document.strip_prefix("---\r\n"))?;
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            return rest.get(..offset);
        }
        offset += line.len();
    }
    None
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

/// Refuses invariant scripts no native program can load.
#[implements("FR-016-AC-7", "FR-022-AC-3", "FR-023-AC-6")]
fn check_scripts(root: &Path, has_provider: bool) -> Result<()> {
    let scripts = root.join("scripts");
    if !scripts.is_dir() {
        return Ok(());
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
        return Ok(());
    }
    if has_provider {
        return Err(path_error(
            ErrorCode::SkillInvariantProviderConflict,
            "Skill declares both scripts/invariants.js and an external invariant provider.",
            &module,
        ));
    }
    Err(CoreError::new(
        ErrorCode::SkillScriptUnsupported,
        "This runner cannot load scripts/invariants.js. Declare an external invariant provider (metadata.ix-flow-invariant-provider).",
        json!({ "files": ["invariants.js"], "path": scripts.to_string_lossy() }),
    ))
}

/// Loads every workflow of the skill at `root`, an absolute path.
#[implements("FR-016-AC-1", "FR-016-AC-2", "FR-016-AC-3", "FR-016-AC-4")]
pub fn load_skill(root: &Path) -> Result<Vec<Workflow>> {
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
        Some(text) => yaml(text).map_err(|e| {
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
    let provider = read_declaration(metadata, root, &skill_md)?;
    check_scripts(root, provider.is_some())?;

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
    let mut names = HashSet::new();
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
        let text = fs::read_to_string(&real).map_err(|e| parse_error(e.to_string()))?;
        let pinned = yaml(&text).map_err(parse_error).and_then(|raw| {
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
        if !names.insert(pinned.def.name.clone()) {
            return Err(format_error(
                format!("Skill declares workflow '{}' twice", pinned.def.name),
                &path,
            ));
        }
        workflows.push(Workflow {
            pinned,
            provider: provider.clone(),
        });
    }
    Ok(workflows)
}
