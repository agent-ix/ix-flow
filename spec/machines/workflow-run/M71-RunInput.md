---
id: M71-RunInput
title: "Qualified local run command"
type: event
object: event
relationships:
  - type: uses_envelope
    target: ix://agent-ix/dev-team/factory-event-envelope
---
# [M71-RunInput] Qualified local run command

## Qualification

The run controller reads the authenticated exact input and original authority at the protected comparison. Scope issuance binds one run, governing definition, run revision, original request and the verified declaration. No command discriminator substitutes for actual evidence. Verified required-input complete and missing are disjoint for an advance. Answer complete and still-missing are evaluated against the exact declared fields after the proposed submitted answers. The committed phase partition is selected only by the pinned target's final flag and a matched original gate result. Hold, resume and cancellation require verified supported capability plus exact authorized original operation. A supplemental input while Advancing may satisfy only an exact declared prerequisite of the same existing M72 Proposed generation and cannot release or create another advancing reservation.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| occurred_at | Timestamp | 1..1 | |
| run | JsonObject | 1..1 | |
| definition_revision | JsonObject | 1..1 | |
| expected_revision | JsonObject | 1..1 | |
| original_request | JsonObject | 1..1 | |
| actor | JsonObject | 1..1 | |
| operation | String | 1..1 | |
| command | JsonObject | 1..1 | |
| authority_records | JsonObject | 1..* ordered | |

## Schema

```json
{
  "type": "object",
  "required": [
    "occurred_at",
    "run",
    "definition_revision",
    "expected_revision",
    "original_request",
    "actor",
    "operation",
    "command",
    "authority_records"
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
    "original_request": {
      "type": "object",
      "title": "IdempotencyKey",
      "minProperties": 1
    },
    "actor": {
      "type": "object",
      "title": "Principal",
      "minProperties": 1
    },
    "operation": {
      "enum": [
        "Activate",
        "Seed",
        "Add",
        "Update",
        "Link",
        "Answer",
        "Advance",
        "CommitPhase",
        "Hold",
        "Resume",
        "Cancel"
      ]
    },
    "command": {
      "type": "object",
      "title": "CommandRef",
      "minProperties": 1
    },
    "authority_records": {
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
