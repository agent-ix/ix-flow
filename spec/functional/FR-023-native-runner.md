---
id: FR-023
title: "Native runner"
type: FR
relationships:
  - target: "ix://agent-ix/ix-flow/StR-004"
    type: "traces_to"
---

# FR-023: Native runner

## Description

The repository SHALL provide a native `ix-flow` executable, written in Rust
under `rust/`, that offers the command surface of FR-001 to FR-022 and shares
the run state format of the TypeScript runner. The native runner SHALL accept
the commands, flags and files listed in
[the interface record](../../docs/rust-port.md), and SHALL follow the decisions
recorded there where it differs from the TypeScript runner.

The TypeScript package and its published entry points SHALL stay in place until
a recorded old-against-new comparison passes.

## Inputs

- The command line, `def.yaml` definitions, `SKILL.md` frontmatter and run
  state files written by either runner

## Outputs

- The envelopes, human output, exit codes and state files of the interface
  record

## Acceptance Criteria

| ID           | Criteria                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | Verification |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------ |
| FR-023-AC-1  | A run written by the TypeScript runner is read, verified and advanced by the native runner, with the same definition hash and event hashes                                                                                                                                                                                                                                                                                                                                                                                    | Test         |
| FR-023-AC-2  | `progress` returns the run with its phases and transitions without changing the run file (inferred from behaviour)                                                                                                                                                                                                                                                                                                                                                                                                            | Test         |
| FR-023-AC-3  | `--gate-mode` and `--gate` override gate modes for one run, an unknown transition fails, and a cleared `hitl` gate records `gate.auto_acked` (inferred from behaviour)                                                                                                                                                                                                                                                                                                                                                        | Test         |
| FR-023-AC-4  | Unknown flags, missing flag values, unexpected positionals and unsafe JSON input are refused before any state changes; unsafe JSON includes, and a YAML definition is refused for, the keys U+10E001 and U+10E002, which stand for a date and a binary value                                                                                                                                                                                                                                                                  | Test         |
| FR-023-AC-5  | A run id that is not a single file name is refused and nothing is written outside the state directory                                                                                                                                                                                                                                                                                                                                                                                                                         | Test         |
| FR-023-AC-6  | A skill carrying `scripts/invariants.js` and no external provider is loaded and evaluated with Node with the precedence of FR-015 (caller, then core, then skill); a missing Node, a host exit, an unreadable reply, a thrown evaluator or a result that cannot be encoded leaves the gate held and writes nothing                                                                                                                                                                                                            | Test         |
| FR-023-AC-7  | A failed command exits non-zero with and without `--json`, and a deferred gate exits 0                                                                                                                                                                                                                                                                                                                                                                                                                                        | Test         |
| FR-023-AC-8  | Concurrent writers to one state directory do not lose an accepted write                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Test         |
| FR-023-AC-9  | The TypeScript runner 0.3.5 reads, verifies and advances a run the native runner wrote                                                                                                                                                                                                                                                                                                                                                                                                                                        | Test         |
| FR-023-AC-10 | The `./host` export offers `WorkflowCommandRunner` over the native runner with the methods `create`, `status`, `progress`, `ack`, `recordAnswers`, `runRecipe`, `advance`, `addItem`, `seedSystemOwnedItem`, `updateItem`, `linkItems`, `history` and `verifyChain`, and the options `config`, `cwd`, `store`, `actor`, `now`, `idFactory`, `plugins` and `invariants`                                                                                                                                                        | Test         |
| FR-023-AC-11 | The `.` export and the `ix-flow` bin run the native executable and mirror its exit code or signal                                                                                                                                                                                                                                                                                                                                                                                                                             | Test         |
| FR-023-AC-12 | The TypeScript store performs its version check and write in the native process, under the native writer lock                                                                                                                                                                                                                                                                                                                                                                                                                 | Test         |
| FR-023-AC-13 | The npm tarball, installed with scripts disabled, runs the native binary for its platform (linux and darwin on x64 and arm64); a platform with no binary fails with a message naming it                                                                                                                                                                                                                                                                                                                                       | Test         |
| FR-023-AC-14 | Exit codes are those of `ix_cli_kit::Outcome`, as tabled under Exit statuses                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Test         |
| FR-023-AC-15 | `--version`, `-v` and `version` print the bare semantic version, with or without `--json`, because callers parse it; with `--provenance` they print a JSON object holding `version`, `revision` (the short source revision the build was made from) and `source` (`clean`, `dirty` or `unknown`); an unresolved revision reads `unknown`                                                                                                                                                                                      | Test         |
| FR-023-AC-16 | The state directory is resolved as flag (`--state-dir`, then `--config-root`/flows), then environment (`IX_FLOW_STATE_DIR`, then `IX_FLOW_CONFIG_ROOT`/flows), then `~/.ix/flows`; a set but empty variable is refused. No configuration file is read                                                                                                                                                                                                                                                                         | Test         |
| FR-023-AC-17 | Before a command without `--json`, the npm installation of the native runner, with stdin and stdout on a terminal and neither `CI` nor `NO_UPDATE_NOTIFIER` set, reads the published version at most once a day (remembered in `<config root>/cache/update-check.json`, failed reads included) and offers a newer one; an empty, `y` or `yes` answer installs it with npm and restarts the command on the installed program, any other answer or closed input installs nothing, and no failure of the check fails the command | Test         |
| FR-023-AC-18 | The released npm package depends on no `@agent-ix/ix-cli-core`, `@agent-ix/ts-plugin-kit` or `@agent-ix/ix-ui-cli` package                                                                                                                                                                                                                                                                                                                                                                                                    | Test         |

## Exit statuses

| Status | Outcome    | When                                                                                                                           |
| ------ | ---------- | ------------------------------------------------------------------------------------------------------------------------------ |
| 0      | `Ok`       | success, help, version, deferred gate                                                                                          |
| 1      | `Partial`  | `verify` found a broken chain; the result is complete                                                                          |
| 2      | `Refused`  | a stated workflow rule refused the command, or a definition or skill is missing, does not parse or does not validate           |
| 3      | `Invalid`  | the command line or a JSON value given on it is unusable, or the run id is invalid                                             |
| 4      | `Internal` | a file or stored-data failure, a failed evaluator process, a result that could not be written, or the program could not finish |

Under `--json` a refused, invalid or internal result that has an error code still
writes its envelope to stdout (FR-011); the status says it is not a success. A
reader that closed the pipe does not change the status.

## Differences from the TypeScript runner

Each difference from the TypeScript runner 0.3.5 is intended, and is either
listed here or under Differences decided in
[the interface record](../../docs/rust-port.md).

| TypeScript 0.3.5                        | Native runner                              | Reason                        |
| --------------------------------------- | ------------------------------------------ | ----------------------------- |
| without `--json`, failures exit 1       | 2, 3 or 4 by cause                         | shared exit contract          |
| a broken chain exits 0                  | exits 1                                    | shared exit contract          |
| `--json` errors exit 0                  | exits non-zero                             | FR-011-AC-4                   |
| no option names the build's source      | `--version --provenance` prints it         | shared provenance contract    |
| no environment variable names the state | `IX_FLOW_STATE_DIR`, `IX_FLOW_CONFIG_ROOT` | shared precedence order       |
| no writer lock                          | lock held across the version check         | FR-021                        |
| in-process JavaScript plugin registry   | registry only through `./host`             | the runner is a native binary |
| update offer on stdout, for any install | on stderr, for the npm installation only   | stdout carries the result     |

## What stays in JavaScript

The released package holds no TypeScript runner. It holds the launcher (which starts
the native binary), the `./host` bridge for hosts that pass
JavaScript values, and `invariants.mjs`, which runs a skill's
`scripts/invariants.js`. The agent hooks and workflow assets call the `ix-flow`
command. The Claude mod reads the state directory from a command line, from the
flags or the two `IX_FLOW_*` assignments; the workflow assets need nothing more.
The TypeScript runner sources are to be archived;
until then they stay in the repository and are not released.

## Dependencies

- **Upstream**: [FR-011](./FR-011-result-envelope.md), [FR-012](./FR-012-local-instance-store.md), [FR-013](./FR-013-event-log-and-integrity.md)
