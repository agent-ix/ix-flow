# Native runner: interface record

Frozen source: revision `569900e` (package version 0.3.5). The Rust runner in
`rust/` is compared against this revision. The TypeScript stays the published
package until that comparison passes.

```bash
cargo test --manifest-path rust/Cargo.toml
```

The provider tests run Node fixtures under `tests/fixtures/` and
`rust/tests/fixtures/`. One ignored test has the TypeScript runner read and
advance a run the native runner wrote:

```bash
IX_FLOW_TS=/path/to/ix-flow cargo test --manifest-path rust/Cargo.toml -- --include-ignored
```

## Old against new

The corpora in `rust/replay/` are replayed with `quoin reconcile` (in quoin
builds that include agent-ix/quoin#1425, for its masks), the TypeScript runner 0.3.5 on `PATH` as the old program and
`rust/target/debug/ix-flow` as the new one:

```bash
cargo build --manifest-path rust/Cargo.toml
quoin reconcile --request "$PWD/rust/replay/refusals-and-reads.request.json"
quoin reconcile --request "$PWD/rust/replay/writes.request.json"
quoin reconcile --request "$PWD/rust/replay/injected.request.json"
```

- `refusals-and-reads`: 78 cases of reads, refusals and boundary inputs. It
  passes; every difference is a decided one, recorded beside it.
- `writes`: 23 cases around commands that change a run, in human and `--json`
  form. It passes. The request masks the values each run generates, in the run
  files and envelopes: event ids, event timestamps and hashes,
  `acknowledgedAt` and `answeredAt`. Quoin itself replaces the scratch
  directory. Gate tokens and every other value are compared as written. The 33
  differences are explained: the writer lock file, and 3 decided refusals where
  the TypeScript runner writes and the native runner does not (a duplicate JSON
  key, a link that is not an object, a duplicate phase name).
- `injected`: a control that must fail. It gives the native runner an extra
  `--note` on `ack`, and the replay names the run files and the envelope.

A mask does not check that a new event hash is the hash of its event. The
ignored test `typescript_reads_what_the_native_runner_writes` has the
TypeScript runner verify a chain the native runner wrote.

Trace carry-over compares `quoin matrix --json` of revision `569900e` with that
of a copy of this repository without `src/`, `bin/` and the TypeScript tests,
as the request `{"stage": …, "matrix": {"old": …, "new": …}}`.

## Commands

| Command          | Arguments                   | Flags                                              |
| ---------------- | --------------------------- | -------------------------------------------------- |
| `run`            | `[flow]`                    | `--path --id --name --target* --gate-mode --gate*` |
| `status`         | `<run-id>`                  |                                                    |
| `resume`         | `<run-id>`                  |                                                    |
| `progress`       | `<run-id>`                  |                                                    |
| `advance`        | `<run-id> <phase>`          |                                                    |
| `ack`            | `<run-id> <token>`          | `--reviewer --kind --note`                         |
| `record-answers` | `<run-id> <interview-id>`   | `--answers` or `--answers-file`, `--merge`         |
| `recipe`         | `<run-id> <name>`           |                                                    |
| `add-item`       | `<run-id> <type>`           | `--item` or `--item-file`                          |
| `update-item`    | `<run-id> <type> <item-id>` | `--patch` or `--patch-file`                        |
| `link-items`     | `<run-id>`                  | `--link` or `--link-file`                          |
| `verify`         | `<run-id>`                  |                                                    |
| `history`        | `<run-id>`                  |                                                    |
| `version`        |                             |                                                    |

Global flags: `--json`, `--state-dir` (default `<config-root>/flows`),
`--config-root` (default `~/.ix`), `--no-project-config`, `--version`, `-v`,
`--help`, `-h`. Flags take `--flag value` or `--flag=value`. `*` repeats.

## Exit codes

| Outcome                               | Code |
| ------------------------------------- | ---- |
| Success, help, version, deferred gate | 0    |
| `verify` on a broken chain            | 0    |
| Failed command, usage error           | 1    |

## Files written

- `<state-dir>/instances/<id>.json`: one run, two-space JSON, mode `0600`,
  replaced by rename.
- `<state-dir>/index.json`: `{ "instances": [summary] }`.
- `<state-dir>/.lock`: writer lock (native runner only).
- Artifact template targets, under the parent of the state directory.

## Schemas

- Run file: `id, defName, defVersion, defHash, writerVersion, name, targets,
phase, gateConfig, openGates, satisfiedGates, items, links, artifacts,
openQuestions, events, stateVersion, skillPath?`.
- Event: `id, ts, actor{kind,id,ackToken?}, kind, payload, prevHash, hash`.
  `hash` is SHA-256 of the canonical JSON of the other fields.
- Event kinds: `workflow.created`, `phase.advanced`, `gate.deferred`,
  `gate.acknowledged`, `gate.auto_acked`, `interview.answers_recorded`,
  `item.added`, `item.updated`, `item.system_seeded`, `items.linked`.
- Envelope: see FR-011. Definition: see FR-014. Skill: see FR-016.
- External provider request and result: see FR-022.

## Requirements checked against behaviour

Stated requirements that the frozen source does not meet as written:

| Requirement    | Behaviour of the frozen source                                                      | Native runner              |
| -------------- | ----------------------------------------------------------------------------------- | -------------------------- |
| FR-006, FR-014 | `full-auto` clears a `hitl` default gate and records `gate.auto_acked`              | same                       |
| FR-009-AC-3    | `add-item` refuses a system-owned type even while it is empty; only a host seeds it | same                       |
| FR-011-AC-4    | `--json` errors exit 0                                                              | exits 1                    |
| FR-011         | `transitions_available` is always empty                                             | same                       |
| FR-002         | the CLI reads no environment or config file for its settings                        | same                       |
| FR-005-AC-4    | a `terminal` phase with outgoing transitions is accepted                            | same                       |
| FR-021         | no writer lock: two processes can both pass the version check and lose a write      | lock held across the check |
| FR-015-AC-2    | custom invariants load from `scripts/invariants.js`                                 | not met, see below         |

Behaviour with no requirement before this record (inferred): `progress`,
`--gate-mode`, `--gate`, `ack --kind` (accepted and ignored), the `resume`
guidance text, the no-event result of an unchanged `record-answers`.

## Differences decided

`scripts/invariants.js` is an ECMAScript module that the TypeScript runner
imports into its own process. A native program cannot do that. A skill that
carries it fails with `skill_script_unsupported`; the external provider of
FR-022 is the supported form. This is a gap against FR-015-AC-2 and the last
sentence of the second paragraph of FR-022.

Input the frozen source accepted by accident and the native runner refuses:

- unknown flags, a value flag without a value, unexpected positionals, an empty
  `--id` or `--reviewer`;
- a run id that is empty, `.`, `..` or holds a path separator (the old runner
  wrote outside the state directory);
- JSON input with duplicate keys, a `__proto__` key (left out of the event
  hash), a number above 2^53 in magnitude, or nesting deeper than 64;
- a `link-items` link that is not an object;
- a recipe step without its `item`, `patch` or `link`;
- duplicate phase names, duplicate transitions, duplicate workflow names in one
  skill;
- `SKILL.md` fences that are not a whole `---` line;
- invariant names that only match an object prototype member, such as
  `constructor`;
- `custom_invariant:interview.complete` (unbounded recursion);
- in `SKILL.md` and `def.yaml`: YAML tags other than `!!str`, `!!seq` and
  `!!map` (the bare `!` is read as TypeScript reads it), two keys that spell
  the same JavaScript key, `.inf`, `.nan`, or a document that expands past
  100000 values;
- an array where a definition, provider declaration, provider result or run
  file needs an object;
- a run file whose stored `id` is not its file name (`instance_id_invalid`);
  the old runner wrote the change into the run the `id` named;
- artifact targets or sources that leave their root through a symlink, and
  templates that are not UTF-8.

YAML that the TypeScript runner loads and the native runner refuses. A run
TypeScript created from such a skill cannot be advanced natively:

- a tab straight after the colon of a key;
- a surrogate pair written as two `\u` escapes in a quoted string;
- a sequence or mapping used as a key;
- nesting deeper than 64 levels.

Not replaced:

- The JavaScript exports `.` and `./host` of the npm package, including
  `WorkflowCommandRunner`, host seeding of system-owned items and plugin
  registration. A JavaScript host still needs the TypeScript package, and a
  command-line comparison does not cover these exports.

Runs the native runner cannot read:

- The TypeScript runner stores a lone UTF-16 surrogate (`\ud800`) and nesting
  of any depth in item values. The native runner fails every command on such a
  run with `workflow_command_failed`, naming the file. The file is not changed
  and keeps its `index.json` entry. A comparison has to read each existing run
  with both runners to find them.

Using both runners on one state directory:

- Only native writers take the lock. Writes that overlap between a native and a
  TypeScript writer, or between two TypeScript writers, can be lost although
  both report success.

Other differences:

- No update offer at start-up.
- `index.json` is ordered by byte order of the id, not by locale collation, and
  an unreadable run file does not fail the command.
- A run file with fields outside the schema is refused.
- `resume` prints its guidance only when the status was read.
- Message text that came from the YAML, schema, JSON or operating system
  library differs. Error codes are the same.
- The Rust library has no in-process JavaScript plugin registry; a host
  registers parsed workflows directly.
