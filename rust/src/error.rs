//! Stable error codes and the error every runner operation returns.

use serde_json::{Map, Value};

macro_rules! error_codes {
    ($($variant:ident => $text:literal),+ $(,)?) => {
        /// A stable failure code, as it appears in a result envelope.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum ErrorCode {
            $(#[doc = $text] $variant),+
        }

        impl ErrorCode {
            /// The code a wire spelling names.
            pub fn parse(text: &str) -> Option<Self> {
                match text {
                    $($text => Some(Self::$variant),)+
                    _ => None,
                }
            }

            /// The wire spelling.
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }
        }
    };
}

error_codes! {
    CommandFailed => "workflow_command_failed",
    DefinitionHashMismatch => "definition_hash_mismatch",
    DefinitionNotFound => "definition_not_found",
    DefinitionSchemaInvalid => "definition_schema_invalid",
    DefinitionYamlParseFailed => "definition_yaml_parse_failed",
    GateOverrideUnknownTransition => "gate_override_unknown_transition",
    GateTokenInvalid => "gate_token_invalid",
    InstanceIdInvalid => "instance_id_invalid",
    InstanceNotFound => "instance_not_found",
    InterviewAnswerEnumInvalid => "interview_answer_enum_invalid",
    InterviewAnswerMinItems => "interview_answer_min_items",
    InterviewAnswerTypeInvalid => "interview_answer_type_invalid",
    InterviewAnswerUnknownKey => "interview_answer_unknown_key",
    InterviewIdUnknown => "interview_id_unknown",
    InvariantProviderConflict => "invariant_provider_conflict",
    InvariantProviderCrashed => "invariant_provider_crashed",
    InvariantProviderExitNonzero => "invariant_provider_exit_nonzero",
    InvariantProviderOutputMalformed => "invariant_provider_output_malformed",
    InvariantProviderOutputOversized => "invariant_provider_output_oversized",
    InvariantProviderProtocolMismatch => "invariant_provider_protocol_mismatch",
    InvariantProviderSpawnFailed => "invariant_provider_spawn_failed",
    InvariantProviderTimeout => "invariant_provider_timeout",
    InvariantProviderUnknownInvariant => "invariant_provider_unknown_invariant",
    ItemAlreadyExists => "item_already_exists",
    ItemIdRequired => "item_id_required",
    ItemNotFound => "item_not_found",
    ItemSystemOwned => "item_system_owned",
    ItemTypeNotSystemOwned => "item_type_not_system_owned",
    JsonObjectRequired => "json_object_required",
    RecipeNotFound => "recipe_not_found",
    SkillFormatInvalid => "skill_format_invalid",
    SkillInvariantProviderConflict => "skill_invariant_provider_conflict",
    SkillNotFound => "skill_not_found",
    SkillScriptInvalidShape => "skill_script_invalid_shape",
    SkillScriptLoadFailed => "skill_script_load_failed",
    SkillScriptUnsupported => "skill_script_unsupported",
    StateVersionMismatch => "state_version_mismatch",
    SystemOwnedItemHostRequired => "system_owned_item_host_required",
    TemplatePathInvalid => "template_path_invalid",
    TemplateRenderFailed => "template_render_failed",
    TemplateSourceMissing => "template_source_missing",
    TemplateWriteFailed => "template_write_failed",
    TransitionInvariantFailed => "transition_invariant_failed",
    TransitionInvariantUnregistered => "transition_invariant_unregistered",
    TransitionNotFound => "transition_not_found",
    WorkflowAmbiguous => "workflow_ambiguous",
    WorkflowNameConflict => "workflow_name_conflict",
}

/// A failed workflow operation: a code, a message and structured details.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct CoreError {
    /// Stable code a caller branches on.
    pub code: ErrorCode,
    /// Human-readable text.
    pub message: String,
    /// Structured facts about the failure.
    pub details: Map<String, Value>,
}

/// Result of a workflow operation.
pub type Result<T> = std::result::Result<T, CoreError>;

impl CoreError {
    /// Builds an error. `details` must be a JSON object; anything else is
    /// dropped.
    pub fn new(code: ErrorCode, message: impl Into<String>, details: Value) -> Self {
        Self {
            code,
            message: message.into(),
            details: match details {
                Value::Object(map) => map,
                _ => Map::new(),
            },
        }
    }

    /// A failure with no code of its own (file system, stored data).
    pub fn command_failed(message: impl Into<String>) -> Self {
        Self::new(
            ErrorCode::CommandFailed,
            message,
            serde_json::json!({ "pluginId": "workflow" }),
        )
    }
}

/// The code and words Node has for an operating-system failure.
fn node_code(error: &std::io::Error) -> Option<(&'static str, &'static str)> {
    use std::io::ErrorKind;
    // The numbers Linux and macOS share, then those they do not.
    #[cfg(unix)]
    if let Some(number) = error.raw_os_error() {
        let linux = cfg!(any(target_os = "linux", target_os = "android"));
        let found = match number {
            1 => Some(("EPERM", "operation not permitted")),
            5 => Some(("EIO", "i/o error")),
            23 => Some(("ENFILE", "file table overflow")),
            24 => Some(("EMFILE", "too many open files")),
            n if n == if linux { 36 } else { 63 } => Some(("ENAMETOOLONG", "name too long")),
            n if n == if linux { 39 } else { 66 } => Some(("ENOTEMPTY", "directory not empty")),
            n if n == if linux { 40 } else { 62 } => {
                Some(("ELOOP", "too many symbolic links encountered"))
            }
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    Some(match error.kind() {
        ErrorKind::NotFound => ("ENOENT", "no such file or directory"),
        ErrorKind::PermissionDenied => ("EACCES", "permission denied"),
        ErrorKind::AlreadyExists => ("EEXIST", "file already exists"),
        ErrorKind::NotADirectory => ("ENOTDIR", "not a directory"),
        ErrorKind::StorageFull => ("ENOSPC", "no space left on device"),
        ErrorKind::ReadOnlyFilesystem => ("EROFS", "read-only file system"),
        ErrorKind::ResourceBusy => ("EBUSY", "resource busy or locked"),
        ErrorKind::IsADirectory => ("EISDIR", "illegal operation on a directory"),
        _ => return None,
    })
}

/// An operating-system failure in the words Node uses for it.
pub(crate) fn node_message(error: &std::io::Error, call: &str, path: &std::path::Path) -> String {
    // Node reads through the descriptor, so it names no path here.
    if error.kind() == std::io::ErrorKind::IsADirectory && call != "rename" {
        return "EISDIR: illegal operation on a directory, read".to_owned();
    }
    let path = path.display();
    match node_code(error) {
        Some((code, what)) => format!("{code}: {what}, {call} '{path}'"),
        None => format!("{error}, {call} '{path}'"),
    }
}
