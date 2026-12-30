---
id: M72-DeadlineClockAuthority
title: "ix-flow gate deadline clock authority"
type: value_object
object: value_object
---
# [M72-DeadlineClockAuthority] ix-flow gate deadline clock authority

## Qualification

The ix-flow M72 deadline controller is the owner. For an explicit approved transition expiry it persists one deadline in UTC, represented as an absolute RFC 3339 instant at millisecond precision. Time observations use the configured, authenticated ix-flow runner clock in the same UTC domain. The pinned Rust source provides a UTC millisecond source in `rust/src/runner/values.rs` and a runner clock port in `rust/src/runner/mod.rs`. These are source anchors for the domain, not qualification of a current deadline controller. The deployment owner authorizes the exact clock source and revision. A test clock, caller timestamp or time from a different domain does not qualify a live gate. The declared versioned transition supplies the actual instant. There is no duration value or default timeout here.

The deadline controller admits one arm after the verified original E286 if that generation remains eligible and its approved explicit deadline and source match. It durably compares the current M71 run/control revision and M72 gate revision, original generation and registration key before writing the original registration and local arm receipt. A verified untimed gate has no registration. Replay returns the original registration. If the configured source or value is unknown, expiry cannot qualify.

Retirement compares the exact existing registered key, original generation and applied committed decision, expiry, or supersession. It retires that registration once and records the matched closure. An unavailable registration, already retired key or unrelated result does not close another gate. Arm and retirement never gate a mandatory decision, refusal, cancellation or supersession. The original decision path checks the declared time directly under its protected compare.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| owner | JsonObject | 1..1 | |
| clock_source | JsonObject | 1..1 | |
| source_revision | JsonObject | 1..1 | |
| domain | String | 1..1 | |
| precision | String | 1..1 | |
