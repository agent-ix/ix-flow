---
id: M72
title: "Workflow gate and acknowledgement"
type: state_machine
object: state_machine
relationships:
  - type: consumes
    target: ix://agent-ix/ix-flow/E505
  - type: consumes
    target: ix://agent-ix/ix-flow/E292
  - type: consumes
    target: ix://agent-ix/ix-flow/E293
  - type: consumes
    target: ix://agent-ix/ix-flow/E289
  - type: consumes
    target: ix://agent-ix/ix-flow/M72-GateDecision
  - type: consumes
    target: ix://agent-ix/ix-flow/M72-GateDeadlineDue
  - type: consumes
    target: ix://agent-ix/ix-flow/E504
  - type: consumes
    target: ix://agent-ix/ix-flow/E285
  - type: raises
    target: ix://agent-ix/ix-flow/E286
  - type: raises
    target: ix://agent-ix/ix-flow/E287
  - type: raises
    target: ix://agent-ix/ix-flow/E288
  - type: raises
    target: ix://agent-ix/ix-flow/E506
  - type: raises
    target: ix://agent-ix/ix-flow/E507
operating_contract:
  owner: ix://agent-ix/ix-flow/M72
  subject: ix://agent-ix/ix-flow/M72-GateBinding
  common_contract: ix://agent-ix/dev-team/FR-020
  common_revision: "aba3ce767b18eb268c1bbbb18876d9297d0da7a9"
  initial_state: Proposed
  terminal_states: [Acknowledged, AutoAcknowledged, Refused, Expired, Superseded]
  actors:
    - id: gate_owner
      authority: ix://agent-ix/ix-flow/M72
    - id: workflow_reader
      authority: ix://agent-ix/ix-flow/M71
    - id: presenter
      authority: ix://agent-ix/ix-flow/M72
    - id: permitted_human
      authority: ix://agent-ix/ix-flow/M72
    - id: deadline_owner
      authority: ix://agent-ix/ix-flow/M72-DeadlineClockAuthority
  transitions:
    - id: M72-B01
      operation: m72_b01
      event: ix://agent-ix/ix-flow/E505
      actor: workflow_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M72-B02
      operation: m72_b02
      event: ix://agent-ix/ix-flow/E292
      actor: workflow_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M72-B03
      operation: m72_b03
      event: ix://agent-ix/ix-flow/E292
      actor: workflow_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M72-B04
      operation: m72_b04
      event: ix://agent-ix/ix-flow/E293
      actor: workflow_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M72-B05
      operation: m72_b05
      event: ix://agent-ix/ix-flow/E293
      actor: workflow_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M72-B06
      operation: m72_b06
      event: ix://agent-ix/ix-flow/E289
      actor: workflow_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M72-B07
      operation: m72_b07
      event: ix://agent-ix/ix-flow/E289
      actor: workflow_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M72-B08
      operation: m72_b08
      event: ix://agent-ix/ix-flow/M72-GateDecision
      actor: gate_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E288]
    - id: M72-B09
      operation: m72_b09
      event: ix://agent-ix/ix-flow/M72-GateDecision
      actor: gate_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E286]
    - id: M72-B10
      operation: m72_b10
      event: ix://agent-ix/ix-flow/M72-GateDecision
      actor: presenter
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E506]
    - id: M72-B11
      operation: m72_b11
      event: ix://agent-ix/ix-flow/M72-GateDecision
      actor: permitted_human
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E287]
    - id: M72-B12
      operation: m72_b12
      event: ix://agent-ix/ix-flow/M72-GateDecision
      actor: permitted_human
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E287]
    - id: M72-B13
      operation: m72_b13
      event: ix://agent-ix/ix-flow/M72-GateDeadlineDue
      actor: deadline_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E507]
    - id: M72-B14
      operation: m72_b14
      event: ix://agent-ix/ix-flow/M72-GateDecision
      actor: permitted_human
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E287]
    - id: M72-B15
      operation: m72_b15
      event: ix://agent-ix/ix-flow/M72-GateDecision
      actor: permitted_human
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E287]
    - id: M72-B16
      operation: m72_b16
      event: ix://agent-ix/ix-flow/M72-GateDeadlineDue
      actor: deadline_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E507]
    - id: M72-B17
      operation: m72_b17
      event: ix://agent-ix/ix-flow/E504
      actor: workflow_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M72-B18
      operation: m72_b18
      event: ix://agent-ix/ix-flow/E285
      actor: workflow_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M72-B19
      operation: m72_b19
      event: ix://agent-ix/ix-flow/E504
      actor: workflow_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M72-B20
      operation: m72_b20
      event: ix://agent-ix/ix-flow/E285
      actor: workflow_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M72-B21
      operation: m72_b21
      event: ix://agent-ix/ix-flow/E504
      actor: workflow_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M72-B23
      operation: m72_b23
      event: ix://agent-ix/ix-flow/E504
      actor: workflow_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M72-B25
      operation: m72_b25
      event: ix://agent-ix/ix-flow/E285
      actor: workflow_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M72-B26
      operation: m72_b26
      event: ix://agent-ix/ix-flow/E285
      actor: workflow_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
  guards:
    - clause: GPrerequisitesComplete
      evidence:
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/M72-GatePrerequisiteEvidence
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GPrerequisitesMissing
      evidence:
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/M72-GatePrerequisiteEvidence
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GAutomaticEligible
      evidence:
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/M72-GateDecision
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GHumanDeferral
      evidence:
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/M72-GateDecision
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GPresentedExactly
      evidence:
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/M72-GateDecision
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GHumanApproves
      evidence:
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/M72-GateDecision
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GHumanRefuses
      evidence:
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/M72-GateDecision
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GExplicitDeadlineReached
      evidence:
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/M72-GateDeadlineDue
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M72-DeadlineClockAuthority
          authority: ix://agent-ix/ix-flow/M72-DeadlineClockAuthority
      on_unknown: wait-for-evidence
    - clause: GExactRunCancelled
      evidence:
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/E504
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GExactOtherPhaseCommit
      evidence:
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/E285
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GExactConsumingPhase
      evidence:
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/E285
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
  clocks:
    - id: gate_expiry
      authority: ix://agent-ix/ix-flow/M72-DeadlineClockAuthority
      starts_on: ix://agent-ix/ix-flow/M72-GateDeadlineArmed
      expires_as: ix://agent-ix/ix-flow/M72-GateDeadlineDue
      duration_rule: ix://agent-ix/ix-flow/M72-GateDeadlinePolicy
      cancel_on: [ix://agent-ix/ix-flow/M72-GateDeadlineClosed]
---
# [M72] Workflow gate and acknowledgement

I-53 SWM-1626. ix-flow owns this lifecycle and the exact protected comparisons below. FR-020 binds the common authority, clock, evidence and replay discipline.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| qualified_PrerequisitesComplete | Boolean | 0..1 | |
| qualified_PrerequisitesMissing | Boolean | 0..1 | |
| qualified_AutomaticEligible | Boolean | 0..1 | |
| qualified_HumanDeferral | Boolean | 0..1 | |
| qualified_PresentedExactly | Boolean | 0..1 | |
| qualified_HumanApproves | Boolean | 0..1 | |
| qualified_HumanRefuses | Boolean | 0..1 | |
| qualified_ExplicitDeadlineReached | Boolean | 0..1 | |
| qualified_ExactRunCancelled | Boolean | 0..1 | |
| qualified_ExactOtherPhaseCommit | Boolean | 0..1 | |
| qualified_ExactConsumingPhase | Boolean | 0..1 | |

## Invariants

Every guard uses the same authenticated, exact protected subject revision and evidence cut. Its qualified field is absent when required evidence remains unknown. Evaluate disjoint command, outcome and source/scope discriminators first. A positively qualified discriminator makes proven incompatible branches false. Unknown evidence for the applicable branch does not establish a different branch or allow a fallback write. All external owners retain their original events, receipts and effects.

### GPrerequisitesComplete

The original accepted M71 record matches the same live original advance and governing revision. Revaluation shows all applicable required prerequisites are complete. Recheck the protected M71 run/control revision and live original reservation in the same compare as the current M72 gate revision and generation. A committed cancellation or unknown parent control blocks the fresh write, regardless of local gate state or E504 delivery. A verified Held run retaining this same pending reservation remains eligible.

```filament
self.qualified_PrerequisitesComplete = true
```

### GPrerequisitesMissing

The same current settled M71 record qualifies and positively accounts for the required fields still missing. Recheck the protected M71 run/control revision and live original reservation in the same compare as the current M72 gate revision and generation. A committed cancellation or unknown parent control blocks the fresh write, regardless of local gate state or E504 delivery. A verified Held run retaining this same pending reservation remains eligible.

```filament
self.qualified_PrerequisitesMissing = true
```

### GAutomaticEligible

The exact applicable configured automatic rule and complete verified evidence agree for current definition and original run, transition, revision and gate generation. Recheck the protected M71 run/control revision and live original reservation in the same compare as the current M72 gate revision and generation. A committed cancellation or unknown parent control blocks the fresh write, regardless of local gate state or E504 delivery. A verified Held run retaining this same pending reservation remains eligible.

```filament
self.qualified_AutomaticEligible = true
```

### GHumanDeferral

Exact authorized HITL mode, one still-current pending transition and generation, independent permitted principal and expected revisions agree. Recheck the protected M71 run/control revision and live original reservation in the same compare as the current M72 gate revision and generation. A committed cancellation or unknown parent control blocks the fresh write, regardless of local gate state or E504 delivery. A verified Held run retaining this same pending reservation remains eligible.

```filament
self.qualified_HumanDeferral = true
```

### GPresentedExactly

Independently verify actual presentation of the original token reference and next actions to this declared actor, using exact live gate, generation, presenter authority and expected revisions. Where expiry is declared, presentation must precede the exact deadline. Recheck the protected M71 run/control revision and live original reservation in the same compare as the current M72 gate revision and generation. A committed cancellation or unknown parent control blocks the fresh write, regardless of local gate state or E504 delivery. A verified Held run retaining this same pending reservation remains eligible.

```filament
self.qualified_PresentedExactly = true
```

### GHumanApproves

Authenticate the actual permitted human, same live run, pending transition, gate and generation, exact unspent token, original key, expected run and gate revisions and unexpired comparison. The independently attributed response is approval. Recheck the protected M71 run/control revision and live original reservation in the same compare as the current M72 gate revision and generation. A committed cancellation or unknown parent control blocks the fresh write, regardless of local gate state or E504 delivery. A verified Held run retaining this same pending reservation remains eligible.

```filament
self.qualified_HumanApproves = true
```

### GHumanRefuses

Authenticate the actual permitted human, same live run, pending transition, gate and generation, exact unspent token, original key, expected run and gate revisions and unexpired comparison. The independently attributed response is refusal with reason. Recheck the protected M71 run/control revision and live original reservation in the same compare as the current M72 gate revision and generation. A committed cancellation or unknown parent control blocks the fresh write, regardless of local gate state or E504 delivery. A verified Held run retaining this same pending reservation remains eligible.

```filament
self.qualified_HumanRefuses = true
```

### GExplicitDeadlineReached

The same original registered explicit deadline, policy revision and still current generation compare. Attributed owner time is at or after the deadline and no decision committed. Recheck the protected M71 run/control revision and live original reservation in the same compare as the current M72 gate revision and generation. A committed cancellation or unknown parent control blocks the fresh write, regardless of local gate state or E504 delivery. A verified Held run retaining this same pending reservation remains eligible.

```filament
self.qualified_ExplicitDeadlineReached = true
```

### GExactRunCancelled

The original M71 cancellation independently and positively applies to this exact original run and pending generation. Account against the current gate revision only. After an unapplied M71-B30 release, cancellation can settle the unchanged Proposed or Open gate while it remains the current generation. Any matching armed registration remains identifiable for its separate closure.

```filament
self.qualified_ExactRunCancelled = true
```

### GExactOtherPhaseCommit

The original M71 commit independently proves that the exact pending Proposed or Open transition has become inapplicable. Require the current receipt of that generation, its original E505, a positive M71-B30 release before deferral, and the later E505 and E285 for a different transition from the same phase. The release fences all action on the original gate before a new advance can be admitted. Any intervening gate disposition, stale revision, same target or missing evidence disqualifies this branch.

```filament
self.qualified_ExactOtherPhaseCommit = true
```

### GExactConsumingPhase

The exact protected M71 receipt identifies the original E505, same run, declared transition and approval/generation.

```filament
self.qualified_ExactConsumingPhase = true
```

## Operations

### m72_b01

Bind the declared mode and current evidence. Original replay retains the original generation.

Pre: GPrerequisitesComplete

### m72_b02

Bind the declared mode from this exact evidence cut.

Pre: GPrerequisitesComplete

### m72_b03

Retain the same live original generation and list the verified missing inputs.

Pre: GPrerequisitesMissing

### m72_b04

Bind the declared mode from this exact evidence cut.

Pre: GPrerequisitesComplete

### m72_b05

Retain the same live original generation and list the verified missing inputs.

Pre: GPrerequisitesMissing

### m72_b06

Bind the declared mode from this exact evidence cut.

Pre: GPrerequisitesComplete

### m72_b07

Retain the same live original generation and list the verified missing inputs.

Pre: GPrerequisitesMissing

### m72_b08

Commit E288 once; M71 separately decides E285.

Pre: GAutomaticEligible

### m72_b09

Commit E286 once and record the one original token reference. Optional clock registration is a separate original owning duty and no presentation is inferred.

Pre: GHumanDeferral

### m72_b10

Record the first checked presentation and E506 once. Preserve decision custody and deadline.

Pre: GPresentedExactly

### m72_b11

Commit exact E287 and spend the token once in the same compare. Preserve whether presentation was established. Any matching deadline closes separately.

Pre: GHumanApproves

### m72_b12

Commit exact E287 and spend the token once in the same compare. Retain the refusal for M71. Any matching deadline closes separately.

Pre: GHumanRefuses

### m72_b13

Invalidate the exact token and journal one E507 with the original declared deadline and receipt.

Pre: GExplicitDeadlineReached

### m72_b14

Commit exact E287 and spend the token once in the same compare. Preserve whether presentation was established. Any matching deadline closes separately.

Pre: GHumanApproves

### m72_b15

Commit exact E287 and spend the token once in the same compare. Retain the refusal for M71. Any matching deadline closes separately.

Pre: GHumanRefuses

### m72_b16

Invalidate the exact token and journal one E507 with the original declared deadline and receipt.

Pre: GExplicitDeadlineReached

### m72_b17

Record its same original cancellation disposition and invalidate any still-live token. Close the matching original clock if present.

Pre: GExactRunCancelled

### m72_b18

Record the original affected gate and invalidate only its still-live token/deadline.

Pre: GExactOtherPhaseCommit

### m72_b19

Record its same original cancellation disposition and invalidate any still-live token. Close the matching original clock if present.

Pre: GExactRunCancelled

### m72_b20

Record the original affected gate and invalidate only its still-live token/deadline.

Pre: GExactOtherPhaseCommit

### m72_b21

Record its same original cancellation disposition and invalidate any still-live token. Close the matching original clock if present.

Pre: GExactRunCancelled

### m72_b23

Record its same original cancellation disposition and invalidate any still-live token. Close the matching original clock if present.

Pre: GExactRunCancelled

### m72_b25

Read the durable original usage. No new mutation, event or authorization.

Pre: GExactConsumingPhase

### m72_b26

Read the durable original usage. No new mutation, event or authorization.

Pre: GExactConsumingPhase

## States

| State | Description |
|---|---|
| Proposed | The original advance owns this generation and its prerequisite check. |
| Open | Exact prerequisites and mode qualify. |
| Deferred | The human token reference was issued. Presentation is not established. |
| AwaitingAcknowledgement | Independent evidence verifies presentation to the required actor. |
| Acknowledged | The exact human approval committed once. |
| AutoAcknowledged | The exact declared automatic result committed once. |
| Refused | The exact human refusal committed once. |
| Expired | The original generation ended under its declared deadline. |
| Superseded | The original pending transition is no longer applicable. |

## Transitions

| From | To | Trigger | Guard | Emits |
|---|---|---|---|---|
| Proposed | Open | m72_b01 | GPrerequisitesComplete | |
| Proposed | Open | m72_b02 | GPrerequisitesComplete | |
| Proposed | Proposed | m72_b03 | GPrerequisitesMissing | |
| Proposed | Open | m72_b04 | GPrerequisitesComplete | |
| Proposed | Proposed | m72_b05 | GPrerequisitesMissing | |
| Proposed | Open | m72_b06 | GPrerequisitesComplete | |
| Proposed | Proposed | m72_b07 | GPrerequisitesMissing | |
| Open | AutoAcknowledged | m72_b08 | GAutomaticEligible | |
| Open | Deferred | m72_b09 | GHumanDeferral | |
| Deferred | AwaitingAcknowledgement | m72_b10 | GPresentedExactly | |
| Deferred | Acknowledged | m72_b11 | GHumanApproves | |
| Deferred | Refused | m72_b12 | GHumanRefuses | |
| Deferred | Expired | m72_b13 | GExplicitDeadlineReached | |
| AwaitingAcknowledgement | Acknowledged | m72_b14 | GHumanApproves | |
| AwaitingAcknowledgement | Refused | m72_b15 | GHumanRefuses | |
| AwaitingAcknowledgement | Expired | m72_b16 | GExplicitDeadlineReached | |
| Proposed | Superseded | m72_b17 | GExactRunCancelled | |
| Proposed | Superseded | m72_b18 | GExactOtherPhaseCommit | |
| Open | Superseded | m72_b19 | GExactRunCancelled | |
| Open | Superseded | m72_b20 | GExactOtherPhaseCommit | |
| Deferred | Superseded | m72_b21 | GExactRunCancelled | |
| AwaitingAcknowledgement | Superseded | m72_b23 | GExactRunCancelled | |
| Acknowledged | Acknowledged | m72_b25 | GExactConsumingPhase | |
| AutoAcknowledged | AutoAcknowledged | m72_b26 | GExactConsumingPhase | |

## State diagram

```mermaid
stateDiagram-v2
    [*] --> Proposed
    Proposed --> Open
    Open --> AutoAcknowledged
    Open --> Deferred
    Deferred --> AwaitingAcknowledgement
    Deferred --> Acknowledged
    Deferred --> Refused
    Deferred --> Expired
    AwaitingAcknowledgement --> Acknowledged
    AwaitingAcknowledgement --> Refused
    AwaitingAcknowledgement --> Expired
    Proposed --> Superseded
    Open --> Superseded
    Deferred --> Superseded
    AwaitingAcknowledgement --> Superseded
    Acknowledged --> [*]
    AutoAcknowledged --> [*]
    Refused --> [*]
    Expired --> [*]
    Superseded --> [*]
```

## Admission and one live generation

SWM-1702 and SWM-1703 retire bindings B22 and B24 without reusing their IDs. Once E286 commits, M71-B30 can no longer release the original advance as definitely unapplied. A second transition cannot displace that still-live generation. Original refusal and expiry are already terminal. Only E504 can supersede Deferred or AwaitingAcknowledgement. A late E285 cannot change an earlier decision.

Only an independently read original durable M71 E505 can admit Proposed. Verify the original run, approved definition identity and revision, source and target transition, invoking authority, original operation and predecessor revision against the original M71 reservation. Record exactly one gate generation tied to this same pending transition and original key. Identical replay returns the original protected result. A different request while an affected generation is live cannot mint another gate or token. Only an authorized caller can read the sensitive token reference. No qualified reservation means no admission.

The pinned definition supplies mode, required inputs, allowed actor and any explicit deadline. Auto and full-auto qualify only from the exact currently applicable approved automatic rule or declared override and its required evidence. M76 conformance evidence has its own authority and supplies no approval. Role and task kind definitions are open, versioned declarations. A binding to an assignment must resolve its exact role definition and revision, task kind definition and revision, matching case of that kind and case revision. An assignment-binding acknowledgement, including any separately authorized E332 binding, cannot establish a human workflow decision. Neither machine subscribes to E332.

## Deferred, shown and expressly decided

D-118 separates issuance, presentation and decision. A gate whose declared time has already elapsed can retain observational provenance but cannot become AwaitingAcknowledgement on a late presentation. E286 and `gate_deferred` bind the original unspent token reference and required actor. E506 only records independently verified presentation of the exact token reference and next actions to that required actor. An open token or accepted response does not establish presentation. Show exact Deferred as presentation unestablished and AwaitingAcknowledgement only after verified observation. Both phases can accept an otherwise authorized independent human decision. A presentation racing a decision uses the same protected compare; late observational provenance cannot replace a terminal decision.

A human choice is approved or refused under the exact declaration, after authentication of the actual permitted person, policy, token, pending phase, generation and both current expected revisions. An agent, host or service may carry evidence but cannot serve as the human authority. The taken decision never carries into another transition, generation or run. A qualified acknowledgement or automatic result never moves the phase on its own; M71 compares and commits its exact original phase operation.

## D-117 optional deadline

No default expiry exists. An omitted declaration means an untimed gate. Open and accepted decisions do not depend on optional clock publications. Under an explicit approved rule the owner persists the original deadline in the same gate scope, registers it and records the matched receipt. An unavailable explicit deadline stays unknown and does not behave as untimed. The owning due record must match the exact deadline and original generation. A protected approval or refusal checks that attributed time precedes the declared deadline. An expiry compare tests at or after that deadline and a still-live undecided scope. A late notification does not authorize late approval, and a raw time observation does not emit E507. A deferred gate is neither expired nor rescheduled merely because its parent run is Held.

The [deadline controller](M72-DeadlineClockAuthority.md) owns arm, due and retirement. The configured value is the exact approved absolute RFC 3339 UTC instant at millisecond precision, and the owner samples the configured ix-flow runner UTC clock at that precision. No default timeout is introduced. Only a matching committed outcome can close that exact original timer. Preserve other gate histories and deadlines. Fresh writes compare the authoritative current M71 run/control revision and same E505 reservation together with the exact M72 revision and generation. An original committed cancellation makes fresh presentation, human or automatic decision, deferral and expiry ineligible immediately, even when E504 projection is in flight and the local gate still looks pending. Held with a verified still-live original reservation retains eligibility. Exact replay reads the original recorded result and never re-executes its action.

## Refusal and replay

| Design row | Protected response |
|---|---|
| T02 | A competing live gate request returns an authorized read of the same original live record. No new token. |
| T11 | Exact invalid, foreign, spent or expired token or disallowed actor returns `gate_token_invalid`. Missing evidence remains unknown without writing E287. |
| T14 | Two distinct commands at the same expected run/gate revision cannot both commit. Stale new compares return `state_version_mismatch` and `concurrency_conflict` with current revision. |
| T15/T16 | Exact original E285 use receipt is a read-only projection. A distinct new terminal request is refused. |
| T17 | Exact key and payload replay the original result. Conflicting payload under that key cannot replace it. |

## Existing code and implementation boundary

| T3 §9.7 decision | Pinned source and disposition |
|---|---|
| Keep | `rust/src/runner/advance.rs` preserves the existing deferral envelope and current open gate reference for FR-006. `rust/src/store.rs` preserves version checks and original history. |
| Change after qualification | `rust/src/runner/mod.rs` AckInput and approval code expose caller labels plus token matching. Add the exact authenticated human, original generation, explicit refusal, presentation and declared-expiry authorities. Current `try_advance` records GateAutoAcked for a FullAuto override of declared HITL, which supplies no general executable proof of automatic results. |
| Delete after conformance | Retire independent shortcuts permitting a token and label to imply decision authority once the shared protected compare preserves supported operations and replay. No code deletion is part of this spec. |

## Bounded checks

The native [M72.fsl](M72.fsl) witness covers 1,280 combinations of pending phase, scope, revision, owner receipt, actor, command and declared clock observation, plus concrete competing-decision sequences. It checks no default expiry, the deadline boundary, assignment-only refusal, one-use token outcome and independent presentation. Separate race cases keep the local gate pending after a parent cancellation. They deny all fresh operations at both stale and current cancelled parent revisions, preserve the same gate under a genuine Held reservation, check the configured clock provenance, and preserve untimed decision without a timer. The witness assumes a serialized joint run/gate compare and authenticated clock readings. It does not qualify current provider adapters or token codecs.

### Did I fully develop this?

All nine states are specified. D-117 declares optional owning expiry with no invented default. D-118 declares distinct presentation and human decision with pinned actor scope. Pinned ix-flow `8b15bda8856b24e17db3d54d849aa43f33b35a31` does not establish presentation, refusal, durable gate generations or owning expiry in its current event kinds and acknowledgement surface. Those design paths need later implementation and qualification. The event index owns number allocation and its nested reference codecs remain owner-defined.

## Source row concordance

The numbered adapter inputs remain attributable to their exact owner. Validated commands and original readbacks use typed local inputs. A committed wire receipt is not a fresh mutation request.

| Binding | Design row | From | Input | To | Owning outputs |
|---|---|---|---|---|---|
| M72-B01 | T04 | Proposed | E505 | Open | — |
| M72-B02 | T03 | Proposed | E292 | Open | — |
| M72-B03 | T05 | Proposed | E292 | Proposed | — |
| M72-B04 | T03 | Proposed | E293 | Open | — |
| M72-B05 | T05 | Proposed | E293 | Proposed | — |
| M72-B06 | T03 | Proposed | E289 | Open | — |
| M72-B07 | T05 | Proposed | E289 | Proposed | — |
| M72-B08 | T06 | Open | M72-GateDecision | AutoAcknowledged | E288 |
| M72-B09 | T07 | Open | M72-GateDecision | Deferred | E286 |
| M72-B10 | T08/D-118 | Deferred | M72-GateDecision | AwaitingAcknowledgement | E506 |
| M72-B11 | T09/D-118 | Deferred | M72-GateDecision | Acknowledged | E287 |
| M72-B12 | T10/D-118 | Deferred | M72-GateDecision | Refused | E287 |
| M72-B13 | T13/D-117 | Deferred | M72-GateDeadlineDue | Expired | E507 |
| M72-B14 | T09/D-118 | AwaitingAcknowledgement | M72-GateDecision | Acknowledged | E287 |
| M72-B15 | T10/D-118 | AwaitingAcknowledgement | M72-GateDecision | Refused | E287 |
| M72-B16 | T13/D-117 | AwaitingAcknowledgement | M72-GateDeadlineDue | Expired | E507 |
| M72-B17 | T12 | Proposed | E504 | Superseded | — |
| M72-B18 | T12 | Proposed | E285 | Superseded | — |
| M72-B19 | T12 | Open | E504 | Superseded | — |
| M72-B20 | T12 | Open | E285 | Superseded | — |
| M72-B21 | T12 | Deferred | E504 | Superseded | — |
| M72-B23 | T12 | AwaitingAcknowledgement | E504 | Superseded | — |
| M72-B25 | T15 | Acknowledged | E285 | Acknowledged | — |
| M72-B26 | T15 | AutoAcknowledged | E285 | AutoAcknowledged | — |
