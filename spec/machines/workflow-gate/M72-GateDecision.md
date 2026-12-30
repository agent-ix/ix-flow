---
id: M72-GateDecision
title: "Exact local gate decision input"
type: event
object: event
relationships:
  - type: uses_envelope
    target: ix://agent-ix/dev-team/factory-event-envelope
---
# [M72-GateDecision] Exact local gate decision input

## Qualification

The owning controller fences a fresh operation against the authoritative M71 control revision and original E505 together with the current M72 gate compare. A committed cancellation blocks every fresh write before its E504 projection. Genuine Held with matching live custody remains eligible. Exact replay returns the stored result without action. The owning controller independently reads actual authorized action, original request/key and current exact expected run and gate revisions, pending scope and generation. Automatic evaluation, HITL deferral, presentation, approval and refusal have different owner evidence. A presentation requires attributed proof that the exact original token reference and next actions reached the required actor. A response requires the actual independently authenticated permitted human, unspent token and valid current scope, and the selected approved/refused disposition. Agent, service, assignment-binding acknowledgement, token possession or caller label alone does not confer approval authority. For an originally declared expiry compare owner time to the exact original recorded instant. Reading the current result never allocates another gate or makes a provider call.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| occurred_at | Timestamp | 1..1 | |
| gate_binding | JsonObject | 1..1 | |
| required_actor | JsonObject | 0..1 | |
| actor | JsonObject | 1..1 | |
| expected_run_revision | JsonObject | 1..1 | |
| expected_gate_revision | JsonObject | 1..1 | |
| original_request | JsonObject | 1..1 | |
| decision | String | 1..1 | |
| receipt_refs | JsonObject | 1..* ordered | |

## Schema

```json
{
  "type": "object",
  "required": [
    "occurred_at",
    "gate_binding",
    "actor",
    "expected_run_revision",
    "expected_gate_revision",
    "original_request",
    "decision",
    "receipt_refs"
  ],
  "properties": {
    "occurred_at": {
      "type": "string",
      "format": "date-time"
    },
    "gate_binding": {
      "type": "object",
      "title": "M72GateBinding",
      "minProperties": 1
    },
    "required_actor": {
      "type": "object",
      "title": "Principal",
      "minProperties": 1
    },
    "actor": {
      "type": "object",
      "title": "Principal",
      "minProperties": 1
    },
    "expected_run_revision": {
      "type": "object",
      "title": "Revision",
      "minProperties": 1
    },
    "expected_gate_revision": {
      "type": "object",
      "title": "Revision",
      "minProperties": 1
    },
    "original_request": {
      "type": "object",
      "title": "IdempotencyKey",
      "minProperties": 1
    },
    "decision": {
      "enum": [
        "Automatic",
        "Defer",
        "Present",
        "Approve",
        "Refuse"
      ]
    },
    "receipt_refs": {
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
