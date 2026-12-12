## Purpose

Make the public market-data intake say the truth about itself, so no consumer
decides on a silent stream, a dead worker, a frozen book or an unordered clock.

## ADDED Requirements

### Requirement: Worker health SHALL be explicit

The adapter SHALL expose `Connecting`, `Running`, `Recovering` (cause, detail,
attempts), `Dead` (reason) or `Stopped`.

#### Scenario: Retries exhausted
- **WHEN** a worker ends after exhausting its reconnect budget
- **THEN** `poll` returns an error carrying the cause once the queue is drained
- **AND** health is `Dead` with the same reason

#### Scenario: Owner stop
- **WHEN** the owner stops the adapter
- **THEN** health is `Stopped` and `poll` returns no event without an error

### Requirement: Every stream SHALL have a configurable silence bound

Each subscribed stream SHALL be watched on its own clock with a limit taken
from configuration. A stream without a limit SHALL never be reported silent.

#### Scenario: One stream silent while another delivers
- **WHEN** aggregated trades stop while mark price keeps ticking past the trades limit
- **THEN** the attempt fails as a transport loss naming the silent stream

### Requirement: Staleness SHALL be part of book validity

#### Scenario: Frozen book
- **WHEN** a `Valid` snapshot's last receive time is older than the configured bound
- **THEN** its validity at that instant is `Stale`

### Requirement: Events SHALL be orderable on the exchange event clock

#### Scenario: Depth and trades interleaved by arrival
- **WHEN** events of two lanes are pushed out of exchange-time order
- **THEN** they are released in exchange-time order, held no longer than the configured bound
- **AND** an event older than one already released is released flagged late, never dropped

### Requirement: Queue drops SHALL be counted per event kind

#### Scenario: Full queue
- **WHEN** a trade cannot be queued
- **THEN** the trades drop counter increases and is visible to the consumer
