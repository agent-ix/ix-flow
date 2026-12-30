---
id: M71-RunControlRefusal
title: "Typed workflow run control refusal"
type: value_object
object: value_object
---
# [M71-RunControlRefusal] Typed workflow run control refusal

The M71 owner returns this protected command result for an uncommitted hold, resume or cancel of a resolved run. It is the typed `error.details` in the FR-011 envelope. Set `ok=false`, `error.code` to the detail `code`, give the reason in `error.message`, return empty `events`, and exit nonzero. Use `state=concurrency_conflict` only for `state_version_mismatch`; other refusals use `state=error`. The refusal never advances a phase, changes a gate or writes E502, E503 or E504. A command result may be recorded in the owning request ledger without advancing the protected run revision.

## Decision order and exact detail fields

Authenticate the caller and qualify the scope before looking up a retained result. Authentication, missing run and unavailable definition use their owning command errors. A caller whose control authorization is denied or unverifiable receives only detail fields supplied by that caller and the reason code. With the authorized owning scope established, compare an existing original request key and payload before evaluating current capability or revision. For a fresh request, classify capability, then compare the expected run revision, then evaluate control applicability and original custody. Unknown evidence does not authorize a control.

| Code | Exact case | Additional detail |
|---|---|---|
| `workflow_control_denied` | The authenticated caller is affirmatively denied this control in the governing run scope. | None. Do not reveal the current revision or internal records. |
| `workflow_control_authority_unverified` | Governing actor permission cannot be established. | None. Do not reveal the current revision or internal records. |
| `workflow_control_key_conflict` | An authorized caller presents the original request key with a different operation, run scope, expected revision, or canonical payload. | None. Preserve the original protected result. |
| `workflow_control_unsupported` | The exact implementation/deployment and governing declaration positively show this operation is absent or explicitly disabled. | Required `capability_evidence` binds the inspected implementation or the governing disabled declaration for this control. |
| `workflow_control_capability_unverified` | The owner cannot prove that the exact operation is supported and enabled, and has no affirmative unsupported finding. | No additional detail. |
| `state_version_mismatch` | A fresh supported and authorized control presents a stale expected run revision. | Required `current_revision` is the authorized authoritative version read. |
| `workflow_control_inapplicable` | The supported control has no declared route in the positively known lifecycle state or a required precondition is denied. | Required `current_revision`. |
| `workflow_control_custody_pending` | An otherwise applicable control cannot yet prove disposition and safe fencing of the current original pending operation. | Required `current_revision` and `pending_reservation` identify the exact unresolved scope. |

The `operation` discriminator is exactly `hold`, `resume` or `cancel`. The five common details are required. The additional details are present only in the listed cases. Returned run, request key and expected revision are the caller's supplied coordinates, after parse, not a fresh protected-state disclosure. FR-011's read-side phase, open-gate and state-version details remain subject to the existing result disclosure authority.

## Replay and source pin

A caller currently entitled to the retained result can replay the same original key and canonical payload and read the same stored refusal, including a prior custody-pending refusal. This does not re-evaluate the mutation, dispatch work, advance revisions or publish events. An unrelated or newly authorized attempt uses a fresh request key and current expected revision after independently qualified prerequisites. An identical key with a conflicting request never overwrites the original. A refusal does not create or replace a pending reservation.

At pinned ix-flow #57 `8b15bda8856b24e17db3d54d849aa43f33b35a31`, the authorized design qualification of hold, resume and cancel is `workflow_control_unsupported`: the source declares no executable implementation for any of the three. The exact inspected source revision supplies capability evidence. This specifies the result when an authorized control is evaluated under the M71 contract. The current CLI has no native control command and does not already implement this response.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| code | String | 1..1 | |
| operation | String | 1..1 | |
| run | JsonObject | 1..1 | |
| request_key | JsonObject | 1..1 | |
| expected_revision | JsonObject | 1..1 | |
| current_revision | JsonObject | 0..1 | |
| capability_evidence | JsonObject | 0..1 | |
| pending_reservation | JsonObject | 0..1 | |
