---
id: M72-GateDeadlineClosed
title: "Matched committed gate deadline closure"
type: event
object: event
relationships:
  - type: uses_envelope
    target: ix://agent-ix/dev-team/factory-event-envelope
---
# [M72-GateDeadlineClosed] Matched committed gate deadline closure

## Qualification

M72-DeadlineClockAuthority compares the existing matching registration and the exact committed same-generation decision, supersession or expiry, then retires that registration once. Read back that immutable outcome and the closure of the same registration. Without an original registered deadline no closure is required for any mandatory gate decision. Replayed, foreign or raw observations cannot close another deadline.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| occurred_at | Timestamp | 1..1 | |
| gate_binding | JsonObject | 1..1 | |
| deadline | JsonObject | 1..1 | |
| registration_receipt | JsonObject | 1..1 | |
| committed_outcome | JsonObject | 1..1 | |
| closure_receipt | JsonObject | 1..1 | |

## Schema

```json
{
  "type": "object",
  "required": [
    "occurred_at",
    "gate_binding",
    "deadline",
    "registration_receipt",
    "committed_outcome",
    "closure_receipt"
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
    "deadline": {
      "type": "object",
      "title": "DeadlineRef",
      "minProperties": 1
    },
    "registration_receipt": {
      "type": "object",
      "title": "EvidenceRef",
      "minProperties": 1
    },
    "committed_outcome": {
      "type": "object",
      "title": "EvidenceRef",
      "minProperties": 1
    },
    "closure_receipt": {
      "type": "object",
      "title": "EvidenceRef",
      "minProperties": 1
    }
  },
  "additionalProperties": false
}
```
