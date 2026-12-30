# Run the self-tests of ix-flow

`ix-flow selftest --run` runs a set of tests against the ix-flow that you have
installed, and writes down what came out. Use it when somebody asks why you trust
the tool that leads your work. It uses no network.

## What the tests cover

| Function              | What is tested                                    |
| --------------------- | ------------------------------------------------- |
| Self-test and version | `ix-flow selftest --list`, `ix-flow --version`    |
| Steps of a run        | an undeclared step is refused                     |
| Approval by a person  | the step waits, and only the right token opens it |
| Required answers      | the step waits for the answer                     |
| Check of a run        | `ix-flow verify` finds a run that was edited      |
| Keeping a run         | a run stays on disk and is never written over     |

Each function also has a fault check. It runs one of the tests against ix-flow with
one fault put in on purpose, and passes only when the test notices.

A pass covers what the tests state and nothing more. Artifact templates, recipes,
items, links and rules of your own workflows are not tested.

## Before you start

You need ix-flow on Linux x86_64 or aarch64, with `curl` and `tar`. The fault checks
need `/bin/sh`, `cat`, `chmod`, `head` and `rm`. Other systems can list the tests and
can't run them.

## Install the matching runner

The runner has to be from the same release as the program.

```sh
version=$(ix-flow --version)
target="$(uname -m)-unknown-linux-musl"
cache=${XDG_CACHE_HOME:-"$HOME/.cache"}/ix-flow/selftest/v$version/$target
mkdir -p "$cache"
curl --fail --location \
  "https://github.com/agent-ix/ix-flow/releases/download/v$version/ix-flow-selftest-runner-v$version-$target.tar.gz" \
  | tar -xzf - -C "$cache"
```

To keep it elsewhere, set `IX_FLOW_SELFTEST_CACHE_DIR` in place of `~/.cache`. An
ix-flow that you built yourself names its own target when it finds no runner.

## Run them and write the kit

```sh
ix-flow selftest --list
ix-flow selftest --run --out selftest.json --kit evidence-kit.md
```

- `selftest.json` holds the result of each test, the version and the machine.
- `evidence-kit.md` is a document for your assessor: the intended use, each function
  with its results, the known defects and the limits. The places for the tool
  classification are blank, because your assessor decides on them. It is not a
  certificate.

The command exits 1 when a test did not pass. The kit has to be a new file. Add
`--case <test>` to run only that test.

A release also holds the record and the kit that its own build wrote. They speak for
the build machine. Run the command for yours.
