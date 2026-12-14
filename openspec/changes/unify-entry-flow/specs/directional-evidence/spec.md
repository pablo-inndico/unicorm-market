## Purpose

One immutable value for a piece of directional evidence, so every piece votes
in the same units and fusion needs no hand-set weights.

## ADDED Requirements

### Requirement: Evidence SHALL be an immutable validated value

Evidence SHALL carry piece identity, family, horizon role, vote (up, down or
abstain), strength in `[0, 1]`, observation time and validity window in
microseconds. It SHALL have no setter.

#### Scenario: Out-of-range strength
- **WHEN** a strength outside `[0, 1]` or not finite is supplied
- **THEN** construction is rejected

#### Scenario: Abstention carries no strength
- **WHEN** a piece abstains
- **THEN** its strength is zero

#### Scenario: Stale evidence carries no vote
- **WHEN** evidence is read at an instant after its validity window, or before its observation time
- **THEN** it yields no vote

### Requirement: Every piece SHALL be a pure function of one frozen input

Each piece SHALL produce its evidence from one immutable input snapshot.

#### Scenario: Same input, same evidence
- **WHEN** a piece is evaluated twice on the same input snapshot
- **THEN** it returns equal evidence

### Requirement: Measurement and recovery SHALL be scoped to the applied Settings

The optional owner SHALL share the complete applied Settings snapshot and
bind its evidence, candidates, positions and ledger to the instrument and both
applied and operation Settings identities. Automatic recovery SHALL require a
verified matching scope.

#### Scenario: A closed session applies a different instrument
- **WHEN** an event from the old instrument is already queued as the new scope is applied
- **THEN** the new scope warms up independently and old events cannot update it
- **AND** an existing Shadow position and its limits remain attributable exclusively to the old scope

#### Scenario: Legacy or foreign position on restart
- **WHEN** the store has an open position with missing or conflicting scope identity
- **THEN** the position is visible for inspection and automatic recovery is refused with a reason

### Requirement: Shadow transitions SHALL be durable and idempotent

The optional writer SHALL commit the close record, limit ledger effect and
position-slot update as a single scoped transition. The host SHALL distinguish
enqueued and committed state, and SHALL block new Shadow opens when transition
authority is unavailable. The evidence producer SHALL remain nonblocking.

#### Scenario: Crash or duplicate delivery across a close
- **WHEN** a close is interrupted around the transaction or is delivered twice
- **THEN** committed recovery contains at most one ledger effect and one close
- **AND** a committed close cannot restore an open slot
- **AND** an unresolved recovery gap blocks new opens and reports its reason

#### Scenario: Writer cannot accept a transition
- **WHEN** the writer is unavailable or its bounded capacity is exhausted
- **THEN** intake continues and the Shadow host exposes unconfirmed persistence
- **AND** it blocks new opens until durable authority is established

### Requirement: The Shadow opening ratio SHALL use the same net plan as Risk

The optional chain SHALL use the planned net target divided by the positive
planned net stop loss from the same candidate plan. A missing or invalid plan
SHALL leave the ratio unavailable. The existing minimum ratio and independent
Risk veto SHALL govern opening. Measurements with enough evidence SHALL be
recorded even when the candidate cannot open.

#### Scenario: Fees alone would let a candidate through
- **WHEN** the fee-only ratio meets the minimum but spread, impact and the stop route's costs put the net ratio below it
- **THEN** the recorded net ratio fails the opening filter and the candidate remains measurable

#### Scenario: Impact needs levels beyond the display selection
- **WHEN** the planned quantity requires valid canonical levels beyond the visible depth or L50
- **THEN** the economic plan uses the necessary canonical coverage and states unavailability if that coverage is insufficient

### Requirement: Measurement retention and reporting SHALL stay bounded

The measurement store SHALL apply a time and byte budget off the evidence
worker and preserve the scoped position and required risk ledger window.
A report SHALL read a bounded snapshot of the retained range and SHALL
identify partial coverage. It SHALL be read-only.

#### Scenario: The optional measurement log reaches its budget
- **WHEN** the configured budget is reached while the writer and report are active
- **THEN** bounded retention or a reported recording suspension keeps the budget enforced
- **AND** recoverable position and required ledger state survive
- **AND** the report states the retained range and writes nothing

### Requirement: Derived run reports SHALL require verified Settings provenance

The report SHALL compute each derived statistic with the saved settings verified
against the run and record scope. Unverifiable tables SHALL show their reason.

#### Scenario: Operation settings are missing or belong to another run
- **WHEN** reading the saved settings fails or their identity differs from the records
- **THEN** derived statistics for that scope are unavailable with an explicit reason
- **AND** safely attributable status and counts remain readable
