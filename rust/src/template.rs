//! Artifact templates: variable substitution into files on phase entry.

use std::fs;
use std::path::{Component, Path, PathBuf};

use indexmap::IndexMap;
use ix_trace_rs::implements;
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::definition::ArtifactTemplate;
use crate::error::{CoreError, ErrorCode, Result};
use crate::event::sha256_hex;
use crate::json;

/// What a rendered artifact left behind.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactRecord {
    /// Template id in the definition.
    pub template_id: String,
    /// Absolute output path.
    pub path: String,
    /// When it was rendered.
    pub rendered_at: String,
    /// SHA-256 of the content.
    pub content_hash: String,
}

/// The values a template can name.
#[derive(Debug, Clone)]
pub struct Scope {
    /// `instance.id`, `instance.phase`, `instance.defName`.
    pub instance: Value,
    /// Items by type then id.
    pub items: Value,
    /// Instant of this render.
    pub now: String,
    /// One fresh id per render pass.
    pub uuid: String,
}

/// Where templates are read from and written to.
#[derive(Debug, Clone, Copy)]
pub struct Roots<'a> {
    /// The skill directory.
    pub skill: &'a Path,
    /// The project directory outputs stay inside.
    pub project: &'a Path,
}

/// Indexes items by type then id.
pub fn index_items(items: &IndexMap<String, Value>) -> Value {
    Value::Object(
        items
            .iter()
            .map(|(item_type, list)| {
                let by_id: Map<String, Value> = list
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|item| {
                        let id = item.get("id")?.as_str()?;
                        Some((id.to_owned(), item.clone()))
                    })
                    .collect();
                (item_type.clone(), Value::Object(by_id))
            })
            .collect(),
    )
}

/// Makes `path` absolute against `base` and folds `.` and `..` by text.
pub fn resolve(base: &Path, path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in base.join(path).components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other @ (Component::Prefix(_) | Component::RootDir | Component::Normal(_)) => {
                out.push(other);
            }
        }
    }
    out
}

fn relative(from: &Path, to: &Path) -> String {
    let from: Vec<_> = from.components().collect();
    let to: Vec<_> = to.components().collect();
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<String> = vec!["..".to_owned(); from.len() - shared];
    parts.extend(
        to.iter()
            .skip(shared)
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    parts.join("/")
}

fn lookup(value: &Value, segment: &str) -> Option<Value> {
    match value {
        Value::Object(map) => map.get(segment).cloned(),
        Value::Array(items) if segment == "length" => Some(Value::from(items.len())),
        Value::Array(items) => items.get(segment.parse::<usize>().ok()?).cloned(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => None,
    }
}

/// Substitutes `${...}` references. The message of an error is the
/// reference's failure; nothing is executed.
#[implements("FR-010-AC-2")]
pub fn substitute(text: &str, scope: &Scope) -> std::result::Result<String, String> {
    let pattern = Regex::new(r"\$\{([A-Za-z_][A-Za-z0-9_.]*)\}").map_err(|e| e.to_string())?;
    let mut failure = None;
    let out = pattern.replace_all(text, |found: &Captures<'_>| {
        let reference = &found[1];
        value_of(reference, scope).unwrap_or_else(|e| {
            failure.get_or_insert(e);
            String::new()
        })
    });
    match failure {
        Some(e) => Err(e),
        None => Ok(out.into_owned()),
    }
}

fn value_of(reference: &str, scope: &Scope) -> std::result::Result<String, String> {
    let unresolved = || format!("template_variable_unresolved: {reference}");
    let mut segments = reference.split('.');
    let root = segments.next().unwrap_or_default();
    let rest: Vec<&str> = segments.collect();
    let start = match root {
        "now" | "uuid" if !rest.is_empty() => return Err(unresolved()),
        "now" => return Ok(scope.now.clone()),
        "uuid" => return Ok(scope.uuid.clone()),
        "instance" => &scope.instance,
        "items" => &scope.items,
        // Declared roots with nothing bound to them.
        "item" | "project" => return Err(unresolved()),
        _ => return Err(format!("template_variable_scope_violation: {reference}")),
    };
    if rest.is_empty() {
        return Err(unresolved());
    }
    let mut cursor = start.clone();
    for segment in rest {
        cursor = lookup(&cursor, segment).ok_or_else(unresolved)?;
    }
    match cursor {
        Value::String(s) => Ok(s),
        Value::Bool(b) => Ok(b.to_string()),
        Value::Number(n) => Ok(json::number(&n)),
        Value::Null | Value::Array(_) | Value::Object(_) => Err(unresolved()),
    }
}

fn rewrite_asset_paths(
    body: &str,
    source_dir: &Path,
    target_dir: &Path,
) -> std::result::Result<String, String> {
    if source_dir == target_dir {
        return Ok(body.to_owned());
    }
    let pattern = Regex::new(r"(!?\[[^\]]*\]\()(\.\.?/[^)\s]+)(\))").map_err(|e| e.to_string())?;
    Ok(pattern
        .replace_all(body, |found: &Captures<'_>| {
            let asset = resolve(source_dir, Path::new(&found[2]));
            let mut rewritten = relative(target_dir, &asset);
            if !rewritten.starts_with(['.', '/']) {
                rewritten.insert_str(0, "./");
            }
            format!("{}{rewritten}{}", &found[1], &found[3])
        })
        .into_owned())
}

/// Whether `path`, following the links that exist, stays under `root`.
fn really_within(root: &Path, path: &Path) -> bool {
    let real = |p: &Path| {
        let mut existing = p;
        loop {
            // A dangling link must not be written through.
            if existing.symlink_metadata().is_ok() {
                return fs::canonicalize(existing)
                    .ok()
                    .map(|r| (r, existing.to_owned()));
            }
            existing = existing.parent()?;
        }
    };
    match (real(root), real(path)) {
        (Some((real_root, root_base)), Some((real_path, path_base))) => {
            // The part of the root that does not exist yet cannot be a link.
            let root_full = real_root.join(root.strip_prefix(root_base).unwrap_or(Path::new("")));
            let path_full = real_path.join(path.strip_prefix(path_base).unwrap_or(Path::new("")));
            path_full.starts_with(root_full)
        }
        _ => false,
    }
}

fn template_error(code: ErrorCode, message: String, details: Value) -> CoreError {
    CoreError::new(code, message, details)
}

/// Renders one template, leaving an unchanged output alone.
#[implements("FR-010-AC-1", "FR-010-AC-3", "FR-010-AC-4")]
pub fn render(
    template_id: &str,
    template: &ArtifactTemplate,
    roots: Roots<'_>,
    scope: &Scope,
    prior: Option<&ArtifactRecord>,
) -> Result<ArtifactRecord> {
    let render_failed = |cause: String| {
        template_error(
            ErrorCode::TemplateRenderFailed,
            format!("template_render_failed: {cause}"),
            json!({ "templateId": template_id, "cause": cause }),
        )
    };
    let variant = template
        .variant
        .as_deref()
        .map(|v| substitute(v, scope))
        .transpose()
        .map_err(render_failed)?
        .filter(|v| !v.is_empty());
    let source = match variant {
        Some(directory) => {
            let name = template.source.rsplit('/').next().unwrap_or_default();
            format!("{directory}/{name}")
        }
        None => substitute(&template.source, scope).map_err(render_failed)?,
    };
    let target = substitute(&template.target, scope).map_err(render_failed)?;
    let invalid = |message: &str, field: &str, value: &str| {
        let mut details = json!({ "templateId": template_id });
        details[field] = Value::from(value);
        template_error(
            ErrorCode::TemplatePathInvalid,
            format!("template_path_invalid: {message}"),
            details,
        )
    };
    let plain = |p: &str| !Path::new(p).is_absolute() && !p.contains("..");
    if !plain(&source) {
        return Err(invalid(
            "source must be relative without traversal",
            "source",
            &source,
        ));
    }
    if !plain(&target) {
        return Err(invalid(
            "target must be relative without traversal",
            "target",
            &target,
        ));
    }
    let source_path = resolve(roots.skill, Path::new(&source));
    let target_path = resolve(roots.project, Path::new(&target));
    for (root, path) in [(roots.skill, &source_path), (roots.project, &target_path)] {
        if !path.starts_with(root)
            || (path.exists() || root == roots.project) && !really_within(root, path)
        {
            return Err(invalid(
                "resolved path escapes its root",
                "path",
                &path.to_string_lossy(),
            ));
        }
    }
    let raw = fs::read(&source_path).map_err(|e| {
        template_error(
            ErrorCode::TemplateSourceMissing,
            format!("template_source_missing: {}", source_path.display()),
            json!({
                "templateId": template_id,
                "source": source_path.to_string_lossy(),
                "cause": e.to_string(),
            }),
        )
    })?;
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let parent = |p: &Path| p.parent().map(Path::to_owned).unwrap_or_default();
    let body = substitute(&raw, scope)
        .and_then(|body| rewrite_asset_paths(&body, &parent(&source_path), &parent(&target_path)))
        .map_err(render_failed)?;
    let body = json::reveal(&body).into_owned();
    let content_hash = sha256_hex(body.as_bytes());
    let path = target_path.to_string_lossy().into_owned();
    if let Some(prior) = prior {
        if prior.path == path && prior.content_hash == content_hash {
            return Ok(prior.clone());
        }
    }
    fs::create_dir_all(parent(&target_path))
        .and_then(|()| fs::write(&target_path, &body))
        .map_err(|e| {
            template_error(
                ErrorCode::TemplateWriteFailed,
                format!("template_write_failed: {path}"),
                json!({ "templateId": template_id, "target": path, "cause": e.to_string() }),
            )
        })?;
    Ok(ArtifactRecord {
        template_id: template_id.to_owned(),
        path,
        rendered_at: scope.now.clone(),
        content_hash,
    })
}
