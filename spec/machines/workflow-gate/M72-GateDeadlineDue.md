---
id: M72-GateDeadlineDue
title: "Qualified due observation for the original gate"
type: event
object: event
relationships:
  - type: uses_envelope
    target: ix://agent-ix/dev-team/factory-event-envelope
---
# [M72-GateDeadlineDue] Qualified due observation for the original gate

## Qualification

M72-DeadlineClockAuthority samples the configured authenticated ix-flow runner UTC source at millisecond precision. The reading reaches the same explicit approved UTC instant recorded by the original registration. Bind the same run, transition, gate generation, deadline and policy revision and compare the current expected run and gate revisions. The scoped observation only offers a protected expiry evaluation. The owning M72 commit must still verify the gate is live and undecided to emit E507. Late or stale observations after a competing successful decision cannot change it.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| occurred_at | Timestamp | 1..1 | |
| gate_binding | JsonObject | 1..1 | |
| deadline | JsonObject | 1..1 | |
| declared_expiry | Timestamp | 1..1 | |
| observed_at | Timestamp | 1..1 | |
| registration_receipt | JsonObject | 1..1 | |
| clock_authority | JsonObject | 1..1 | |

## Schema

```json
{
  "type": "object",
  "required": [
    "occurred_at",
    "gate_binding",
    "deadline",
    "declared_expiry",
    "observed_at",
    "registration_receipt",
    "clock_authority"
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
    "observed_at": {
      "type": "string",
      "format": "date-time"
    },
    "registration_receipt": {
      "type": "object",
      "title": "EvidenceRef",
      "minProperties": 1
    },
    "clock_authority": {
      "type": "object",
      "title": "Principal",
      "minProperties": 1
    }
  },
  "additionalProperties": false
}
```
