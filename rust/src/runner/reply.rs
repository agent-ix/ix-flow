//! The envelope of a command.

use super::*;

impl Runner {
    pub(super) fn envelope(&self, command: &'static str, outcome: Result<Outcome>) -> Envelope {
        match outcome.and_then(|outcome| complete(command, outcome)) {
            Ok(envelope) => envelope,
            Err(error) => failure(command, error),
        }
    }
}

/// The value as the envelope takes it for a run: an object with a string id
/// and phase.
pub(super) fn run_of(data: &Value) -> Option<&Map<String, Value>> {
    let run = data.as_object()?;
    let text = |field: &str| run.get(field).is_some_and(Value::is_string);
    (text("id") && text("phase")).then_some(run)
}

#[implements("FR-011-AC-2", "FR-011-AC-4")]
fn failure(command: &'static str, error: CoreError) -> Envelope {
    let state = match error.code {
        ErrorCode::TransitionInvariantFailed => RunState::InvariantFailed,
        ErrorCode::StateVersionMismatch => RunState::ConcurrencyConflict,
        ErrorCode::DefinitionHashMismatch => RunState::DefinitionMismatch,
        _ => RunState::Error,
    };
    Envelope::Failed(Box::new(Failed {
        ok: false,
        command,
        state,
        error: ErrorBody {
            code: error.code,
            message: error.message,
            details: error.details,
        },
        events: Vec::new(),
        next_actions: Vec::new(),
        next_action_commands: Vec::new(),
    }))
}

/// A payload that is itself a run adds its gates, definition hash and
/// gate-aware next actions.
#[implements("FR-011-AC-3", "FR-026-AC-8")]
fn complete(command: &'static str, outcome: Outcome) -> Result<Envelope> {
    let data = encode(&outcome.data)?;
    let run = run_of(&data);
    let summary = outcome.run.summary();
    // `run?.field ?? summary.field`.
    let field = |name: &str| {
        run.and_then(|r| r.get(name))
            .filter(|v| !v.is_null())
            .or_else(|| summary.get(name))
            .cloned()
    };
    let id = jsv::string(field("id").as_ref());
    let status = || NextAction {
        command: format!("ix-flow status {id}"),
        description: "Inspect current workflow state.",
        required_for: None,
    };
    let first = |name: &str| -> Option<Value> {
        let gates = run?.get(name);
        let gate = jsv::prop(gates, "0")?.into_owned();
        jsv::truthy(Some(&gate)).then_some(gate)
    };
    let of = |gate: &Value, name: &str| jsv::string(jsv::prop(Some(gate), name).as_deref());
    let retry = |to: String| NextAction {
        command: format!("ix-flow advance {id} {to}"),
        description: "Retry the deferred transition after acknowledgement.",
        required_for: None,
    };
    let next_actions = if data.get("binding").is_some() && data.get("lifecycle").is_some() {
        let args = format!(
            "--request-key <key> --expected-revision {}",
            data["stateVersion"]
        );
        if let Some(gate) = first("openGates") {
            let token = of(&gate, "token");
            let required_for = Some(format!("advance to {}", of(&gate, "to")));
            let compare = data["gate"].to_string().replace('\'', "'\"'\"'");
            vec![
                NextAction {
                    command: format!("ix-flow ack {id} {token} {args} --gate-compare '{compare}'"),
                    description: "Approve as the independently authenticated human.",
                    required_for: required_for.clone(),
                },
                NextAction {
                    command: format!(
                        "ix-flow refuse {id} {token} <reason> {args} --gate-compare '{compare}'"
                    ),
                    description: "Refuse as the independently authenticated human.",
                    required_for,
                },
            ]
        } else {
            vec![NextAction {
                command: format!("ix-flow status {id} {args}"),
                ..status()
            }]
        }
    } else if let Some(gate) = first("openGates") {
        let to = of(&gate, "to");
        vec![
            NextAction {
                command: format!("ix-flow ack {id} {} --reviewer <user>", of(&gate, "token")),
                description: "Record human approval to complete the deferred transition.",
                required_for: Some(format!("advance to {to}")),
            },
            retry(to),
        ]
    } else if let Some(gate) = first("satisfiedGates").filter(|_| command == "ack") {
        vec![retry(of(&gate, "to"))]
    } else {
        vec![status()]
    };
    let open_gates = run
        .and_then(|r| r.get("openGates"))
        .filter(|v| !v.is_null())
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    let def_hash = run.and_then(|r| r.get("defHash")).cloned();
    let is_run = run.is_some();
    Ok(Envelope::Completed(Box::new(Completed {
        ok: outcome.ok,
        command,
        instance_id: field("id"),
        state: outcome.state,
        current_phase: field("phase"),
        state_version: field("stateVersion"),
        summary,
        data: outcome.data,
        events: outcome.events,
        error: outcome.error,
        recipe_steps: outcome.recipe_steps,
        interview_followups: outcome.interview_followups,
        transitions_available: is_run.then(Vec::new),
        open_gates,
        def_hash,
        cli_version: version(),
        next_action_commands: next_actions.iter().map(|a| a.command.clone()).collect(),
        next_actions,
    })))
}
