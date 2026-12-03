# Headless Runtime Orchestration Specification

## Purpose

Define the modular, headless decision pipeline that composes existing market-data, intelligence, Risk, execution, simulation, and audit boundaries.

## ADDED Requirements

### Requirement: Roadmap6 SHALL attach analysis without replacing the stable base

The completed acquisition/normalization/book/context/evidence/Settings base SHALL
remain independently operational. Analysis SHALL be a default-disabled consumer
of typed immutable publications, composed at the outer service boundary with one
pending job, one running job and one result cache. Exact source-slice manifests
SHALL precede future source edits; Roadmap6.0 SHALL NOT mandate a lock rewrite.
Project budgets and finite TDD are specified in the Roadmap6 layer plan.

#### Scenario: Analysis blocks, fails or overruns its deadline
- **WHEN** the optional estimator or its observer cannot keep up
- **THEN** its result SHALL expire or become unavailable with explicit local
  replacement/lag/failure accounting
- **AND** canonical ingestion and existing supervision SHALL progress without waiting

#### Scenario: A required immutable input is not publicly exposed
- **WHEN** a proposed calculation needs full-depth/event-continuity data absent
  from the current analytical port
- **THEN** it SHALL remain conditional until a narrow compatible manifest is reviewed
- **AND** no duplicate source, book or kernel migration SHALL be inferred

### Requirement: All book-analysis modules SHALL use one complete Settings authority

Profile, imbalance, structure, persistence, recovery and their internal runtime
integration SHALL retain handles to the SAME complete SharedSettingsSnapshot Arc.
They SHALL read canonical nested fields directly, never reduced BookSettings
copies, private configuration or unit-conversion accessors. Proposed policy
evolution SHALL use a narrow compatible Settings manifest, CLOSED Apply and
legacy default OFF. Existing source ownership and old saved snapshots SHALL
remain intact. New work and retained deep input leases SHALL fit the shared
whole-analysis lane budgets, not independently multiply them by five.

#### Scenario: Two Settings allocations have equal values
- **WHEN** a proposed internal participant retains another allocation instead of
  the exact applied shared Arc
- **THEN** conformance SHALL reject that integration even if hashes/values match
- **AND** acceptance proof SHALL verify Arc pointer identity across participants

#### Scenario: Analysis policy changes at a closed-session boundary
- **WHEN** a validated candidate is applied and a new session opens
- **THEN** all modules SHALL pin the same full new snapshot before accepting work
- **AND** old-generation jobs/temporal state SHALL NOT mix with the new policy
- **AND** reapplying an identical supported candidate SHALL preserve no-op save behavior

#### Scenario: A sampled lane misses an interval
- **WHEN** coalescing, deadline or freshness prevents an eligible sample
- **THEN** persistence/recovery SHALL report unknown affected intervals and reset
  any unsupported continuity claim while acquisition keeps progressing
- **AND** source loss, sampling omission and observer delay SHALL remain distinct

### Requirement: The runtime SHALL measure lag and bounded backpressure

The runtime SHALL measure ingress lag, canonical lag, stage latency, queue
capacity, queue depth, high-water mark, queue saturation, coalescing, drops,
memory bounds, and persistence lag separately for each derived queue.

Canonical state and open-position supervision SHALL remain on a bounded
in-memory critical path. Publication, persistence, diagnostics, recovery, and
operator snapshots SHALL use separate bounded queues and SHALL never be awaited
by canonical acceptance or supervision.

#### Scenario: A downstream worker is delayed

- **WHEN** storage, diagnostics, recovery, or TUI publication cannot keep up
- **THEN** the runtime SHALL preserve canonical ingestion and protective supervision, expose the affected lag and queue state, and apply bounded degradation without waiting
- **AND** the runtime SHALL identify the affected queue, its capacity, depth,
  drops/coalescing, and degradation reason in the versioned operator snapshot

### Requirement: Runtime latency SHALL preserve distinct clock semantics

The runtime SHALL preserve source event time, local receive time, canonical
acceptance time, evidence-ready time, and persistence time as distinct facts.
It SHALL publish bounded source-receive, canonical-processing, end-to-end,
evidence-processing, and recorder-lag distributions with current, count,
capacity, p50, p95, p99, maximum, and readiness. It SHALL NOT alias ingress and
canonical latency, clamp invalid clock order into a valid zero, or represent an
empty distribution as measured zero.

#### Scenario: An exchange event predates local receipt

- **WHEN** a normalized market event carries an exchange timestamp earlier
  than its local receive timestamp
- **THEN** source receive lag SHALL preserve that difference while canonical
  processing SHALL use an independently captured local acceptance timestamp
- **AND** ingress, canonical, and end-to-end measurements SHALL remain
  semantically distinct

#### Scenario: A latency window has insufficient observations

- **WHEN** a source or stage has no samples or has not reached its declared
  readiness threshold
- **THEN** its distribution SHALL be `NO_SAMPLES` or `WARMING` with its actual
  count and capacity
- **AND** the operator snapshot SHALL NOT publish fabricated zero percentiles
  as if they were measured performance

#### Scenario: Wall clocks are skewed

- **WHEN** source event time is later than local receipt and no validated
  exchange-clock correction is available
- **THEN** source and end-to-end lag SHALL be unavailable with an explicit
  clock-skew reason
- **AND** local canonical-processing latency SHALL remain measurable

### Requirement: The runtime SHALL expose an explicit typed decision pipeline

The headless runtime SHALL process normalized events through book/market state, features, thesis, opportunity, execution, Risk, final decision, and shadow execution without allowing presentation or persistence adapters to become domain dependencies.

#### Scenario: A canonical market event arrives

- **WHEN** a normalized event is accepted
- **THEN** the runtime SHALL update only affected bounded state and publish a versioned assessment chain with explicit readiness and provenance

#### Scenario: A UI or persistence consumer is slow

- **WHEN** snapshot publication or audit persistence falls behind
- **THEN** canonical ingestion, open-position supervision, and safety Risk SHALL continue without waiting

### Requirement: The runtime SHALL preserve decision authority boundaries

Intelligence MAY propose direction and scenarios, Risk MAY veto, execution MAY reject uneconomic or unsafe entry, and only the final decision SHALL request shadow execution.

#### Scenario: Intelligence is positive but execution is uneconomic

- **WHEN** thesis or opportunity evidence is favorable but costs or liquidity erase executable value
- **THEN** the final result SHALL be `NO_TRADE` or `WATCH` while preserving the positive upstream assessment

### Requirement: The runtime SHALL be replay-equivalent

Given the same ordered normalized inputs, configuration snapshot, feature versions, and model manifests, the headless pipeline SHALL produce the same assessment and decision classifications within documented numeric tolerances.

#### Scenario: A stored decision is replayed

- **WHEN** persisted inputs are replayed offline
- **THEN** every stage SHALL identify its input revision, configuration identity, and semantic authority

### Requirement: Live execution SHALL remain disabled

The headless runtime SHALL support shadow execution only until a separate validated gate authorizes another adapter.

#### Scenario: A live adapter is present

- **WHEN** runtime mode is initialized without an explicit future authorization
- **THEN** no live order submission path SHALL be reachable and the default mode SHALL remain simulation

### Requirement: Market data SHALL enter through an isolated V2 adapter

The runtime SHALL receive public market data only through a V2 market-input
port. Exchange payload types, endpoint details, parser errors, and connection
lifecycle SHALL remain inside an adapter. The adapter SHALL normalize source,
symbol, exchange time, receive time, sequence metadata, freshness, and explicit
failure or unavailable state before publishing to the coordinator.

#### Scenario: A public exchange event arrives

- **WHEN** the adapter receives a supported futures trade, depth, mark/index,
  funding, open-interest sample, liquidation snapshot, or Binance Spot
  reference payload
- **THEN** it SHALL emit a typed V2 event with provenance and sequence metadata
- **AND** no raw exchange payload SHALL be consumed by domain, Risk, decision,
  or console code

#### Scenario: The public connection is interrupted

- **WHEN** WebSocket input, snapshot retrieval, or subscription setup fails
- **THEN** the adapter SHALL enter an explicit connection/recovery state,
  apply bounded retry/backoff, and continue without blocking canonical state,
  supervision, persistence, or rendering

### Requirement: The local order book SHALL be sequence-valid and freshness-aware

The market-data boundary SHALL reconstruct one local order book from an initial
snapshot and ordered deltas. It SHALL support L1, L5, L10, and L20 views without
duplicating reconstruction logic. A gap, invalid sequence, or stale update SHALL
invalidate book authority and publish an explicit reason rather than inventing
neutral evidence.

#### Scenario: A contiguous depth delta arrives

- **WHEN** the delta continues the last accepted sequence
- **THEN** the book SHALL update atomically, expose the selected depth view,
  and publish current sequence, age, validity, and provenance

#### Scenario: A depth gap is detected

- **WHEN** a delta is missing, out of order, or cannot be reconciled
- **THEN** the book SHALL become unavailable, record the gap and last valid
  sequence, and start asynchronous recovery
- **AND** no stale or partially reconstructed book SHALL be treated as valid

### Requirement: Runtime Settings authority SHALL be singular and observable

The complete persisted candidate SHALL be the unit of runtime application.
Every settings-aware internal runtime consumer SHALL retain the same complete,
immutable applied snapshot instance and read only the fields it owns. Internal
field-specific projections SHALL NOT become configuration authority. An open
session SHALL pin that same instance, revision, and fingerprint. Editable
staged values SHALL NOT configure any consumer.

#### Scenario: Mixed settings are applied

- **WHEN** one closed-session update changes fields owned by multiple current
  and future modules
- **THEN** persistence and runtime SHALL expose the same complete candidate,
  revision, and fingerprint
- **AND** fields without a built consumer SHALL be identified as deferred, not applied

#### Scenario: One revision is distributed internally

- **WHEN** a complete accepted snapshot is applied at a closed-session boundary
- **THEN** Runtime, Market, Context, and each future settings-aware internal stage SHALL reference the same immutable snapshot instance
- **AND** replacing the revision SHALL replace that shared instance atomically across those consumers without mixing old and new fields

#### Scenario: An external adapter needs a reduced configuration

- **WHEN** an exchange, storage, or other external adapter cannot consume the domain settings type directly
- **THEN** the runtime boundary MAY translate the complete snapshot into an adapter-owned DTO
- **AND** that DTO SHALL retain the source revision and fingerprint for provenance
- **AND** adapter restart or reconfiguration SHALL depend only on changes to its owned projection

#### Scenario: No runtime snapshot has been applied

- **WHEN** only editable or staged settings exist
- **THEN** the external boundary SHALL expose adapter configuration as unavailable
- **AND** it SHALL NOT manufacture a default DTO or open a market connection

#### Scenario: A selector is edited without applying

- **WHEN** the operator changes pair, depth, leverage, or subscriptions in the editor
- **THEN** unrelated candidate values SHALL be preserved
- **AND** the canonical market, adapter, context, and supervision consumers SHALL retain the previous applied snapshot

### Requirement: Market-data policy SHALL be explicit in Settings

The accepted Settings snapshot SHALL define subscriptions, book depth, stale
threshold, missing-data policy, disagreement policy, gap policy, reconnect
limits, and recovery backoff. These values SHALL be validated and editable only
while the session is closed.

#### Scenario: A session opens with market policy

- **WHEN** a valid Settings snapshot is loaded into runtime memory
- **THEN** the adapter SHALL use its explicit subscriptions and book-depth
  policy
- **AND** no hidden subscription, stale fallback, or neutral replacement SHALL
  be created

#### Scenario: Accepted depth or symbol settings change

- **WHEN** the operator persists a valid market-settings change while the
  session is closed
- **THEN** the canonical market owner SHALL apply the accepted pair and depth,
  discard incompatible book and price evidence, and remain unavailable until
  a fresh matching exchange snapshot arrives
- **AND** an active adapter SHALL restart when the applied pair/depth or adapter
  projection changes, but SHALL NOT restart for unrelated settings, without
  blocking canonical processing or supervision
- **AND** late events from the previous symbol SHALL NOT mutate the new market
  authority

### Requirement: Market freshness and recovery SHALL be observable

The versioned runtime snapshot SHALL expose connection state, source, last event
age, last valid sequence, gap/recovery counters, book validity, selected depth,
and failure reason. The console SHALL render these values from the snapshot and
SHALL NOT calculate replacement market-health authority.

#### Scenario: The operator views a recovering book

- **WHEN** the adapter is recovering after a gap or stale-data transition
- **THEN** the TUI SHALL show the recovery state, affected symbol, last valid
  sequence, age, retry information, and reason
- **AND** the console SHALL remain detachable without affecting recovery

### Requirement: Operator views SHALL use explicit aligned observability

The V2 console SHALL identify runtime attachment, public/live/offline mode,
source, session state, settings identity, execution authority, and live-order
disablement in a persistent header. Market, Settings, unified Runtime health,
and Audit/replay SHALL have stable panel responsibilities. Runtime health SHALL
present critical-path state, latency distributions, supervision, and bounded
downstream queues together without repeating the same metrics in another
panel. Statuses SHALL use consistent semantic colors and SHALL include measured
values, reason, and a safe next action where applicable.

#### Scenario: A changing runtime snapshot is rendered

- **WHEN** queue, market, freshness, or recovery values change
- **THEN** labels, units, numeric columns, and row order SHALL remain aligned
- **AND** the TUI SHALL render runtime-provided status/ratios without deriving
  replacement health metrics

#### Scenario: The operator inspects runtime pressure

- **WHEN** canonical lag or a bounded downstream queue changes state
- **THEN** one Runtime health workspace SHALL show the critical path, latency
  distribution, supervision age, queue status, occupancy, high-water mark,
  age, drops, and coalescing
- **AND** navigation SHALL NOT expose a second queue/lag panel with duplicated
  values

#### Scenario: The terminal is narrow or resized

- **WHEN** the terminal width changes
- **THEN** the console SHALL use a deterministic compact layout or explicit
  truncation
- **AND** it SHALL not mix columns, hide status reasons silently, or affect
  canonical ingestion and supervision

### Requirement: Market visualization snapshots SHALL be bounded runtime projections

The runtime SHALL project a versioned market visualization snapshot from its
canonical market state, valid local order book, and context feature snapshots.
It SHALL own and bound the human-rate price series and bounded depth ladder so
operator attach/detach behavior cannot change the evidence being displayed.

#### Scenario: Raw market events arrive faster than the display cadence

- **WHEN** multiple accepted market events arrive inside one visual sample interval
- **THEN** the runtime SHALL publish one reusable processed market observation through a non-blocking bounded bypass
- **AND** a secondary worker SHALL coalesce or drop visual frames into bounded visual state
- **AND** canonical event acceptance and position supervision SHALL not wait for visual publication or rendering

#### Scenario: A snapshot client is slow or disconnected

- **WHEN** encoding, socket delivery, or terminal rendering is delayed
- **THEN** the client SHALL read the latest cached operator snapshot without locking canonical runtime state
- **AND** the runtime SHALL expose visual bypass drops without replaying or transforming exchange inputs again

#### Scenario: Visual market authority is unavailable

- **WHEN** the book is invalid, stale, or in gap recovery
- **THEN** the snapshot SHALL preserve the explicit runtime state, reason, source age, and last-valid sequence
- **AND** it SHALL not synthesize a neutral book, zero spread, or predictive signal

### Requirement: Institutional evidence collection SHALL be finite and hypothesis-led

Before Intelligence is implemented, the system SHALL limit new public-market
collection to executed futures aggressor flow, sequence-valid liquidity
dynamics, mark/index/premium/funding, sampled open interest, explicitly partial
forced liquidations, synchronized Binance spot/perpetual confirmation, and the
existing volatility/activity context. Every evidence family SHALL declare its
hypothesis, theoretical source, unit, expected horizon, source cadence,
freshness policy, version, limitations, and missing-data behavior.

#### Scenario: A new evidence family is proposed

- **WHEN** a proposed source or transformation has no distinct hypothesis,
  expected horizon, measurable quality contract, or incremental-validation plan
- **THEN** it SHALL remain outside the active evidence set
- **AND** popularity, visual appeal, or use as a conventional indicator SHALL NOT be sufficient for admission

#### Scenario: A deferred alternative source is requested

- **WHEN** the source is another exchange, options, on-chain activity,
  social/news sentiment, a long/short account ratio used as primary evidence,
  or a candle-derived technical indicator
- **THEN** it SHALL remain deferred until the initial Binance Futures/Spot evidence baseline is measured and audited

### Requirement: Market Evidence SHALL remain separate from book state and prediction

The sequence-valid order book SHALL remain the authority for current liquidity
state. A separate bounded Market Evidence stage SHALL consume canonical,
normalized, point-in-time observations and publish versioned executed-flow,
liquidity-dynamics, derivatives-pressure, and cross-market-confirmation
evidence. It SHALL NOT duplicate book reconstruction, predict direction,
create payoff barriers, or authorize an entry.

#### Scenario: Public depth decreases

- **WHEN** a visible depth level shrinks without enough public evidence to
  distinguish cancellation from execution
- **THEN** Market Evidence SHALL report a cause-uncertain liquidity withdrawal
- **AND** it SHALL NOT fabricate a precise cancellation or consumption label

#### Scenario: Evidence processing is delayed

- **WHEN** an evidence calculator, recorder, or operator projection is saturated or unavailable
- **THEN** canonical ingestion and supervision SHALL continue without waiting
- **AND** the affected evidence family SHALL expose delayed, degraded, or unavailable status with queue and age measurements

### Requirement: Cross-source evidence SHALL preserve point-in-time truth

Every collected event SHALL retain venue, instrument, event time, receive time,
sequence or sample identity, source revision, freshness, and availability
status. Cross-source combinations SHALL report join skew, coverage, and the
latest common point in time rather than using information that arrived after
the assessment timestamp.

#### Scenario: One source arrives late

- **WHEN** spot, futures, mark/index, open interest, or forced-flow evidence is
  outside its source-specific freshness or cross-source-skew budget
- **THEN** the combined evidence SHALL be partial or unavailable
- **AND** it SHALL NOT silently carry the late value backward into an earlier observation

#### Scenario: The upstream feed is sampled or incomplete

- **WHEN** open interest is polled or a liquidation stream publishes only a
  bounded snapshot of upstream activity
- **THEN** the evidence SHALL identify the sampling cadence and completeness limitation
- **AND** it SHALL NOT claim event-complete coverage

### Requirement: Research-grade market datasets SHALL be recorded off path

Normalized market events and evidence snapshots SHALL be recorded
asynchronously in bounded, segmented datasets with schema/feature versions,
source identities, time ranges, counts, gaps, checksums, and completeness
manifests. Dataset recording SHALL remain separate from the later decision
audit ledger and SHALL never delay canonical ingestion or supervision.

#### Scenario: The dataset recorder falls behind

- **WHEN** storage is slow or its bounded queue is full
- **THEN** canonical market processing SHALL continue
- **AND** recorder lag, dropped or incomplete ranges, and affected manifests SHALL be explicit

#### Scenario: A dataset segment is replayed

- **WHEN** a recorded segment and its manifest are loaded for verification
- **THEN** event ordering, source provenance, gaps, and evidence versions SHALL be reproducible without using future-arriving data

### Requirement: Internal quantitative boundaries SHALL use one versioned measurement contract

Every V2 production module SHALL use `measurement-contract-v1`. Canonical
timestamps and durations SHALL use microseconds; relative moves and economic
costs SHALL use basis points; probabilities and coverage SHALL use fractions
unless a compatibility field is explicitly named as basis-point coverage;
price SHALL mean quote asset per base asset; quantity and open interest SHALL
mean base asset; and cash, notional, and depth SHALL mean quote asset. Rates
SHALL declare numerator and time basis. Counts and revisions SHALL remain
explicitly dimensionless.

#### Scenario: External or operator units enter the runtime

- **WHEN** Binance supplies milliseconds or Settings supplies seconds/milliseconds
- **THEN** the owning input boundary SHALL convert once through the shared checked measurement API before an immutable Settings snapshot or normalized event is constructed
- **AND** the persisted/applied Settings snapshot and every internal profile, context, reusable observation, and operator snapshot SHALL carry canonical microseconds
- **AND** downstream modules SHALL not call Settings conversion accessors, repeat scale constants, or reinterpret the value

#### Scenario: A complete Settings revision is applied internally

- **WHEN** validated operator input becomes the accepted runtime revision
- **THEN** persistence SHALL record the canonical representation and every settings-aware internal module SHALL receive the same complete immutable snapshot instance
- **AND** only a legacy persistence loader or external adapter DTO MAY translate temporal units at that boundary while retaining revision/fingerprint provenance

#### Scenario: A legacy Settings record is restored

- **WHEN** a supported pre-canonical Settings schema contains seconds or milliseconds
- **THEN** the persistence boundary SHALL validate its original fingerprint, migrate each temporal value once into microseconds, and expose only the current canonical snapshot internally
- **AND** corrupt, overflowing, or unsupported records SHALL fail closed

#### Scenario: A measurement is invalid or ambiguous

- **WHEN** a numeric value is non-finite, outside its declared ratio/fraction domain, overflows conversion, or lacks a semantic unit
- **THEN** the boundary SHALL reject it or preserve explicit unavailable authority
- **AND** it SHALL NOT clamp, relabel, or substitute a neutral numeric value

#### Scenario: Evidence crosses wire or dataset boundaries

- **WHEN** an evidence metric is encoded, decoded, or recorded
- **THEN** its closed unit code and measurement-contract version SHALL round trip
- **AND** unknown unit codes SHALL be rejected rather than retained as free text
