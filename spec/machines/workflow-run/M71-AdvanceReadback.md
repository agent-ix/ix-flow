---
id: M71-AdvanceReadback
title: "Original advancing journal readback"
type: event
object: event
relationships:
  - type: uses_envelope
    target: ix://agent-ix/dev-team/factory-event-envelope
---
# [M71-AdvanceReadback] Original advancing journal readback

## Qualification

Read the original exact M71 E505 and the complete authoritative original scope, current compare revision and relevant M72 records. The origin retains earlier state revision, exact from/to transition, definition revision and current resolved attempt. `Committed` includes the exact original E285 and resulting terminal or nonterminal target. `Deferred` retains the exact original live E286 and scope. `GateReady` binds original eligible M72 result with positively unapplied phase and same current pending compare. `DefinitelyNotApplied` requires complete log and positively verified absent original commit/deferral and no still-applicable asynchronous or gate obligation. `Refused` and `Expired` require original M72 E286 and its same-generation committed refusal E287 or expiry E507, with exact current run compare, original unapplied phase and reconciled custody. This result can settle directly from Advancing even if M71 never observed E286 and the gate is no longer live. Retain the original source phase, intent and receipts. Previously applied settlement replays the same outcome. A protected reservation alone, absent E505, incomplete or unrelated log, or unknown M72 custody cannot be projected as an outcome. No readback dispatches or issues a numbered event.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| occurred_at | Timestamp | 1..1 | |
| run | JsonObject | 1..1 | |
| definition_revision | JsonObject | 1..1 | |
| expected_revision | JsonObject | 1..1 | |
| reservation | JsonObject | 1..1 | |
| original_request | JsonObject | 1..1 | |
| disposition | String | 1..1 | |
| original_records | JsonObject | 1..* ordered | |

## Schema

```json
{
  "type": "object",
  "required": [
    "occurred_at",
    "run",
    "definition_revision",
    "expected_revision",
    "reservation",
    "original_request",
    "disposition",
    "original_records"
  ],
  "properties": {
    "occurred_at": {
      "type": "string",
      "format": "date-time"
    },
    "run": {
      "type": "object",
      "title": "WorkflowRun",
      "minProperties": 1
    },
    "definition_revision": {
      "type": "object",
      "title": "Revision",
      "minProperties": 1
    },
    "expected_revision": {
      "type": "object",
      "title": "Revision",
      "minProperties": 1
    },
    "reservation": {
      "type": "object",
      "title": "EvidenceRef",
      "minProperties": 1
    },
    "original_request": {
      "type": "object",
      "title": "IdempotencyKey",
      "minProperties": 1
    },
    "disposition": {
      "enum": [
        "Committed",
        "Deferred",
        "GateReady",
        "DefinitelyNotApplied",
        "Refused",
        "Expired"
      ]
    },
    "original_records": {
      "type": "array",
      "minItems": 1,
      "items": {
        "type": "object",
        "title": "EvidenceRef",
        "minProperties": 1
      }
    }
  },
  "additionalProperties": false
}
```
