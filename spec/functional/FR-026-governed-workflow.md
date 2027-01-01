---
id: FR-026
title: "Bind declared workflow runs and gates to their owners"
type: FR
relationships:
  - type: implements
    target: ix://agent-ix/ix-flow/US-001
  - type: implements
    target: ix://agent-ix/ix-flow/US-002
  - type: depends_on
    target: ix://agent-ix/ix-flow/M71
  - type: depends_on
    target: ix://agent-ix/ix-flow/M72
---

# FR-026 Governed workflow execution

## Description

A definition with a versioned `governance` declaration requires independent
enrollment. Resolve its data before loading executable extensions. Pin the
definition, declared participants and system bootstrap, transition rules,
gate prerequisites, evaluator revisions and any absolute UTC deadline. One
approved Board invocation admits one original run. The native runner SHALL
apply [M71](../machines/workflow-run/machine.md) and
[M72](../machines/workflow-gate/machine.md) at
`309dd27211f4ec87f6e58abad1b330b40067036a` under their exact approved
dev-team FR-020 binding. Their guard and field contracts govern each move.
Each move is separately recoverable through the same request and receipt
store. No row dispatches a provider or writes an artifact.

An absent declaration keeps the standalone conventions of FR-003 through
FR-023, including eager interviews, local links, local acknowledgement by
gate reference, per-run overrides, original history and read-only resume.
Local records have no catalogue authority. A local command cannot promote,
shadow or overwrite a governed run. A governed request never falls back to
standalone operation. No earlier event implies an advancing reservation.

## Inputs

The Runner and native command adapter accept an original request key, run
identity and expected revision, operation, and applicable gate revision and
generation. The operation includes the command arguments or an original
receipt reference. Hold, resume-control, cancel, presentation, explicit
refusal, deadline processing and recovery are separate operations. The
caller cannot supply the verified actor or a clock reading. A deployment
provides a single consistent owner cut valid through commit and disclosure.
An unavailable cut leaves the affected decision unknown.

## Outputs

Return the selected outcome and exact scoped committed event and evidence
references, or the declared refusal in the FR-011 envelope. Replay reads the
original disposition under current disclosure authority. Store the original
typed receipts, predecessor and resulting revisions, immutable input and
ledger head together. Require file and directory synchronization before
publication or continuation, including recovery after a failed sync.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-026-AC-1 | Both machines enforce the exact approved common contract, actor, state, guard facts and owners, unknown, ambiguous, wait and terminal selection and exact row outputs. | Test |
| FR-026-AC-2 | M71 admits, activates, mutates data, reserves E505, recovers and commits only a declared applicable phase with current authorized evidence. | Test |
| FR-026-AC-3 | M72 owns one generation, evaluates prerequisites, distinguishes automatic, deferred, presented, approved, refused, expired and superseded outcomes and accounts for exact consumption. | Test |
| FR-026-AC-4 | Only the declared owner clock and matching registration can expire an undecided gate. Approval, refusal and presentation precede the explicit deadline. Untimed gates remain untimed. | Test |
| FR-026-AC-5 | Qualified controls compare retained custody, protect Held and Cancelled runs and preserve each exact typed control refusal for replay. | Test |
| FR-026-AC-6 | A joint durable compare preserves original outcomes, chain, revisions and evidence, rejects conflicting requests, reconciles interruption and discloses results only to currently entitled readers. | Test |
| FR-026-AC-7 | Data-only resolution and independent scoped authority bind evaluator, assignment, actual person, declaration and owner receipts. Standalone commands, raw stores and override labels confer no governed authority. | Test |
| FR-026-AC-8 | Native Runner and command routes use the same selection and storage boundaries, preserve standalone files and refuse missing protected bindings. | Test |

## Dependencies

The machine declarations own the event schemas, authority and rejection
rules. M29 owns role decisions, M68 owns duty lateness, M70 owns acceptance
and M76 owns qualification. Their scoped observations never become human
approval or authority to perform an external effect.
