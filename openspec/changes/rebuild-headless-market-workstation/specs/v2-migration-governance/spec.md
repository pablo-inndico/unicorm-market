# V2 Migration Governance Specification

## Purpose

Define the controlled migration, test discipline, lag evidence, and auditor
review required when moving V1 behavior into V2.

## ADDED Requirements

### Requirement: V1 migration SHALL be incremental and reversible

Every V1-to-V2 move SHALL identify consumers, preserve a reference implementation or replay fixture, and be performed as a bounded slice that can be reverted independently.

#### Scenario: A module is selected for migration

- **WHEN** a V1 module is classified as `reuse` or `adapt`
- **THEN** the migration SHALL record its owner, public consumers, characterization tests, V2 owner, and rollback condition before moving it

#### Scenario: A migration slice regresses behavior

- **WHEN** compilation, replay equivalence, queue bounds, latency, freshness, or architectural boundaries regress
- **THEN** the slice SHALL remain incomplete and the previous working slice SHALL remain the reference

### Requirement: Every V2 module SHALL follow test-first evidence

Each module SHALL have a narrow failing test or characterization proof before implementation, followed by passing unit, contract/replay, and relevant load/lag tests.

#### Scenario: A module claims completion

- **WHEN** an implementation slice is reviewed
- **THEN** its evidence SHALL include the initial failure, passing narrow test, wider suite, replay or contract proof, and measurable runtime result

### Requirement: Auditor review SHALL be an explicit gate

The roadmap SHALL require an independent review of behavior, authority, failure policy, non-blocking behavior, lag, queue/memory bounds, and unresolved risk before a slice is marked complete.

#### Scenario: A slice increases candidate count

- **WHEN** a change produces more entries or candidates
- **THEN** that increase SHALL NOT be accepted as success without safety, cost, replay, lag, and lifecycle evidence
