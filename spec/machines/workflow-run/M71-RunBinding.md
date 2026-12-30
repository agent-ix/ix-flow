---
id: M71-RunBinding
title: "Exact pinned run binding"
type: value_object
object: value_object
---
# [M71-RunBinding] Exact pinned run binding

## Qualification

An admitted run binds its governing definition and revision, declared initial/current phase and protected run identity to the original authorized Board invoking intent and occurrence. The owner reads the exact log head and revision under the same compare. A pending reservation retains its original intent, from/to transition, pinned definition, expected predecessor and stable key. If a gate exists, its exact generation, receipt and attributable deadline resolve from M72. Assignment-backed authority also resolves the versioned role and task-kind definitions plus matching case and case revision. Scope and generation may change only through the authority declared for that original operation.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| run | JsonObject | 1..1 | |
| definition | JsonObject | 1..1 | |
| definition_revision | JsonObject | 1..1 | |
| run_revision | JsonObject | 1..1 | |
| current_phase | JsonObject | 1..1 | |
| invocation | JsonObject | 1..1 | |
| original_request | JsonObject | 1..1 | |
| admission_receipt | JsonObject | 1..1 | |
| pending_advance | JsonObject | 0..1 | |
| assignment | JsonObject | 0..1 | |
