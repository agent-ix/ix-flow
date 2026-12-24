//! The `def.yaml` workflow definition.

use std::collections::HashSet;

use indexmap::IndexMap;
use ix_trace_rs::implements;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Number, Value};

use crate::event::sha256_hex;
use crate::json;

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
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(de: D) -> Result<Option<T>, D::Error> {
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
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        item: Option<Value>,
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
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        patch: Option<Value>,
    },
    /// `link-items`
    LinkItems {
        /// The link.
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        link: Option<Value>,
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
}

/// Validates a definition and pins its content hash.
#[implements("FR-014-AC-1", "FR-014-AC-4")]
pub fn parse_definition(value: Value) -> Result<Pinned, String> {
    let def: Definition = json::typed(value)?;
    validate(&def)?;
    let hashable = serde_json::to_value(&def).map_err(|e| e.to_string())?;
    let content_hash = sha256_hex(json::canonical(&hashable).as_bytes());
    Ok(Pinned { def, content_hash })
}

fn non_empty(value: &str, what: &str) -> Result<(), String> {
    if value.is_empty() {
        return Err(format!("{what} must not be empty"));
    }
    Ok(())
}

fn safe_relative(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\0')
        && !path.split('/').any(|segment| segment == "..")
}

fn completeness_rule_valid(rule: &str) -> bool {
    rule == "all_required"
        || rule
            .strip_prefix("min_count:")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        || rule
            .strip_prefix("custom_invariant:")
            .is_some_and(|n| !n.is_empty() && !n.contains(['\n', '\r']))
}

#[implements("FR-014-AC-2", "FR-014-AC-3", "FR-014-AC-5")]
fn validate(def: &Definition) -> Result<(), String> {
    non_empty(&def.name, "name")?;
    non_empty(&def.version, "version")?;
    non_empty(&def.initial_phase, "initialPhase")?;
    if def.phases.is_empty() {
        return Err("phases must not be empty".to_owned());
    }
    let mut phases = HashSet::new();
    for phase in &def.phases {
        non_empty(&phase.name, "phase.name")?;
        phases.insert(phase.name.as_str());
    }
    if !phases.contains(def.initial_phase.as_str()) {
        return Err("initialPhase must reference a declared phase".to_owned());
    }
    for transition in &def.transitions {
        if !phases.contains(transition.from.as_str()) {
            return Err("transition.from must reference a declared phase".to_owned());
        }
        if !phases.contains(transition.to.as_str()) {
            return Err("transition.to must reference a declared phase".to_owned());
        }
        for invariant in &transition.invariants {
            non_empty(invariant, "invariant")?;
        }
    }
    let mut owned = HashSet::new();
    for item_type in def.system_owned_item_types.iter().flatten() {
        non_empty(item_type, "systemOwnedItemTypes entry")?;
        if !owned.insert(item_type) {
            return Err("system_owned_item_type_duplicate".to_owned());
        }
        if !def.item_schemas.contains_key(item_type) {
            return Err(format!("system_owned_item_type_unknown: {item_type}"));
        }
    }
    for interview in def.interviews.iter().flat_map(IndexMap::values) {
        non_empty(&interview.item_type, "itemType")?;
        if !def.item_schemas.contains_key(&interview.item_type) {
            return Err(format!(
                "interview_item_type_unknown: {}",
                interview.item_type
            ));
        }
        if !completeness_rule_valid(&interview.completeness_rule) {
            return Err("completenessRule is not a known rule".to_owned());
        }
        if interview.questions.is_empty() {
            return Err("questions must not be empty".to_owned());
        }
        let mut seen = HashSet::new();
        for question in &interview.questions {
            non_empty(&question.key, "question.key")?;
            non_empty(&question.prompt, "question.prompt")?;
            if !seen.insert(&question.key) {
                return Err("interview_key_duplicate".to_owned());
            }
            let options = question.options.as_deref().unwrap_or_default();
            if options.iter().any(String::is_empty) {
                return Err("options must not be empty strings".to_owned());
            }
            if question.kind == QuestionType::Enum && options.is_empty() {
                return Err("interview_enum_options_missing".to_owned());
            }
            if let Some(min) = &question.min_items {
                if !min.as_f64().is_some_and(|n| n >= 0.0 && n.fract() == 0.0) {
                    return Err("minItems must be a non-negative integer".to_owned());
                }
            }
        }
    }
    let mut literal_targets = HashSet::new();
    for template in def.artifact_templates.iter().flat_map(IndexMap::values) {
        non_empty(&template.source, "source")?;
        non_empty(&template.target, "target")?;
        let optional = [
            &template.variant,
            &template.frontmatter_schema,
            &template.phase,
        ];
        for value in optional.into_iter().flatten() {
            non_empty(value, "artifactTemplates field")?;
        }
        if !safe_relative(&template.source) || !safe_relative(&template.target) {
            return Err("template_path_invalid".to_owned());
        }
        if let Some(phase) = &template.phase {
            if !phases.contains(phase.as_str()) {
                return Err("artifactTemplates.phase must reference a declared phase".to_owned());
            }
        }
        if !template.target.contains("${") && !literal_targets.insert(&template.target) {
            return Err("template_target_duplicate".to_owned());
        }
    }
    for (name, recipe) in def.recipes.iter().flatten() {
        non_empty(name, "recipe name")?;
        if recipe.steps.is_empty() {
            return Err("recipe steps must not be empty".to_owned());
        }
        for step in &recipe.steps {
            match step {
                RecipeStep::Advance { to } => non_empty(to, "to")?,
                RecipeStep::AddItem { item_type, .. } => non_empty(item_type, "type")?,
                RecipeStep::UpdateItem {
                    item_type, item_id, ..
                } => {
                    non_empty(item_type, "type")?;
                    non_empty(item_id, "itemId")?;
                }
                RecipeStep::LinkItems { .. } => {}
                RecipeStep::RecordAnswers { interview_id, .. } => {
                    non_empty(interview_id, "interviewId")?
                }
            }
        }
    }
    Ok(())
}
