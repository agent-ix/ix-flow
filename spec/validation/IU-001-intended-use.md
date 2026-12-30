---
id: IU-001
title: ix-flow intended use
type: IntendedUse
tool: ix-flow
relationships: []
---

# ix-flow intended use

## Purpose

The workflow runner for work that agents and people do together. A workflow
declares the steps of a piece of work, what has to be answered before a step, and
which steps a person has to approve. ix-flow keeps one file for each run, refuses
a step that is not declared or not ready, waits for the approvals, and keeps a
log of what happened.

## Records produced

| Record kind                                                     | Command that writes it                                                                               |
| --------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Run file with the step, answers, items, approvals and event log | `ix-flow run`, `advance`, `ack`, `record-answers`, `recipe`, `add-item`, `update-item`, `link-items` |
| Files filled in from the templates of a workflow                | `ix-flow advance`                                                                                    |
| Statement whether a run and its log are as ix-flow wrote them   | `ix-flow verify`                                                                                     |
| Self-test run record                                            | `ix-flow selftest --run --out <file>`                                                                |
| Tool evidence kit of one self-test run                          | `ix-flow selftest --run --kit <file>`                                                                |

## Who relies on them

The agent and the person who work through a run rely on the step and on what
comes next. A reviewer may later use the log to see who approved what, and when.

## Limits

ix-flow doesn't judge the work. It says that a question was answered and a step
approved, never that the answer is right or that the reviewer read anything. It
writes down the name of a reviewer as it is given and doesn't check who that is.
An agent that may run ix-flow can also run the command that approves, so the
rule that a person approves has to be kept outside ix-flow.

The log and its digests carry no signature. An edit of the run file is found.
Someone who edits the file and works out every hash again is not.

## Operating context

ix-flow runs as a local command-line program and keeps its runs below `~/.ix/flows`
or in a directory that the user names. It needs no network for a run. A workflow
can bring a script of its own, which runs with Node, or name an outside program
that decides about a step. Both run with the rights of the user. On Linux,
`ix-flow selftest --run` starts the installed runner of the same release against
the running program. Other systems are refused before a test starts.
