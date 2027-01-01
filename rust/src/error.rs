//! Stable error codes and the error every runner operation returns.

use ix_cli_kit::Outcome;
use ix_trace_rs::implements;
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

impl serde::Serialize for ErrorCode {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl ErrorCode {
    /// The exit status a command failing with this code reports.
    #[implements("FR-023-AC-14")]
    pub fn outcome(self) -> Outcome {
        match self {
            Self::CommandFailed
            | Self::InvariantProviderCrashed
            | Self::InvariantProviderExitNonzero
            | Self::InvariantProviderOutputMalformed
            | Self::InvariantProviderOutputOversized
            | Self::InvariantProviderSpawnFailed
            | Self::InvariantProviderTimeout
            | Self::TemplateWriteFailed => Outcome::Internal,
            Self::InstanceIdInvalid | Self::JsonObjectRequired => Outcome::Invalid,
            Self::DefinitionHashMismatch
            | Self::EvidenceUnknown
            | Self::WorkflowBlocked
            | Self::WorkflowAmbiguousMove
            | Self::WorkflowKeyConflict
            | Self::WorkflowControlDenied
            | Self::WorkflowControlAuthorityUnverified
            | Self::WorkflowControlUnsupported
            | Self::WorkflowControlCapabilityUnverified
            | Self::WorkflowControlInapplicable
            | Self::WorkflowControlCustodyPending
            | Self::WorkflowControlKeyConflict
            | Self::DefinitionNotFound
            | Self::DefinitionSchemaInvalid
            | Self::DefinitionYamlParseFailed
            | Self::GateOverrideUnknownTransition
            | Self::GateTokenInvalid
            | Self::InstanceNotFound
            | Self::InterviewAnswerEnumInvalid
            | Self::InterviewAnswerMinItems
            | Self::InterviewAnswerTypeInvalid
            | Self::InterviewAnswerUnknownKey
            | Self::InterviewIdUnknown
            | Self::InvariantProviderConflict
            | Self::InvariantProviderProtocolMismatch
            | Self::InvariantProviderUnknownInvariant
            | Self::ItemAlreadyExists
            | Self::ItemIdRequired
            | Self::ItemNotFound
            | Self::ItemSystemOwned
            | Self::ItemTypeNotSystemOwned
            | Self::RecipeNotFound
            | Self::SkillFormatInvalid
            | Self::SkillInvariantProviderConflict
            | Self::SkillNotFound
            | Self::SkillScriptInvalidShape
            | Self::SkillScriptLoadFailed
            | Self::SkillScriptUnsupported
            | Self::StateVersionMismatch
            | Self::SystemOwnedItemHostRequired
            | Self::TemplatePathInvalid
            | Self::TemplateRenderFailed
            | Self::TemplateSourceMissing
            | Self::TransitionInvariantFailed
            | Self::TransitionInvariantUnregistered
            | Self::TransitionNotFound
            | Self::WorkflowAmbiguous
            | Self::WorkflowNameConflict => Outcome::Refused,
        }
    }
}

error_codes! {
    EvidenceUnknown => "workflow_evidence_unknown",
    WorkflowBlocked => "workflow_blocked",
    WorkflowAmbiguousMove => "workflow_ambiguous_move",
    WorkflowKeyConflict => "workflow_key_conflict",
    WorkflowControlDenied => "workflow_control_denied",
    WorkflowControlAuthorityUnverified => "workflow_control_authority_unverified",
    WorkflowControlUnsupported => "workflow_control_unsupported",
    WorkflowControlCapabilityUnverified => "workflow_control_capability_unverified",
    WorkflowControlInapplicable => "workflow_control_inapplicable",
    WorkflowControlCustodyPending => "workflow_control_custody_pending",
    WorkflowControlKeyConflict => "workflow_control_key_conflict",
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
