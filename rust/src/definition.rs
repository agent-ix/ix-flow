//! The `def.yaml` workflow definition.

use indexmap::IndexMap;
use ix_trace_rs::implements;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Number, Value};

use crate::event::sha256_hex;
use crate::json;
use crate::schema;

/// How a transition is gated.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GateMode {
    /// Commits at once.
    #[default]
    Auto,
    /// Waits for a person.
    Hitl,
    /// Commits at once and records that no person looked.
    FullAuto,
}

impl GateMode {
    /// Reads the wire spelling.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "auto" => Some(Self::Auto),
            "hitl" => Some(Self::Hitl),
            "full-auto" => Some(Self::FullAuto),
            _ => None,
        }
    }
}

/// Keeps an explicit `null` from reading as an absent field.
pub(crate) fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    de: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(de).map(Some)
}

/// A phase of the state machine.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Phase {
    /// Phase name.
    pub name: String,
    /// Whether the run ends here.
    #[serde(default)]
    pub terminal: bool,
    /// Guidance for the agent.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub hint: Option<String>,
}

/// A permitted move between phases.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Transition {
    /// Source phase.
    pub from: String,
    /// Target phase.
    pub to: String,
    /// Conditions, `name` or `name:arg`.
    #[serde(default)]
    pub invariants: Vec<String>,
    /// Gate mode unless a run overrides it.
    #[serde(default)]
    pub default_gate: GateMode,
}

impl Transition {
    /// `<from>-><to>`.
    pub fn key(&self) -> String {
        format!("{}->{}", self.from, self.to)
    }
}

/// Answer type of an interview question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuestionType {
    /// A string.
    #[serde(rename = "text")]
    Text,
    /// A list of strings.
    #[serde(rename = "list<text>")]
    TextList,
    /// One of the options.
    #[serde(rename = "enum")]
    Enum,
    /// A boolean.
    #[serde(rename = "bool")]
    Bool,
    /// A whole number.
    #[serde(rename = "int")]
    Int,
}

impl QuestionType {
    /// The wire spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::TextList => "list<text>",
            Self::Enum => "enum",
            Self::Bool => "bool",
            Self::Int => "int",
        }
    }
}

/// When an answer asks for a follow-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FollowUpIf {
    /// The answer has content.
    NonEmpty,
    /// The answer is missing or blank.
    Empty,
}

/// An interview question.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Question {
    /// Answer key.
    pub key: String,
    /// Text shown to the agent.
    pub prompt: String,
    /// Answer type.
    #[serde(rename = "type")]
    pub kind: QuestionType,
    /// Whether an answer is required.
    pub required: bool,
    /// Permitted values of an `enum` question.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub options: Option<Vec<String>>,
    /// Smallest length of a list answer.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub min_items: Option<Number>,
    /// Guidance for the agent.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub guidance: Option<String>,
    /// Follow-up rule.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub follow_up_if: Option<FollowUpIf>,
}

fn all_required() -> String {
    "all_required".to_owned()
}

/// A typed set of questions whose answers become one item.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Interview {
    /// Item type the answers are stored under.
    pub item_type: String,
    /// `all_required`, `min_count:<n>` or `custom_invariant:<name>`.
    #[serde(default = "all_required")]
    pub completeness_rule: String,
    /// The questions.
    pub questions: Vec<Question>,
}

/// A file rendered when a phase is entered.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ArtifactTemplate {
    /// Template path inside the skill.
    pub source: String,
    /// Output path inside the project.
    pub target: String,
    /// Directory holding a variant of the source.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub variant: Option<String>,
    /// Frontmatter schema name.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub frontmatter_schema: Option<String>,
    /// Phase that renders it; every phase when absent.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub phase: Option<String>,
}

/// One step of a recipe.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "kebab-case", deny_unknown_fields)]
pub enum RecipeStep {
    /// `advance`
    Advance {
        /// Target phase.
        to: String,
    },
    /// `add-item`
    AddItem {
        /// Item type.
        #[serde(rename = "type")]
        item_type: String,
        /// The item.
        #[serde(default)]
        item: Value,
    },
    /// `update-item`
    UpdateItem {
        /// Item type.
        #[serde(rename = "type")]
        item_type: String,
        /// Item id.
        #[serde(rename = "itemId")]
        item_id: String,
        /// Fields to overwrite.
        #[serde(default)]
        patch: Value,
    },
    /// `link-items`
    LinkItems {
        /// The link.
        #[serde(default)]
        link: Value,
    },
    /// `record-answers`
    RecordAnswers {
        /// Interview id.
        #[serde(rename = "interviewId")]
        interview_id: String,
        /// Answers by question key.
        answers: Map<String, Value>,
        /// Merge into earlier answers.
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        merge: Option<bool>,
    },
}

impl RecipeStep {
    /// The command name.
    pub fn command(&self) -> &'static str {
        match self {
            Self::Advance { .. } => "advance",
            Self::AddItem { .. } => "add-item",
            Self::UpdateItem { .. } => "update-item",
            Self::LinkItems { .. } => "link-items",
            Self::RecordAnswers { .. } => "record-answers",
        }
    }
}

/// A named list of steps.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    /// What the recipe does.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub description: Option<String>,
    /// The steps.
    pub steps: Vec<RecipeStep>,
}

/// A validated definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Definition {
    /// Optional protected workflow declaration.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub governance: Option<crate::workflow::Policy>,
    /// Workflow name.
    pub name: String,
    /// Workflow version.
    pub version: String,
    /// What the workflow does.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub description: Option<String>,
    /// Phase a run starts in.
    pub initial_phase: String,
    /// The phases.
    pub phases: Vec<Phase>,
    /// The moves between them.
    #[serde(default)]
    pub transitions: Vec<Transition>,
    /// Declared item types.
    #[serde(default)]
    pub item_schemas: Map<String, Value>,
    /// Item types only a host may seed.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub system_owned_item_types: Option<Vec<String>>,
    /// Declared link types.
    #[serde(default)]
    pub link_schemas: Map<String, Value>,
    /// Files rendered on phase entry.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub artifact_templates: Option<IndexMap<String, ArtifactTemplate>>,
    /// Interviews by id.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub interviews: Option<IndexMap<String, Interview>>,
    /// Recipes by name.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub recipes: Option<IndexMap<String, Recipe>>,
}

impl Definition {
    /// Whether only a host may write items of `item_type`.
    pub fn is_system_owned(&self, item_type: &str) -> bool {
        self.system_owned_item_types
            .as_ref()
            .is_some_and(|types| types.iter().any(|t| t == item_type))
    }
}

/// A definition and the hash runs are pinned to.
#[derive(Debug, Clone)]
pub struct Pinned {
    /// The definition.
    pub def: Definition,
    /// SHA-256 of its canonical JSON.
    pub content_hash: String,
    /// The definition as a host gave it, which its evaluators are shown.
    pub source: Option<Value>,
}

/// Validates a definition and pins its content hash.
#[implements("FR-014-AC-1", "FR-014-AC-4", "FR-026-AC-7")]
pub fn parse_definition(value: Value) -> Result<Pinned, String> {
    schema::check(&value)?;
    let def: Definition = json::typed(value)?;
    if def.governance.as_ref().is_some_and(|p| !p.check(&def)) {
        return Err("invalid workflow governance".to_owned());
    }
    let hashable = serde_json::to_value(&def).map_err(|e| e.to_string())?;
    let content_hash = sha256_hex(json::canonical(&hashable).as_bytes());
    Ok(Pinned {
        def,
        content_hash,
        source: None,
    })
}
