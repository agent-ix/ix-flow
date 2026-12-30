---
id: FR-025
title: "Self-test and tool evidence kit"
type: FR
relationships:
  - target: "ix://agent-ix/ix-flow/FR-023"
    type: "depends_on"
  - target: "ix://agent-ix/ix-cli-kit/FR-023"
    type: "depends_on"
  - target: "ix://agent-ix/ix-cli-kit/FR-024"
    type: "depends_on"
---

# FR-025: Self-test and tool evidence kit

## Description

A customer whose work is assessed has to show why they trust the tools behind it.
ix-flow SHALL ship tests of its own claimed functions, run them on the customer's
machine against the installed program, and write one document about the result.

## Behavior

- `ix-flow selftest --list` SHALL print the names of the shipped tests, one for
  each line, in the order of `rust/selftest-tests.txt`.
- `ix-flow selftest --run --out <file>` SHALL run them, or those that `--case`
  names, against the running program. It writes the run record to `<file>` and
  exits 1 when a test did not pass. `--json` prints the record too.
- `--kit <file>` SHALL also write the tool evidence kit to a new file: the intended
  use, each function with its results and its fault check, the known defects and
  the limits.
- The run, the record, the kit, the cache and the refusals are those of ix-cli-kit
  FR-023. The cache is named by `IX_FLOW_SELFTEST_CACHE_DIR`, then
  `XDG_CACHE_HOME`, then `~/.cache`.
- The list and the texts of the kit are read at build time as ix-cli-kit FR-024
  says.
- Each function in `rust/selftest-kit.json` SHALL have a fault check: a test that
  passes only when an ordinary test of that function fails on one fault put in on
  purpose.
- The release workflow SHALL attach the runner of each Linux target to the GitHub
  release as `ix-flow-selftest-runner-v<version>-<target>.tar.gz`.

## Acceptance Criteria

| ID          | Criteria                                                                                                                                                                   | Verification                   |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------ |
| FR-025-AC-1 | `selftest --list` prints the names of the shipped tests in the order of the list                                                                                           | Test (rust/tests/selftest.rs)  |
| FR-025-AC-2 | `selftest --run` runs each shipped test against the running program and writes the run record with its version                                                             | Test (rust/tests/selftest.rs)  |
| FR-025-AC-3 | A missing runner, an unknown test, a missing `--out`, an empty flag value and `--list` together with `--run` or its flags exit 3 before a test starts or a file is written | Test (rust/tests/selftest.rs)  |
| FR-025-AC-4 | `--kit` writes the intended use, each function with its results, the known defects and the limits, and claims no certification                                             | Test (rust/tests/selftest.rs)  |
| FR-025-AC-5 | Each claimed function has a fault check, and every shipped test fails against a program that does nothing                                                                  | Test (rust/tests/selftest.rs)  |
| FR-025-AC-6 | The release workflow builds a runner for each Linux target and attaches it to the GitHub release                                                                           | Test (rust/tests/ix_module.rs) |

## Dependencies

- **Upstream**: [FR-023](./FR-023-native-runner.md), ix-cli-kit FR-023 and FR-024
