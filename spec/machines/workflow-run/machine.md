---
id: M71
title: "Declared workflow run"
type: state_machine
object: state_machine
relationships:
  - type: consumes
    target: ix://agent-ix/ix-flow/M71-RunInput
  - type: consumes
    target: ix://agent-ix/ix-flow/E288
  - type: consumes
    target: ix://agent-ix/ix-flow/E286
  - type: consumes
    target: ix://agent-ix/ix-flow/E287
  - type: consumes
    target: ix://agent-ix/ix-flow/E507
  - type: consumes
    target: ix://agent-ix/ix-flow/M71-AdvanceReadback
  - type: raises
    target: ix://agent-ix/ix-flow/E284
  - type: raises
    target: ix://agent-ix/ix-flow/E285
  - type: raises
    target: ix://agent-ix/ix-flow/E289
  - type: raises
    target: ix://agent-ix/ix-flow/E290
  - type: raises
    target: ix://agent-ix/ix-flow/E291
  - type: raises
    target: ix://agent-ix/ix-flow/E292
  - type: raises
    target: ix://agent-ix/ix-flow/E293
  - type: raises
    target: ix://agent-ix/ix-flow/E502
  - type: raises
    target: ix://agent-ix/ix-flow/E503
  - type: raises
    target: ix://agent-ix/ix-flow/E504
  - type: raises
    target: ix://agent-ix/ix-flow/E505
operating_contract:
  owner: ix://agent-ix/ix-flow/M71
  subject: ix://agent-ix/ix-flow/M71-RunBinding
  common_contract: ix://agent-ix/dev-team/FR-020
  common_revision: "aba3ce767b18eb268c1bbbb18876d9297d0da7a9"
  initial_state: Created
  terminal_states: [Completed, Cancelled]
  actors:
    - id: run_owner
      authority: ix://agent-ix/ix-flow/M71
    - id: participant
      authority: ix://agent-ix/ix-flow/M71
    - id: trusted_host
      authority: ix://agent-ix/ix-flow/M71
    - id: invoking_controller
      authority: ix://agent-ix/ix-flow/M71
    - id: gate_reader
      authority: ix://agent-ix/ix-flow/M72
  transitions:
    - id: M71-B01
      operation: m71_b01
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: trusted_host
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E292]
    - id: M71-B02
      operation: m71_b02
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: participant
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E290]
    - id: M71-B03
      operation: m71_b03
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: run_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B04
      operation: m71_b04
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: participant
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E290]
    - id: M71-B05
      operation: m71_b05
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: participant
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E291]
    - id: M71-B06
      operation: m71_b06
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: participant
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E293]
    - id: M71-B07
      operation: m71_b07
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: participant
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E290]
    - id: M71-B08
      operation: m71_b08
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: participant
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E291]
    - id: M71-B09
      operation: m71_b09
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: participant
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E293]
    - id: M71-B10
      operation: m71_b10
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: run_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E505]
    - id: M71-B11
      operation: m71_b11
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: run_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B12
      operation: m71_b12
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: participant
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E289]
    - id: M71-B13
      operation: m71_b13
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: participant
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E289]
    - id: M71-B14
      operation: m71_b14
      event: ix://agent-ix/ix-flow/E288
      actor: gate_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B15
      operation: m71_b15
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: run_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E285]
    - id: M71-B16
      operation: m71_b16
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: run_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E285]
    - id: M71-B17
      operation: m71_b17
      event: ix://agent-ix/ix-flow/E286
      actor: gate_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B18
      operation: m71_b18
      event: ix://agent-ix/ix-flow/E287
      actor: gate_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B19
      operation: m71_b19
      event: ix://agent-ix/ix-flow/E287
      actor: gate_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B20
      operation: m71_b20
      event: ix://agent-ix/ix-flow/E507
      actor: gate_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B21
      operation: m71_b21
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: invoking_controller
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E502]
    - id: M71-B22
      operation: m71_b22
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: invoking_controller
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E502]
    - id: M71-B23
      operation: m71_b23
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: invoking_controller
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E502]
    - id: M71-B24
      operation: m71_b24
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: invoking_controller
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E503]
    - id: M71-B25
      operation: m71_b25
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: invoking_controller
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E504]
    - id: M71-B26
      operation: m71_b26
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: invoking_controller
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E504]
    - id: M71-B27
      operation: m71_b27
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: invoking_controller
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E504]
    - id: M71-B28
      operation: m71_b28
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: invoking_controller
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E504]
    - id: M71-B29
      operation: m71_b29
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: invoking_controller
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E504]
    - id: M71-B30
      operation: m71_b30
      event: ix://agent-ix/ix-flow/M71-AdvanceReadback
      actor: run_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B31
      operation: m71_b31
      event: ix://agent-ix/ix-flow/M71-AdvanceReadback
      actor: run_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B32
      operation: m71_b32
      event: ix://agent-ix/ix-flow/M71-AdvanceReadback
      actor: run_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B33
      operation: m71_b33
      event: ix://agent-ix/ix-flow/M71-AdvanceReadback
      actor: run_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B34
      operation: m71_b34
      event: ix://agent-ix/ix-flow/M71-AdvanceReadback
      actor: run_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B35
      operation: m71_b35
      event: ix://agent-ix/ix-flow/M71-AdvanceReadback
      actor: run_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B36
      operation: m71_b36
      event: ix://agent-ix/ix-flow/M71-AdvanceReadback
      actor: run_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B37
      operation: m71_b37
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: trusted_host
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E292]
    - id: M71-B38
      operation: m71_b38
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: participant
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E293]
    - id: M71-B39
      operation: m71_b39
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: participant
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E289]
    - id: M71-B40
      operation: m71_b40
      event: ix://agent-ix/ix-flow/M71-AdvanceReadback
      actor: run_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B41
      operation: m71_b41
      event: ix://agent-ix/ix-flow/M71-AdvanceReadback
      actor: run_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B42
      operation: m71_b42
      event: ix://agent-ix/ix-flow/M71-AdvanceReadback
      actor: run_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B43
      operation: m71_b43
      event: ix://agent-ix/ix-flow/M71-AdvanceReadback
      actor: run_owner
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M71-B44
      operation: m71_b44
      event: ix://agent-ix/ix-flow/M71-RunInput
      actor: invoking_controller
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/ix-flow/E504]
  guards:
    - clause: GSystemSeed
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GItemAdd
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GInitialPhaseReady
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GItemUpdate
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GItemLink
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GAdvanceReady
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GAdvanceMissingInputs
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GAnswersNowComplete
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GAnswersStillIncomplete
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GExactAutomaticGate
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/E288
          authority: ix://agent-ix/ix-flow/M72
      on_unknown: wait-for-evidence
    - clause: GCommitNonterminal
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
      on_unknown: wait-for-evidence
    - clause: GCommitTerminal
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
      on_unknown: wait-for-evidence
    - clause: GExactGateDeferred
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/E286
          authority: ix://agent-ix/ix-flow/M72
      on_unknown: wait-for-evidence
    - clause: GExactHumanApproval
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/E287
          authority: ix://agent-ix/ix-flow/M72
      on_unknown: wait-for-evidence
    - clause: GExactHumanRefusal
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/E287
          authority: ix://agent-ix/ix-flow/M72
      on_unknown: wait-for-evidence
    - clause: GExactGateExpiry
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/E507
          authority: ix://agent-ix/ix-flow/M72
      on_unknown: wait-for-evidence
    - clause: GHoldQualified
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunControlPolicy
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GResumeQualified
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunControlPolicy
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GCancelQualified
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-RunControlPolicy
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GOriginalDefinitelyNotApplied
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-AdvanceReadback
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GOriginalDeferred
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-AdvanceReadback
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GOriginalGateReady
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-AdvanceReadback
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GOriginalCommittedNonterminal
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-AdvanceReadback
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GOriginalCommittedTerminal
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunBinding
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M71-AdvanceReadback
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
    - clause: GProposedSystemSeed
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
      on_unknown: wait-for-evidence
    - clause: GProposedItemLink
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
      on_unknown: wait-for-evidence
    - clause: GProposedAnswer
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
      on_unknown: wait-for-evidence
    - clause: GOriginalRefusedAfterResume
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-AdvanceReadback
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
      on_unknown: wait-for-evidence
    - clause: GOriginalExpiredAfterResume
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-AdvanceReadback
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
      on_unknown: wait-for-evidence
    - clause: GUnobservedOriginalRefusal
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-AdvanceReadback
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
      on_unknown: wait-for-evidence
    - clause: GUnobservedOriginalExpiry
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-AdvanceReadback
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
      on_unknown: wait-for-evidence
    - clause: GCancelUnappliedProposedAdvance
      evidence:
        - fact: ix://agent-ix/ix-flow/M71-RunInput
          authority: ix://agent-ix/ix-flow/M71
        - fact: ix://agent-ix/ix-flow/M72-GateBinding
          authority: ix://agent-ix/ix-flow/M72
        - fact: ix://agent-ix/ix-flow/M71-RunControlPolicy
          authority: ix://agent-ix/ix-flow/M71
      on_unknown: wait-for-evidence
  clocks: []
---
# [M71] Declared workflow run

I-53 SWM-1625. ix-flow owns this lifecycle and the exact protected comparisons below. FR-020 binds the common authority, clock, evidence and replay discipline.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| qualified_SystemSeed | Boolean | 0..1 | |
| qualified_ItemAdd | Boolean | 0..1 | |
| qualified_InitialPhaseReady | Boolean | 0..1 | |
| qualified_ItemUpdate | Boolean | 0..1 | |
| qualified_ItemLink | Boolean | 0..1 | |
| qualified_AdvanceReady | Boolean | 0..1 | |
| qualified_AdvanceMissingInputs | Boolean | 0..1 | |
| qualified_AnswersNowComplete | Boolean | 0..1 | |
| qualified_AnswersStillIncomplete | Boolean | 0..1 | |
| qualified_ExactAutomaticGate | Boolean | 0..1 | |
| qualified_CommitNonterminal | Boolean | 0..1 | |
| qualified_CommitTerminal | Boolean | 0..1 | |
| qualified_ExactGateDeferred | Boolean | 0..1 | |
| qualified_ExactHumanApproval | Boolean | 0..1 | |
| qualified_ExactHumanRefusal | Boolean | 0..1 | |
| qualified_ExactGateExpiry | Boolean | 0..1 | |
| qualified_HoldQualified | Boolean | 0..1 | |
| qualified_ResumeQualified | Boolean | 0..1 | |
| qualified_CancelQualified | Boolean | 0..1 | |
| qualified_OriginalDefinitelyNotApplied | Boolean | 0..1 | |
| qualified_OriginalDeferred | Boolean | 0..1 | |
| qualified_OriginalGateReady | Boolean | 0..1 | |
| qualified_OriginalCommittedNonterminal | Boolean | 0..1 | |
| qualified_OriginalCommittedTerminal | Boolean | 0..1 | |
| qualified_ProposedSystemSeed | Boolean | 0..1 | |
| qualified_ProposedItemLink | Boolean | 0..1 | |
| qualified_ProposedAnswer | Boolean | 0..1 | |
| qualified_OriginalRefusedAfterResume | Boolean | 0..1 | |
| qualified_OriginalExpiredAfterResume | Boolean | 0..1 | |
| qualified_UnobservedOriginalRefusal | Boolean | 0..1 | |
| qualified_UnobservedOriginalExpiry | Boolean | 0..1 | |
| qualified_CancelUnappliedProposedAdvance | Boolean | 0..1 | |

## Invariants

Every guard uses the same authenticated, exact protected subject revision and evidence cut. Its qualified field is absent when required evidence remains unknown. Evaluate disjoint command, outcome and source/scope discriminators first. A positively qualified discriminator makes proven incompatible branches false. Unknown evidence for the applicable branch does not establish a different branch or allow a fallback write. All external owners retain their original events, receipts and effects.

### GSystemSeed

Exact trusted host under the pinned definition and scope supplies the original system-owned seed at the expected run revision.

```filament
self.qualified_SystemSeed = true
```

### GItemAdd

Exact Add operation, active declared participant, allowed item or relationship kind, same current run and expected revision.

```filament
self.qualified_ItemAdd = true
```

### GInitialPhaseReady

The durable initial run and definition bind an authorized activation without required bootstrap items, and the current revision remains exact.

```filament
self.qualified_InitialPhaseReady = true
```

### GItemUpdate

Exact Update operation, active declared participant, allowed item or relationship kind, same current run and expected revision.

```filament
self.qualified_ItemUpdate = true
```

### GItemLink

Exact Link operation, active declared participant, allowed item or relationship kind, same current run and expected revision.

```filament
self.qualified_ItemLink = true
```

### GAdvanceReady

The request exactly names the current run, source/target declared transition, governing definition and authority, current before revision and original key. All applicable required fields and invariants are verified; no exact pending advance is still owned.

```filament
self.qualified_AdvanceReady = true
```

### GAdvanceMissingInputs

Same positively authorized exact transition and expected revision, with a verified list of missing declared inputs and no original open advancement.

```filament
self.qualified_AdvanceMissingInputs = true
```

### GAnswersNowComplete

The original answer request, interview/question identities, declared participant and expected revision match. Evaluation of the proposed persisted answers verifies complete applicable readiness for the same transition.

```filament
self.qualified_AnswersNowComplete = true
```

### GAnswersStillIncomplete

The exact authorized answer mutation qualifies at the same revision and a positive evaluation reports outstanding applicable required fields.

```filament
self.qualified_AnswersStillIncomplete = true
```

### GExactAutomaticGate

Read the original terminal M72 automatic decision for the same pending reservation, transition, definition, run and gate generation.

```filament
self.qualified_ExactAutomaticGate = true
```

### GCommitNonterminal

Original journaled E505 and exact current protected run revision match an independently committed same-generation Acknowledged (approved E287) or AutoAcknowledged (E288) receipt. Refused, Expired, Superseded, raw signals and unknown results supply no phase authority. The exact permitted, still-current transition's target is verified nonterminal and execution evidence is complete.

```filament
self.qualified_CommitNonterminal = true
```

### GCommitTerminal

The exact original E505 and current run/control revision match an independently committed same-generation Acknowledged (approved E287) or AutoAcknowledged (E288) receipt. The pinned target is terminal. Refused, Expired, Superseded and unknown results cannot authorize this commit.

```filament
self.qualified_CommitTerminal = true
```

### GExactGateDeferred

Original M72 decision is HITL Deferred on the same original E505, live generation and pending phase. Compare the authoritative current M72 gate revision before using the original E286; a committed refusal or expiry selects its original settlement instead. Returning a result requires scoped token-reference access.

```filament
self.qualified_ExactGateDeferred = true
```

### GExactHumanApproval

Independently read M72's exact original authorized, committed human approval for the same original advance, pending transition and gate generation.

```filament
self.qualified_ExactHumanApproval = true
```

### GExactHumanRefusal

Independently read M72's exact original committed refusal for this original pending generation and scope.

```filament
self.qualified_ExactHumanRefusal = true
```

### GExactGateExpiry

Independently read M72's exact committed expiry of this original still-pending gate. Bind its original deadline and policy, not local elapsed time alone.

```filament
self.qualified_ExactGateExpiry = true
```

### GHoldQualified

The governing owner verified this capability and explicitly approved it. Authentic original invoking authority or authorized person supplies exact current run, reason, scoped resume condition and compare revision.

```filament
self.qualified_HoldQualified = true
```

### GResumeQualified

The verified supported capability, same owner or declared scoped delegate, exact original hold and satisfied resume condition agree under current protected revision.

```filament
self.qualified_ResumeQualified = true
```

### GCancelQualified

The capability is verified and approved, exact invoking authority is current, the original reason and expected revision match, and outstanding custody is resolved or retained by named owner with a qualified cancellation disposition.

```filament
self.qualified_CancelQualified = true
```

### GOriginalDefinitelyNotApplied

Exact own E505 and complete original authoritative log positively prove no phase or deferral commit. No gate outcome or original effect can still apply. The current revision and original reserved operation match.

```filament
self.qualified_OriginalDefinitelyNotApplied = true
```

### GOriginalDeferred

During Advancing recovery or after qualified resume, read the same original pending reservation and exact original committed M72 deferral with its still-live generation. No newer advance may exist. Recheck the owning M72 gate revision under the original comparison; a settled refusal or expiry makes this deferral branch false.

```filament
self.qualified_OriginalDeferred = true
```

### GOriginalGateReady

During Advancing recovery or after qualified resume, read the exact original reservation and applicable terminal M72 approval or automatic result. The original phase is not yet committed and there is no competing or replacement reservation.

```filament
self.qualified_OriginalGateReady = true
```

### GOriginalCommittedNonterminal

Complete exact original log yields the original E285, successor revision and nonterminal phase receipt.

```filament
self.qualified_OriginalCommittedNonterminal = true
```

### GOriginalCommittedTerminal

Complete exact original log yields the original E285, successor revision and terminal phase receipt.

```filament
self.qualified_OriginalCommittedTerminal = true
```

### GProposedSystemSeed

Exact approved host seed for a declared missing prerequisite of this same currently Proposed gate and original E505. The exact current run/gate evidence and expected run revision match the same original reservation.

```filament
self.qualified_ProposedSystemSeed = true
```

### GProposedItemLink

Exact authorized declared item-link for a missing prerequisite of this same currently Proposed gate and original E505. The exact current run/gate evidence and expected run revision match the same original reservation.

```filament
self.qualified_ProposedItemLink = true
```

### GProposedAnswer

Exact authorized interview answers for a declared missing prerequisite of this same currently Proposed gate and original E505. The exact current run/gate evidence and expected run revision match the same original reservation.

```filament
self.qualified_ProposedAnswer = true
```

### GOriginalRefusedAfterResume

Verified the original committed M72 refusal is for the exact pending original generation of the just-resumed run, and no newer active reservation exists.

```filament
self.qualified_OriginalRefusedAfterResume = true
```

### GOriginalExpiredAfterResume

Verified the original committed M72 expiry is for the exact pending original generation of the just-resumed run, and no newer active reservation exists.

```filament
self.qualified_OriginalExpiredAfterResume = true
```

### GUnobservedOriginalRefusal

The same E505 reservation is still the current Advancing operation at the expected run revision. Read M72's exact historical E286 and committed E287 refusal for that same run, transition and gate generation. The original phase is unapplied and all relevant effect custody is reconciled. A current live gate is unnecessary. Unknown, conflicting or foreign records cannot select this outcome.

```filament
self.qualified_UnobservedOriginalRefusal = true
```

### GUnobservedOriginalExpiry

The same E505 reservation is still current at the expected Advancing revision. Read M72's exact historical E286 and committed E507 expiry for that same run, transition and generation, with its governing deadline receipt. The original phase is unapplied and all relevant effect custody is reconciled. Elapsed time or a missing live gate alone is insufficient.

```filament
self.qualified_UnobservedOriginalExpiry = true
```

### GCancelUnappliedProposedAdvance

The original cancellation key, authenticated invocation authority, verified enabled run-control capability and exact current run revision match. Independently prove the exact E505 reservation is unapplied, the same M72 generation is still Proposed and positively blocked on a declared prerequisite, and all named original effect scopes are reconciled. A missing prerequisite is compatible with cancellation. A possible late or unknown external commit, unresolved custody or different gate revision holds.

```filament
self.qualified_CancelUnappliedProposedAdvance = true
```

## Operations

### m71_b01

Store the exact item and activation at the protected compare.

Pre: GSystemSeed

### m71_b02

Commit one item addition.

Pre: GItemAdd

### m71_b03

Activate without fabricating an item, gate receipt or phase advance. This covers the source diagram's no-bootstrap first advance.

Pre: GInitialPhaseReady

### m71_b04

Store a new declared item and journal the original successful outcome exactly once.

Pre: GItemAdd

### m71_b05

Store a protected item mutation and journal the original successful outcome exactly once.

Pre: GItemUpdate

### m71_b06

Store the declared relationship between the two exact scoped items and journal the original successful outcome exactly once.

Pre: GItemLink

### m71_b07

Store a new declared item and journal the original successful outcome exactly once.

Pre: GItemAdd

### m71_b08

Store a protected item mutation and journal the original successful outcome exactly once.

Pre: GItemUpdate

### m71_b09

Store the declared relationship between the two exact scoped items and journal the original successful outcome exactly once.

Pre: GItemLink

### m71_b10

Atomically reserve the original operation and journal E505 before processing any gate. Read back that same reservation on replay. The declared phase has not moved.

Pre: GAdvanceReady

### m71_b11

Record the scoped input obligation and exact missing fields. Do not reserve a gate or journal E505.

Pre: GAdvanceMissingInputs

### m71_b12

Commit the exact answers and discharge this original input obligation.

Pre: GAnswersNowComplete

### m71_b13

Commit the answers and retain the same obligation with the verified still-missing fields.

Pre: GAnswersStillIncomplete

### m71_b14

Retain the original automatic receipt. Use the separate owning phase-commit compare; the readback creates no phase receipt.

Pre: GExactAutomaticGate

### m71_b15

Commit new phase and successor revision, account for the same gate as used, and journal the original E285 once. Preserve effect provenance.

Pre: GCommitNonterminal

### m71_b16

Atomically commit the final phase, original E285 and terminal run receipt. Return the original run, phase and gate receipts to the invoking authority.

Pre: GCommitTerminal

### m71_b17

Bind the original deferred receipt and return gate_deferred without allocating any other token.

Pre: GExactGateDeferred

### m71_b18

Bind the original approval. The next owning advance compares and commits E285. No raw token or label authorizes phase mutation.

Pre: GExactHumanApproval

### m71_b19

Account for the refused original attempt. Preserve the current phase and original refusal receipt.

Pre: GExactHumanRefusal

### m71_b20

Account for the expired original attempt. Any new advance requires a new authorized reservation and gate identity.

Pre: GExactGateExpiry

### m71_b21

Commit original hold and its E502. Retain any input, gate, deadline or original receipt without changing its owner.

Pre: GHoldQualified

### m71_b22

Commit original hold and its E502. Retain any input, gate, deadline or original receipt without changing its owner.

Pre: GHoldQualified

### m71_b23

Commit original hold and its E502. Retain any input, gate, deadline or original receipt without changing its owner.

Pre: GHoldQualified

### m71_b24

Commit original E503 and retain readback linkage to any exact original unresolved gate or advance. The next operation recovers that same binding before accepting a replacement.

Pre: GResumeQualified

### m71_b25

Commit cancellation and original E504. Disable new acknowledgement/admission for this run in the shared compare. M72 accounts for its exact pending gate independently using the same cancellation receipt.

Pre: GCancelQualified

### m71_b26

Commit cancellation and original E504. Disable new acknowledgement/admission for this run in the shared compare. M72 accounts for its exact pending gate independently using the same cancellation receipt.

Pre: GCancelQualified

### m71_b27

Commit cancellation and original E504. Disable new acknowledgement/admission for this run in the shared compare. M72 accounts for its exact pending gate independently using the same cancellation receipt.

Pre: GCancelQualified

### m71_b28

Commit cancellation and original E504. Disable new acknowledgement/admission for this run in the shared compare. M72 accounts for its exact pending gate independently using the same cancellation receipt.

Pre: GCancelQualified

### m71_b29

Commit cancellation and original E504. Disable new acknowledgement/admission for this run in the shared compare. M72 accounts for its exact pending gate independently using the same cancellation receipt.

Pre: GCancelQualified

### m71_b30

Settle the original journaled advance as unapplied before releasing it. Preserve the original receipt, do not reconstruct a missing transition. A new command needs separate authority.

Pre: GOriginalDefinitelyNotApplied

### m71_b31

Project the original deferred result and token reference according to scope. No second gate or output.

Pre: GOriginalDeferred

### m71_b32

Recover only the original advance and re-evaluate its pending compare at the current revision. No replacement reservation or phase publication in this readback.

Pre: GOriginalGateReady

### m71_b33

Project the original commit. A recovered result is never a new phase write.

Pre: GOriginalCommittedNonterminal

### m71_b34

Project the original terminal result. Do not reissue the event or repeat an effect.

Pre: GOriginalCommittedTerminal

### m71_b35

Return to the original outstanding gate without a new E505/E286 or timer.

Pre: GOriginalDeferred

### m71_b36

Recover the same original pending compare. No second durable intent.

Pre: GOriginalGateReady

### m71_b37

Commit the original seed input once without changing the declared phase, releasing the reservation, issuing a new gate or rechecking a replacement advance. The original accepted item/answer evidence can re-evaluate this gate under M72.

Pre: GProposedSystemSeed

### m71_b38

Commit the original link input once without changing the declared phase, releasing the reservation, issuing a new gate or rechecking a replacement advance. The original accepted item/answer evidence can re-evaluate this gate under M72.

Pre: GProposedItemLink

### m71_b39

Commit the original answer input once without changing the declared phase, releasing the reservation, issuing a new gate or rechecking a replacement advance. The original accepted item/answer evidence can re-evaluate this gate under M72.

Pre: GProposedAnswer

### m71_b40

Settle the original refused pending outcome and preserve its receipt. The current declared phase remains. No gate, timer or phase output is generated.

Pre: GOriginalRefusedAfterResume

### m71_b41

Settle the original expired pending outcome and preserve its receipt. The current declared phase remains. No gate, timer or phase output is generated.

Pre: GOriginalExpiredAfterResume

### m71_b42

Record settlement of the original reservation against its committed refusal and keep its original source phase, identities and receipts. Release only the matched advancing slot. No intermediate AwaitingGate, provider call, reissued gate or new wire event.

Pre: GUnobservedOriginalRefusal

### m71_b43

Record settlement of the original reservation against its committed expiry and keep its original source phase, identities and receipts. Release only the matched advancing slot. No intermediate AwaitingGate, provider call, reissued gate or new wire event.

Pre: GUnobservedOriginalExpiry

### m71_b44

Compare the original E505, run/control revision and exact current Proposed gate generation/revision under the shared fence. Commit cancellation, bar any later original phase or gate mutation, retain all named obligations and original receipts, and journal one E504 with the cancellation. The M72 owner projects the same E504 to Superseded. Exact replay reads the original result without redispatching, publishing twice or settling another gate.

Pre: GCancelUnappliedProposedAdvance

## States

| State | Description |
|---|---|
| Created | Admitted original run and initial declared phase are durably stored. |
| Active | The run has a current phase and can evaluate a declared mutation or advance. |
| AwaitingInput | The exact requested transition has verified outstanding required inputs. |
| Advancing | The original phase advance is reserved and journaled. Its phase has not necessarily moved. |
| AwaitingGate | The original pending advance holds one identified live gate generation. |
| Held | An authoritative, scoped hold retains original input, gate and effect evidence. |
| Completed | The original local run reached a terminal phase by a committed phase advance. |
| Cancelled | The provisionally declared protected cancellation has committed and prevents later activity. |

## Transitions

| From | To | Trigger | Guard | Emits |
|---|---|---|---|---|
| Created | Active | m71_b01 | GSystemSeed | |
| Created | Active | m71_b02 | GItemAdd | |
| Created | Active | m71_b03 | GInitialPhaseReady | |
| Active | Active | m71_b04 | GItemAdd | |
| Active | Active | m71_b05 | GItemUpdate | |
| Active | Active | m71_b06 | GItemLink | |
| AwaitingInput | AwaitingInput | m71_b07 | GItemAdd | |
| AwaitingInput | AwaitingInput | m71_b08 | GItemUpdate | |
| AwaitingInput | AwaitingInput | m71_b09 | GItemLink | |
| Active | Advancing | m71_b10 | GAdvanceReady | |
| Active | AwaitingInput | m71_b11 | GAdvanceMissingInputs | |
| AwaitingInput | Active | m71_b12 | GAnswersNowComplete | |
| AwaitingInput | AwaitingInput | m71_b13 | GAnswersStillIncomplete | |
| Advancing | Advancing | m71_b14 | GExactAutomaticGate | |
| Advancing | Active | m71_b15 | GCommitNonterminal | |
| Advancing | Completed | m71_b16 | GCommitTerminal | |
| Advancing | AwaitingGate | m71_b17 | GExactGateDeferred | |
| AwaitingGate | Advancing | m71_b18 | GExactHumanApproval | |
| AwaitingGate | Active | m71_b19 | GExactHumanRefusal | |
| AwaitingGate | Active | m71_b20 | GExactGateExpiry | |
| Active | Held | m71_b21 | GHoldQualified | |
| AwaitingInput | Held | m71_b22 | GHoldQualified | |
| AwaitingGate | Held | m71_b23 | GHoldQualified | |
| Held | Active | m71_b24 | GResumeQualified | |
| Created | Cancelled | m71_b25 | GCancelQualified | |
| Active | Cancelled | m71_b26 | GCancelQualified | |
| AwaitingInput | Cancelled | m71_b27 | GCancelQualified | |
| AwaitingGate | Cancelled | m71_b28 | GCancelQualified | |
| Held | Cancelled | m71_b29 | GCancelQualified | |
| Advancing | Active | m71_b30 | GOriginalDefinitelyNotApplied | |
| Advancing | AwaitingGate | m71_b31 | GOriginalDeferred | |
| Advancing | Advancing | m71_b32 | GOriginalGateReady | |
| Advancing | Active | m71_b33 | GOriginalCommittedNonterminal | |
| Advancing | Completed | m71_b34 | GOriginalCommittedTerminal | |
| Active | AwaitingGate | m71_b35 | GOriginalDeferred | |
| Active | Advancing | m71_b36 | GOriginalGateReady | |
| Advancing | Advancing | m71_b37 | GProposedSystemSeed | |
| Advancing | Advancing | m71_b38 | GProposedItemLink | |
| Advancing | Advancing | m71_b39 | GProposedAnswer | |
| Active | Active | m71_b40 | GOriginalRefusedAfterResume | |
| Active | Active | m71_b41 | GOriginalExpiredAfterResume | |
| Advancing | Active | m71_b42 | GUnobservedOriginalRefusal | |
| Advancing | Active | m71_b43 | GUnobservedOriginalExpiry | |
| Advancing | Cancelled | m71_b44 | GCancelUnappliedProposedAdvance | |

## State diagram

```mermaid
stateDiagram-v2
    [*] --> Created
    Created --> Active
    Active --> Advancing
    Active --> AwaitingInput
    AwaitingInput --> Active
    Advancing --> Active
    Advancing --> Cancelled
    Advancing --> Completed
    Advancing --> AwaitingGate
    AwaitingGate --> Advancing
    AwaitingGate --> Active
    Active --> Held
    AwaitingInput --> Held
    AwaitingGate --> Held
    Held --> Active
    Created --> Cancelled
    Active --> Cancelled
    AwaitingInput --> Cancelled
    AwaitingGate --> Cancelled
    Held --> Cancelled
    Active --> AwaitingGate
    Completed --> [*]
    Cancelled --> [*]
```

## Admission, identity and authority

A Board-invoked subordinate run binds the immutable Board effect intent and approved invoking authority, exact definition identity and revision, declared starting phase, principal, run identity, original request key and original run revision. Read `M71-RunBinding` before evaluating any mutation. Admission validates the definition and allowed invocation scope, compares uniqueness by original key and run identity, then atomically writes Created and one E284 with the genesis log record. An unknown definition or unauthorized or distinct conflicting invocation records a refusal without an admission. Replay returns the original typed result.

User-defined workflow phases, transitions, item kinds, required fields, principal capabilities, role definitions and task kind definitions are versioned data. An assignment-backed invocation compares exact role definition/revision, task kind definition/revision, case of that kind and case revision with the authoritative assignment. A generic human/agent/service classification has no authority without the applicable approved declaration. Workflow code cannot drive or reclassify the factory's lifecycle. M29 and Board own role-turn authority, M68 owns its initiating duty and lateness, M70 owns assurance acceptance. They may read scoped run receipts. None is inferred from a flow's phase label, gate fact or token. No E332 assignment-binding signal constitutes a workflow decision.

Each accepted mutation takes one versioned compare-and-commit on the current run and original key. Retain original occurrence and payload, durable predecessor, resulting run revision and outcome. FR-013 existing log-integrity checks remain in scope. A broken persisted chain or unknown/truncated readback leaves the run unqualified and preserves evidence. On lost response or interruption, read exactly the logged original key and disposition. Exact replay returns the prior outcome; foreign payload on the same key is a conflict. A competing new command expecting the old revision receives `state_version_mismatch`/`concurrency_conflict`. No event is a licence to repeat an outside effect. Any declared protected effect is mediated by its own owner with exact intent, receipts and reconciliation under FR-020. These machine rows perform local writes or readback and do not dispatch provider or artifact-generation effects themselves.

## Advancing and original recovery

D-116 makes E505 an owning fact after a verified original reservation and before M72 processes any gate. The caller's expected revision in E505 refers to the predecessor. Resume and recovery compare the original before/after revision chain and protected advancing identity, together with the current revision the operation will compare. Known no-E285 history is insufficient to conclude no gate activity. Earlier E285 or E286 is used only when it names the exact original pending operation and observed durable revision. An explicit incomplete or potentially late read leaves the current reservation and original gate custody unchanged. An absent E505 never licenses reconstruction of an unrecorded command. A matching known gate terminal failure or expiry can be read back from its original receipt even while Held. On the qualified resume, account for that original pending outcome without using it to advance. A verified original pending or approved generation takes the relevant recovery row before accepting any new advancing key.

If M72 refuses or expires after committing E286 but before M71 observes deferral, read back the original E286 and matched final E287 or E507 under the same pending E505. Settle the unapplied original directly from Advancing and keep its source phase, identities and receipts. A stale deferral cannot re-open that generation. If M72 is still Proposed and verified blocked on input, D-115 cancellation can fence the same positively unapplied reservation before the prerequisite is satisfied. Only an enabled owner-approved capability and independently reconciled effect scopes qualify. Missing or unresolved custody holds.

If a still-Proposed gate needs declared supplemental data, only the specifically required authorized seed, link or answer can be accepted while the original advance remains reserved. The new run revision retains its predecessor/advance binding. The phase guard rechecks the current resulting revision and never treats E505's predecessor as a fresh comparison after that write.

M72 owns the gate, presentation, one-time decision and optional deadline. A qualified automatic rule, exact eligible human approval, or original committed receipt never substitutes for a fresh matching phase-revision compare. A held run can retain a live gate and its deadline. M72's independently valid human response can be observed against the same original pending run transition, but neither it nor an expiry advances a Held run. The parent lifecycle fences acknowledgements after exact cancellation even before the cancellation projection reaches the gate. Explicit data for a terminal phase comes from the pinned definition; this state machine does not hardcode business-phase names.

## Clocks

M71 owns no timer. It consumes exact M72 E507 for an original independently expired gate. M68's duty owns any declared run-lateness policy and its original E248. M71 neither subscribes to E248 nor invents inactivity or recovery timeout. Unresolved custody has no clock-derived conclusion.

## Refusal, replay and recovery evidence

| Source row | Required outcome |
|---|---|
| T02 | Unknown or invalid definition or denied admission returns the typed refusal before any E284. Same original key reads its current receipt. |
| T07 | An affirmatively undeclared transition returns `transition_not_found`. An unaffected unknown fact stays unknown. |
| T08/T10 | Only the complete verified missing-field listing selects the partial branch. Unknown evaluation cannot masquerade as missing or complete. |
| T17 | Raw invalid token, stale generation or forbidden actor is refused by M72 without E287. M71 advances only from a qualified committed receipt. |
| T19–T21 | Return the exact [typed FR-011 run control refusal](M71-RunControlRefusal.md) for unsupported capability, denied or unverifiable authority, stale revision, inapplicable control or pending custody. The pinned #57 implementation is unsupported for each authorized control. The refusal ledger retains the original outcome and has no E502/E503/E504 publication. |
| T22 | A competing write at the predecessor revision returns current revision and original outcomes without acquiring another slot. |
| T24/T25 | Original key and identical payload replay the original result. Stale/revised input, a distinct terminal request or a payload conflict writes no effect or event. |

## Existing code and implementation boundary

| T3 §9.7 decision | Pinned source and disposition |
|---|---|
| Keep | `rust/src/runner/create.rs`, `rust/src/runner/gates.rs` phase selection and invariants, `rust/src/store.rs` compare-and-save, `rust/src/event.rs` current event spelling and FR-013 verified log. Preserve supported FR-003/005/006/007/009/013/014/017/019/020/021 behavior. |
| Change after qualification | `rust/src/runner/advance.rs` reads existing deferred gates, commits phase or deferral directly and has no durable intermediate E505. D-116 requires an original reservation and restart readback. The incumbent artifact rendering before the phase write is not evidence of a protected idempotent provider effect. |
| Delete after conformance | Remove redundant phase/gate decision paths that can bypass the qualified shared compare only after equivalent supported behavior is proven. No file-level deletion is proposed or made by this specification. |

## Bounded checks

The native [M71.fsl](M71.fsl) witness covers original reservation and replay, competing revisions, terminal phase commit, and 48 original recovery evidence combinations plus eight supported/authorized/custody combinations for D-115. The refusal witness distinguishes every typed control refusal across hold, resume and cancel and checks that exact replay still returns its original result after prerequisites change. It checks that a settled unapplied advance can admit a separately authorized fresh operation, while an absent journal or uncertain custody cannot authorize replacement. The ordering witness covers terminal refusal and expiry before the first observed deferral, late historical deferral, the final and nonfinal approval-only partition, and fenced Proposed cancellation against stale revision and adverse or unknown custody. It checks that the original cancellation key replays without publication. The original log and serialization are modeled as trusted checked inputs. This is not proof of the pinned Rust engine's crash recovery.

### Did I fully develop this?

The specified eight states include Held and Cancelled provisionally under D-115. The ix-flow owner must verify or later implement each capability and bind its evidence in [the run-control policy](M71-RunControlPolicy.md) before the invoking controller can enable it. Pinned `rust/src/cli.rs`, `rust/src/runner/mod.rs` and the ten kinds in `rust/src/event.rs` supply no hold, resume or cancel contract at `8b15bda8856b24e17db3d54d849aa43f33b35a31`. This covers their design scope and does not qualify the current engine. D-116's journal shape is declared and the implementation remains separate. Dated owner decisions and approval remain in the shared register.

## Source row concordance

The numbered adapter inputs remain attributable to their exact owner. Validated commands and original readbacks use typed local inputs. A committed wire receipt is not a fresh mutation request.

| Binding | Design row | From | Input | To | Owning outputs |
|---|---|---|---|---|---|
| M71-B01 | T03 | Created | M71-RunInput | Active | E292 |
| M71-B02 | T04 | Created | M71-RunInput | Active | E290 |
| M71-B03 | T03/T04 | Created | M71-RunInput | Active | — |
| M71-B04 | T05 | Active | M71-RunInput | Active | E290 |
| M71-B05 | T05 | Active | M71-RunInput | Active | E291 |
| M71-B06 | T05 | Active | M71-RunInput | Active | E293 |
| M71-B07 | T05 | AwaitingInput | M71-RunInput | AwaitingInput | E290 |
| M71-B08 | T05 | AwaitingInput | M71-RunInput | AwaitingInput | E291 |
| M71-B09 | T05 | AwaitingInput | M71-RunInput | AwaitingInput | E293 |
| M71-B10 | T06/D-116 | Active | M71-RunInput | Advancing | E505 |
| M71-B11 | T08 | Active | M71-RunInput | AwaitingInput | — |
| M71-B12 | T09 | AwaitingInput | M71-RunInput | Active | E289 |
| M71-B13 | T10 | AwaitingInput | M71-RunInput | AwaitingInput | E289 |
| M71-B14 | T11 | Advancing | E288 | Advancing | — |
| M71-B15 | T12 | Advancing | M71-RunInput | Active | E285 |
| M71-B16 | T13 | Advancing | M71-RunInput | Completed | E285 |
| M71-B17 | T14 | Advancing | E286 | AwaitingGate | — |
| M71-B18 | T15 | AwaitingGate | E287 | Advancing | — |
| M71-B19 | T16 | AwaitingGate | E287 | Active | — |
| M71-B20 | T18 | AwaitingGate | E507 | Active | — |
| M71-B21 | T19/D-115 | Active | M71-RunInput | Held | E502 |
| M71-B22 | T19/D-115 | AwaitingInput | M71-RunInput | Held | E502 |
| M71-B23 | T19/D-115 | AwaitingGate | M71-RunInput | Held | E502 |
| M71-B24 | T20/D-115 | Held | M71-RunInput | Active | E503 |
| M71-B25 | T21/D-115 | Created | M71-RunInput | Cancelled | E504 |
| M71-B26 | T21/D-115 | Active | M71-RunInput | Cancelled | E504 |
| M71-B27 | T21/D-115 | AwaitingInput | M71-RunInput | Cancelled | E504 |
| M71-B28 | T21/D-115 | AwaitingGate | M71-RunInput | Cancelled | E504 |
| M71-B29 | T21/D-115 | Held | M71-RunInput | Cancelled | E504 |
| M71-B30 | T23/D-116 | Advancing | M71-AdvanceReadback | Active | — |
| M71-B31 | T23/D-116 | Advancing | M71-AdvanceReadback | AwaitingGate | — |
| M71-B32 | T23/D-116 | Advancing | M71-AdvanceReadback | Advancing | — |
| M71-B33 | T23/D-116 | Advancing | M71-AdvanceReadback | Active | — |
| M71-B34 | T23/D-116 | Advancing | M71-AdvanceReadback | Completed | — |
| M71-B35 | T20/T23 | Active | M71-AdvanceReadback | AwaitingGate | — |
| M71-B36 | T20/T23 | Active | M71-AdvanceReadback | Advancing | — |
| M71-B37 | M72-T03 handoff | Advancing | M71-RunInput | Advancing | E292 |
| M71-B38 | M72-T03 handoff | Advancing | M71-RunInput | Advancing | E293 |
| M71-B39 | M72-T03 handoff | Advancing | M71-RunInput | Advancing | E289 |
| M71-B40 | T20/T23 | Active | M71-AdvanceReadback | Active | — |
| M71-B41 | T20/T23 | Active | M71-AdvanceReadback | Active | — |
| M71-B42 | T16/T23 | Advancing | M71-AdvanceReadback | Active | — |
| M71-B43 | T18/T23 | Advancing | M71-AdvanceReadback | Active | — |
| M71-B44 | T21/D-115 | Advancing | M71-RunInput | Cancelled | E504 |
