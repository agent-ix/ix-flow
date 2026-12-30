---
id: M72-GateBinding
title: "Exact pending gate binding"
type: value_object
object: value_object
---
# [M72-GateBinding] Exact pending gate binding

## Qualification

The owner ties a gate to one original durable M71 advancing journal record and exact run, definition revision, declared source/target transition, current run revision, current gate revision and original gate generation. Pending human authority is separately resolved under its governing policy and authorized actor. Issuing a token reference does not grant human decision authority. The optional deadline and any presentation bind this identity and are separately attributable as original evidence. A later phase or generation cannot spend this result.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| gate | JsonObject | 1..1 | |
| run | JsonObject | 1..1 | |
| advance | JsonObject | 1..1 | |
| definition_revision | JsonObject | 1..1 | |
| transition | JsonObject | 1..1 | |
| run_revision | JsonObject | 1..1 | |
| gate_revision | JsonObject | 1..1 | |
| generation | JsonObject | 1..1 | |
| token_reference | JsonObject | 0..1 | |
| actor_policy | JsonObject | 0..1 | |
| deadline | JsonObject | 0..1 | |
