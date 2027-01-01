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
[M72](../machines/workflow-gate/machine.md) under their exact approved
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

### Definition contract

The optional top-level `governance` object SHALL use format 1 below.
Omission selects standalone execution. A present null, unsupported format,
missing required field, unknown field, invalid principal, undeclared edge
or inconsistent rule rejects the definition before any extension loads.
There is no fallback to standalone execution. The definition digest includes
the normalized declaration. The owner must independently approve the exact
digest and bind the invocation and protected directory under one fence.

| Field | Meaning |
|---|---|
| `format` | Required integer `1`, the serialization format. |
| `revision` | Required nonblank immutable governing policy revision, independent of the format and definition version. |
| `participants` | Required nonempty array of issuer-qualified principals allowed to supply participant inputs. Each principal has exactly two nonblank strings, `issuer` and `id`. Compare both exactly. |
| `bootstrap` | Optional name of a declared system-owned item type required before activation. |
| `edges` | Required object with one key for each distinct declared transition, formed by joining its exact source and target phase names with `->`. No extra keys. No edge leaves a terminal phase. |

An edge SHALL declare exactly one rule matching its transition's
`defaultGate`. For `hitl`, `human` is the required issuer-qualified
principal. An optional `deadline` is an absolute RFC 3339 UTC timestamp
with three fractional digits and trailing `Z`. Omission means untimed.
For `auto` or `full-auto`, `automatic` is a nonblank approved rule
reference. Automatic edges cannot declare a human or deadline.

The optional `prerequisites` array lists single-key objects. A `seed`
names a declared system-owned type. An `interview` names a declared
interview. A `link` object gives a declared link `kind` and nonempty
`source` and `target` item IDs. The optional `evaluators` map binds each
full invariant reference, including its argument, to a nonblank versioned
evaluator identity. It is required when the transition has invariants.
Omitted arrays and maps are empty. Neither a principal nor a rule reference
in this declaration supplies a grant, provider verdict or human action.

For example, this fragment governs a workflow with a single `hitl` edge.

```json
{
  "governance": {
    "format": 1,
    "revision": "publication/3",
    "participants": [{"issuer": "editorial", "id": "author"}],
    "edges": {
      "draft->publish": {
        "human": {"issuer": "editorial", "id": "reviewer"},
        "deadline": "2031-04-05T12:00:00.000Z"
      }
    }
  }
}
```

### Operations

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
| FR-026-AC-3 | M72 owns one live generation and distinguishes each prerequisite, decision, presentation, expiry and consumption outcome. Only an unchanged Proposed or Open generation released under M71-B30 can be superseded by a different E285. E504 applies to the current pending gate at its exact revision. A terminal disposition is final. | Test |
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
