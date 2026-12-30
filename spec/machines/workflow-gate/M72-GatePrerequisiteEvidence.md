---
id: M72-GatePrerequisiteEvidence
title: "Qualified prerequisites for the original gate"
type: value_object
object: value_object
---
# [M72-GatePrerequisiteEvidence] Qualified prerequisites for the original gate

## Qualification

The owner verifies the original M71 evidence attributable to the same E505 reservation and current protected run/gate revisions. Any authorized readback of the original reserve or a scoped original E292, E293 or E289 can prompt re-evaluation. The full current declaration determines applicable fields and declares which items are required. Presence or positively known shortage is evidenced over the exact same scope. Individual absent events are not required if verified evidence already proves a prerequisite; an incomplete source cannot establish complete or known missing.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| gate_binding | JsonObject | 1..1 | |
| original_run_record | JsonObject | 1..1 | |
| proof | JsonObject | 1..* ordered | |
| disposition | String | 1..1 | |
