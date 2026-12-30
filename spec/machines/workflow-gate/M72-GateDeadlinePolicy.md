---
id: M72-GateDeadlinePolicy
title: "Optional versioned gate deadline"
type: value_object
object: value_object
---
# [M72-GateDeadlinePolicy] Optional versioned gate deadline

## Qualification

D-117 permits a deadline only when the exact approved transition definition explicitly supplies one. A positively verified absence is untimed and causes no registration or expiry. A declared missing or ambiguous instant or rule remains unknown. Issuance retains its pinned definition/rule and original deadline evidence; replay and unrelated actions cannot extend it. No default duration exists. The approved transition supplies a concrete absolute RFC 3339 UTC instant with millisecond precision. Compare it only with the configured UTC source owned by M72-DeadlineClockAuthority. There is no default or implicit relative duration.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| definition_revision | JsonObject | 1..1 | |
| pending_transition | JsonObject | 1..1 | |
| gate_generation | JsonObject | 1..1 | |
| policy | JsonObject | 0..1 | |
| deadline | Timestamp | 0..1 | |
