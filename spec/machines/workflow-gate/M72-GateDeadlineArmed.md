---
id: M72-GateDeadlineArmed
title: "Committed optional gate deadline arm"
type: event
object: event
relationships:
  - type: uses_envelope
    target: ix://agent-ix/dev-team/factory-event-envelope
---
# [M72-GateDeadlineArmed] Committed optional gate deadline arm

## Qualification

M72-DeadlineClockAuthority compares the original E286 with the exact current M71 run/control scope and M72 gate revision and generation, then writes the original explicitly configured deadline registration once with the same key. An optional deadline arm is recorded only when verified and scoped to the same pending generation. An untimed gate does not emit this record and can still accept a legitimate decision. A replay reads the original persisted duty; no deadline is inferred or extended.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| occurred_at | Timestamp | 1..1 | |
| gate_binding | JsonObject | 1..1 | |
| deadline | JsonObject | 1..1 | |
| declared_expiry | Timestamp | 1..1 | |
| policy | JsonObject | 1..1 | |
| registration_receipt | JsonObject | 1..1 | |

## Schema

```json
{
  "type": "object",
  "required": [
    "occurred_at",
    "gate_binding",
    "deadline",
    "declared_expiry",
    "policy",
    "registration_receipt"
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
    "declared_expiry": {
      "type": "string",
      "format": "date-time"
    },
    "policy": {
      "type": "object",
      "title": "PolicyRef",
      "minProperties": 1
    },
    "registration_receipt": {
      "type": "object",
      "title": "EvidenceRef",
      "minProperties": 1
    }
  },
  "additionalProperties": false
}
```
