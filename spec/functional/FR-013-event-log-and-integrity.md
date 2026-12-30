---
id: FR-013
title: "Event log and integrity"
type: FR
relationships:
  - target: "ix://agent-ix/ix-flow/US-004"
    type: "implements"
---

# FR-013: Event log and integrity

## Description

Each run SHALL maintain an append-only list of events. Each event's hash SHALL
be the SHA-256 over the canonical JSON of `{id, ts, actor, kind, payload,
prevHash}`. The first event's `prevHash` SHALL be `GENESIS_HASH` (64 zeros),
and each subsequent event's `prevHash` SHALL be the prior event's hash.

The `verify <run-id>` command SHALL run `verifyChain` and SHALL report the
chain as intact, or SHALL report the index of the first break when a link or
hash mismatches. Hashing SHALL use canonical JSON with sorted keys so that it is
deterministic.

An intact chain says nothing about the run beside it: its phase, gates, items
and answers could be edited by hand and the chain would still be whole. The last
event of each change SHALL therefore carry `stateHash` in its payload: the
SHA-256 over the canonical JSON of the whole run file as that change leaves it,
without `events`. `verify` SHALL compare the run with the `stateHash` of its last
event and SHALL report one of:

- the run is as its last event recorded it;
- the run was changed outside ix-flow, with the index of the last event before
  the change. A log whose last events were cut off reads this way too. The
  command then exits with the status of a broken chain;
- the run is not covered, because no event of it carries a `stateHash`, as in a
  run of an older ix-flow. `verify` SHALL then still compare the phase with the
  last `phase.advanced` event.

Every change ends with an event that carries `stateHash`. A log that holds one
and whose last event has none was therefore cut or continued by another program,
an ix-flow before this requirement included. `verify` SHALL report such a run,
and one with an empty log, as changed outside ix-flow.

A command that changes a run SHALL first make the same comparison. When the run
was changed outside ix-flow, the first event it writes SHALL carry
`changedOutside: true`, so that a later command cannot hide the change, and
`verify` SHALL keep reporting it.

Programs that check approvals read the payload of `gate.acknowledged` and
`gate.auto_acked` member by member and refuse one that they do not know. These
two SHALL therefore never carry `stateHash` or `changedOutside`. Where such an
event is the last or the first one of a change, ix-flow SHALL write a
`run.recorded` event after or before it that carries the member instead.

### Limits

The chain and the digests carry no secret and no signature. Whoever can write
the run file and recomputes every hash after the edit leaves no trace in the
file. Finding that needs a copy or a signature kept somewhere the writer cannot
reach.

## Outputs

- An append-only, hash-chained event log per run
- A `verify` report of `intact` or the first broken index, and of the run beside
  its last event

## Acceptance Criteria

| ID          | Criteria                                                                                                                                                                                                    | Verification                   |
| ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------ |
| FR-013-AC-1 | Each mutation appends a chained event                                                                                                                                                                       | Inspection                     |
| FR-013-AC-2 | `verify` on an intact run reports the chain intact                                                                                                                                                          | Test (tests/commands.test.ts)  |
| FR-013-AC-3 | A broken chain reports the first break index                                                                                                                                                                | Analysis                       |
| FR-013-AC-4 | Canonical-JSON (sorted-key) hashing is deterministic                                                                                                                                                        | Inspection                     |
| FR-013-AC-5 | Any change to the run file beside its log (phase, gates, gate modes, answers, items, definition, a removed or added member, events cut from the end) is reported with the index of the last event before it | Test (rust/tests/integrity.rs) |
| FR-013-AC-6 | A run without an event that carries a digest is named as not covered, and a phase that its log contradicts is still reported                                                                                    | Test (rust/tests/integrity.rs) |
| FR-013-AC-7 | A command that continues a changed run records that in its first event, and `verify` keeps reporting the change                                                                                             | Test (rust/tests/integrity.rs) |
| FR-013-AC-8 | The payload of an approval or an automatic gate keeps the members that ix-flow 0.3.5 wrote; a `run.recorded` event beside it carries the digest or the mark                                                 | Test (rust/tests/integrity.rs) |
| FR-013-AC-9 | A run whose last events were cut off, up to one that carries no digest or to an empty log, is reported as changed whatever else was edited, and stays so after the next command                             | Test (rust/tests/integrity.rs) |

## Dependencies

- **Upstream**: [US-004](../usecase/US-004-audit-and-verify-a-run.md) audit a workflow run
