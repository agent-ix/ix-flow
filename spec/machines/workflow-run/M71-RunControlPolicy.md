---
id: M71-RunControlPolicy
title: "Qualified workflow run control capability"
type: value_object
object: value_object
---
# [M71-RunControlPolicy] Qualified workflow run control capability

D-115 retains hold, resume and cancellation provisionally as explicit run design controls. The ix-flow owner verifies the exact implementation and deployment capability independently for each control before the invoking controller can enable it. An approved owner record binds the governed workflow and scope, exact implementation revision, deployed control, qualified evidence and effective owner declaration revision. An unverified, unavailable or disabled control has no executable effect in the owning machine. A declared capability is still subject to the exact original invoking authority, current run revision and retained custody in every operation.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| workflow_scope | JsonObject | 1..1 | |
| declaration_revision | JsonObject | 1..1 | |
| implementation_revision | JsonObject | 1..1 | |
| control | String | 1..1 | |
| capability_evidence | JsonObject | 1..1 | |
| approval | JsonObject | 1..1 | |
