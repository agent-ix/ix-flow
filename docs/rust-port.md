# Native runner: interface record

Frozen source: revision `569900e` (package version 0.3.5). The Rust runner in
`rust/` is compared against this revision. The npm package runs the native
runner; the TypeScript runner stays in `src/` as the reference of that
comparison.

`pnpm run build` compiles the binary with the toolchain `rust/rust-toolchain.toml`
names and puts it under `dist/native/`; `pnpm test` then runs the package tests,
which include the same calls on the released 0.3.5 runner and on this one.
Publishing first cross-builds linux on x64 and arm64, and darwin on arm64, into
`native/` (`pnpm run build:platforms`, on a Linux or Apple silicon macOS host with `rustup`,
`curl`, `tar` with xz and the network; it fetches a pinned Zig and
`cargo-zigbuild`) and is refused unless `dist/native/` then holds all three
(`pnpm run check:binaries`).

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

The ignored test `typescript_reads_what_the_native_runner_writes` has the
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
| `selftest`       |                             | `--list` or `--run --out --kit --case*`            |

Global flags: `--json`, `--state-dir` (default `<config-root>/flows`),
`--config-root` (default `~/.ix`), `--no-project-config`, `--version`, `-v`,
`--help`, `-h`. Flags take `--flag value` or `--flag=value`. `*` repeats.

## Exit codes

The statuses are those of [FR-023](../spec/functional/FR-023-native-runner.md).

| Outcome                               | Code |
| ------------------------------------- | ---- |
| Success, help, version, deferred gate | 0    |
| `verify`: broken chain or changed run | 1    |
| Refused by a workflow rule            | 2    |
| Usage or input error                  | 3    |
| Internal failure                      | 4    |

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
  `item.added`, `item.updated`, `item.system_seeded`, `items.linked`,
  and of the native runner alone `run.recorded`.
- Envelope: see FR-011. Definition: see FR-014. Skill: see FR-016.
- External provider request and result: see FR-022.

## Requirements checked against behaviour

Stated requirements that the frozen source does not meet as written:

| Requirement    | Behaviour of the frozen source                                                      | Native runner                                |
| -------------- | ----------------------------------------------------------------------------------- | -------------------------------------------- |
| FR-006, FR-014 | `full-auto` clears a `hitl` default gate and records `gate.auto_acked`              | same                                         |
| FR-009-AC-3    | `add-item` refuses a system-owned type even while it is empty; only a host seeds it | same                                         |
| FR-011-AC-4    | `--json` errors exit 0                                                              | exits non-zero (FR-023)                      |
| FR-011         | `transitions_available` is always empty                                             | same                                         |
| FR-002         | the CLI reads no environment or config file for its settings                        | reads `IX_FLOW_*` directories (FR-023-AC-16) |
| FR-005-AC-4    | a `terminal` phase with outgoing transitions is accepted                            | same                                         |
| FR-021         | no writer lock: two processes can both pass the version check and lose a write      | lock held across the check                   |
| FR-015-AC-2    | custom invariants load from `scripts/invariants.js`                                 | loaded with Node                             |

Behaviour with no requirement before this record (inferred): `progress`,
`--gate-mode`, `--gate`, `ack --kind` (accepted and ignored), the `resume`
guidance text, the no-event result of an unchanged `record-answers`.

## The JavaScript parts

JavaScript is used only where a JavaScript value has to be run:

- `rust/js/invariants.mjs` imports a skill's `scripts/invariants.js`, composes
  the evaluators (caller, then built-in, then skill) and calls them;
  `rust/js/node-host.mjs` is the Node process the native program starts to do
  that. It is embedded in the program. `IX_FLOW_NODE` names the Node binary.
- `src/native-host.ts` is the `./host` export: it holds a host's store, clock,
  ids, evaluators and batch providers.
- `src/native-cli.ts` is the `.` export and the bin: it starts the native
  program.
- `src/binary.ts` finds `dist/native/<platform>-<arch>/` (`IX_FLOW_BINARY`
  overrides it) and passes the native program the running Node and the package
  version.

The native program has three commands for the package, which read JSON on
stdin: `__host` (one method of `WorkflowCommandRunner`), `__invariant` (one
built-in condition) and `__commit` (the TypeScript store's version check and
write, under the writer lock).

## Differences decided

One difference in concurrency remains. A released 0.3.5 `ix-flow` takes no lock,
so a write by it that overlaps another write can be lost although both report
success. The TypeScript store of this package writes through `__commit`.

A promise returned by an evaluator holds the gate. The TypeScript runner reads
it as a pass.

Input the native runner refuses because a criterion requires it:

| Refused                                                                                                                                       | Criterion                |
| --------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------ |
| unknown flags, a value flag without a value (an empty `--id` or `--reviewer` included), unexpected positionals                                | FR-023-AC-4              |
| JSON input with duplicate keys, a `__proto__` key (left out of the event hash), a number above 2^53 in magnitude, or nesting deeper than 2000 | FR-023-AC-4              |
| a run id that is empty, `.`, `..` or holds a path separator, also when a write takes it from inside a run file                                | FR-023-AC-5              |
| artifact targets or sources that leave their root through a symlink                                                                           | FR-010-AC-4              |
| an array where a definition or a provider declaration or result needs an object                                                               | FR-014-AC-4, FR-022-AC-6 |

As in the TypeScript runner:

- A change to a run file whose stored `id` is not its file name is read from and
  written to the run that `id` names.
- A run file is not checked against a schema. A missing or wrong-typed field
  reads as absent, or the command that uses it fails, and what a command does
  not touch is written back as it was.
- `index.json` lists such a file with the fields it has; a file without an `id`
  collates as `undefined`. When an entry other than the first by file name has
  no string `id`, a write saves its run and then fails, leaving the index as it
  was.
- A `__proto__` key in `SKILL.md` or `def.yaml` is read like any other key and
  is not part of the definition hash.

Other differences:

- Schema errors carry the issue list the TypeScript runner's `zod` prints. Other
  errors, YAML, JSON and file failures included, are worded by the native
  program.
- Aliases in YAML are limited as the TypeScript library limits them.
- A lone surrogate is refused, in input, definitions and stored runs. A
  surrogate pair, written as escapes or not, is read.
- `index.json` is ordered by the collation of the locale in `LC_ALL`,
  `LC_MESSAGES` or `LANG`.
- A program that embeds the Rust library needs a large stack to read documents
  nested near the 2000 levels the program accepts.
- The Rust library has no in-process JavaScript plugin registry; a JavaScript
  host uses `./host`.
