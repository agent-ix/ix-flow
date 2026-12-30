---
id: M72-GateDeadlinePolicy
title: "Optional versioned gate deadline"
type: value_object
object: value_object
---
# [M72-GateDeadlinePolicy] Optional versioned gate deadline

## Qualification

D-117 permits a deadline only when the exact approved transition definition explicitly supplies one. A positively verified absence is untimed and causes no registration or expiry. A declared missing or ambiguous instant or rule remains unknown. Issuance retains its pinned definition/rule and original deadline evidence; replay and unrelated actions cannot extend it. No default duration exists. The owning approved clock/definition codec determines the declared timing representation.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| definition_revision | JsonObject | 1..1 | |
| pending_transition | JsonObject | 1..1 | |
| gate_generation | JsonObject | 1..1 | |
| policy | JsonObject | 0..1 | |
| deadline | Timestamp | 0..1 | |
