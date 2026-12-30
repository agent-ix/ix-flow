---
id: FR-024
title: "Ship ix-flow as the ix flow module"
type: FR
relationships:
  - target: "ix://agent-ix/ix-flow/FR-023"
    type: "depends_on"
  - target: "ix://agent-ix/quire-cli/FR-054"
    type: "depends_on"
  - target: "ix://agent-ix/ix-module/FR-001"
    type: "depends_on"
---

# FR-024: Ship ix-flow as the ix flow module

## Description

When a version is released, the release workflow SHALL package the native
`ix-flow` as the `ix` module `agent-ix/flow`, one package for each platform, so
that `ix flow <arguments>` runs that program on a machine without another
`ix-flow`.

## Behavior

- `module/ix-module.toml` SHALL claim the `flow` root with one passthrough route
  to `bin/ix-flow`, so that `ix` passes every argument, stream and the exit status
  through. `ix flow --help` shows the module's help, which is the rule of the host.
- The platforms are `linux/x86_64`, `linux/aarch64`, `macos/x86_64`
  and `macos/aarch64`, the same as those of the npm package.
- `make module-package VERSION=<X.Y.Z>` SHALL write each package and
  `ix-index.json` with the `ix-module-release` tool of quire-cli at a full commit,
  so that one package format and one digest exist. It SHALL stop when no version is
  given.
- The release workflow SHALL start by hand only, and only on the `v<X.Y.Z>` tag of
  the version in `package.json`. It builds the native programs and the module before
  the npm package is published, so that a failure there publishes nothing.
- The release workflow SHALL publish to the internal npm unless `npmjs` is picked
  for that run.
- After the npm package is published to `npmjs`, the workflow SHALL create the GitHub
  release with an archive of each native program, the module packages, their index and one
  checksum file. The module holds the same bytes as those archives. The npm package
  is built in its own job from the same commit. An internal release creates no GitHub
  release.
- The update offer of the npm installation does not appear in a module copy. `ix`
  updates that copy.

## Acceptance Criteria

| ID          | Criteria                                                                                                                                                                                                                                                                                                 | Verification  |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------- |
| FR-024-AC-1 | The checked-in manifest names `agent-ix/flow`, claims `flow` with one passthrough route to `bin/ix-flow` at the root, and names the four platforms.                                                                                                                                                      | Test          |
| FR-024-AC-2 | `make module-package` installs `ix-module-release` at a full commit and runs `package` with one native program for each platform of the manifest, and no other. It stops when no version is given.                                                                                                       | Test          |
| FR-024-AC-3 | The release workflow has the manual trigger alone and refuses a ref that is not the tag of the package version. The npm publication waits for the module, and the GitHub release waits for both. It publishes to the internal npm unless `npmjs` is picked, and only `npmjs` creates the GitHub release. | Test          |
| FR-024-AC-4 | On a machine without `ix-flow` on `PATH`, `ix flow --version` prints the released version, and a run started with the npm program resumes with `ix flow`.                                                                                                                                                | Demonstration |

## Dependencies

- **Upstream**: [FR-023](./FR-023-native-runner.md), quire-cli FR-054 (the release tool), ix-module FR-001 (the manifest contract)
- **Downstream**: ix-cli FR-187 (the starter set)
