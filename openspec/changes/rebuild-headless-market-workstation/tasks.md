# V2 Implementation Tasks

## Latest bounded maintenance — latency correction CLOSED

The operator-authorized Debug/Release diagnosis and conditional bounded service
drain correction are closed under versions/v2/contracts/manifests/
latency-profile-comparison.md.15NEW finite cases, three fixed120s windows, same
full Settings, default/feature compile checks, independent review and owned
cleanup. Report versions/v2/audits/latency-profile-comparison.md. This maintenance
adds no predictive admission;6.2.2 remains OPEN,55/56 Phase6 and199/234 overall.
No approved test replay, further source campaign or phase7/8 activation follows.

## Absolute implementation boundary

Every task in this file is implemented only under `versions/v2/`. Before
editing, an agent MUST read `AGENTS.md` and `versions/v2/AGENTS.md` and verify
that every target path is inside `versions/v2/`.

`versions/v1/` is strictly read-only. It may be inspected for guidance,
characterization, replay, compatibility, or reusable behavior, but no task may
modify V1 source, tests, manifests, documentation, generated files, or
dependencies. If a V1 issue is found, add a V2 test or migration note instead.

Any task that would require a V1 change is blocked until its implementation is
redesigned behind a V2 port. Do not work around this rule by placing generated
or temporary files in V1.

Implementation is dependency-ordered. Roadmaps 0 through 5C are complete and
audited. The corrective 5C closure makes the persisted/applied Settings
snapshot canonical at construction and prohibits internal conversion
accessors. Technical Roadmap6 slices and independent6.6 review are complete;
6.2.2 alone remains gated by real empirical evidence/trusted admission. Risk,
Entry, Execution, Shadow and remaining full-console behavior stay dependency-ordered.

## Mandatory functional-slice workflow

Every user-visible V2 capability MUST be delivered as one auditable slice:

1. define the domain contract and failure states;
2. add failing or characterization tests;
3. implement the backend behavior behind a V2 port;
4. implement the corresponding read-only console/TUI surface in the same slice
   using Ratatui for layout/widgets/rendering and Crossterm for events, raw mode,
   alternate screen, mouse, and resize;
5. test snapshot mapping, lock/degraded states, deterministic rendering, and
   terminal backpressure;
6. run a manual usability pass and record what an operator can understand,
   edit, confirm, or reject;
7. only then mark the functional slice complete.

Passing unit tests alone is not completion. A feature is incomplete until its
operator surface makes its state, provenance, revision, lock, and failure
reason understandable without calculating domain logic in the console. All
such UI work belongs under `versions/v2/`; V1 UI remains read-only reference.

## Roadmap 0 — Close V1 and freeze migration

Implementation location: V2 manifests, migration records, tests, ports, and
audit notes only. V1 is inspected, never edited.

- [x] 0.1 Confirm V1 is read-only: no new V1 source, tests, UI, or dependency changes.
- [x] 0.2 Move V1 planning documents and main specs to versions/v1/openspec/ as a closed archive.
- [x] 0.3 Keep openspec/project/roadmap.md and the active V2 change as the only operational planning surface.
- [x] 0.4 Record the V1 inventory, module classification, consumers, limitations, and rollback conditions.
- [x] 0.5 Add characterization tests for every selected reuse/adapt module before a V2 adapter is written.
- [x] 0.6 Add replay fixtures for market ordering, book reconstruction, feature updates, Risk decisions, cost accounting, and Shadow lifecycle.
- [x] 0.7 Define the compatibility matrix: V1 behavior preserved, intentionally changed, unavailable, or retired.
- [x] 0.8 Add a migration manifest with source path, V2 owner, port, test proof, performance baseline, and rollback command per module.
- [x] 0.9 Add a V1/V2 boundary check that fails if V2 source imports V1 paths or forbidden UI/exchange/storage dependencies.
- [x] 0.10 Write the Roadmap-0 auditor review and freeze the migration frontier.

### Roadmap-0 exit gate

No active V1 work remains. Every V2 reuse/adapt candidate has characterization
or replay evidence, a named V2 owner, a port boundary, a compatibility decision,
a measured baseline, and a reversible migration plan.

## Roadmap 1 — Foundation and contracts

Implementation location: `versions/v2/` only. V1 behavior is evidence, not a
write target.

- [x] 1.1 Create the V2 workspace and framework-neutral runtime-core crate.
- [x] 1.2 Define normalized event revision, stage, authority, failure, and latency types.
- [x] 1.3 Define the settings contract in versions/v2/contracts/settings.md.
- [x] 1.4 Add deterministic synthetic scenario fixtures: normal, transient pressure, persistent shock, stale data, missing payoff, negative utility.
- [x] 1.5 Add ADRs for V2-only ownership and bounded canonical processing.
- [x] 1.6 Add the V2 architecture guard and run it in the validation ring.
- [x] 1.7 Define ports: market input, canonical state, settings, publication, persistence, replay, Risk, Execution, Shadow, and operator snapshots.
- [x] 1.8 Define the typed assessment envelope contract for every stage, including readiness, freshness, authority, provenance, deadline, and failure policy.
- [x] 1.9 Define configuration identity: schema version, revision, fingerprint, author/reason, timestamp, and immutable snapshot serialization.
- [x] 1.10 Define error taxonomy and fail-closed policy for stale data, missing authority, queue saturation, deadline misses, and persistence degradation.
- [x] 1.11 Add contract tests proving domain code has no dependency on Binance, SQLite, Parquet, Tauri, SolidJS, or console implementation.
- [x] 1.12 Add the Roadmap-1 auditor review with rejected alternatives and deferred risks.

### Roadmap-1 exit gate

The V2 core compiles in isolation; every downstream module can depend on a
stable port and envelope; settings identity and error behavior are
reproducible; architecture checks pass; no business logic depends on adapters
or the operator surface.

## Roadmap 2 — Settings and session boundary

Implementation location: `versions/v2/` only. The Settings module, repository,
session lifecycle, tests, and console model must not be added to V1.

This is the first complete vertical slice. Do not begin market, intelligence,
Risk, Entry, Execution, or TUI implementation until this section passes.

### 2A. Settings domain and catalog

- [x] 2.1 Implement typed operator SettingsCandidate and immutable SettingsSnapshot.
- [x] 2.2 Implement validated venue/instrument catalog and currency-pair selector.
- [x] 2.3 Validate pair, venue, market type, execution mode, capital, margin mode,
  leverage, notional limits, horizons, costs, risk budgets, data policy, and
  kill-switch policy as one object.
- [x] 2.4 Reject hidden defaults and preserve unavailable values explicitly.
- [x] 2.5 Add serialization/deserialization with schema version and forward-compatible rejection.

### 2B. Persistence and revision

- [x] 2.6 Implement a SettingsRepository port and one off-path local adapter.
- [x] 2.7 Persist accepted snapshots atomically with revision, fingerprint,
  timestamp, author, reason, and schema version.
- [x] 2.8 Restore the latest valid snapshot on startup; reject corrupt,
  unsupported, or incomplete records without inventing replacements.
- [x] 2.9 Prove failed persistence never publishes an in-memory snapshot.
- [x] 2.10 Prove restart restoration produces the same snapshot identity.

### 2C. Session lifecycle

- [x] 2.11 Implement CLOSED -> OPEN -> CLOSED lifecycle transitions.
- [x] 2.12 Load the accepted immutable snapshot into runtime memory at OPEN.
- [x] 2.13 Reject Settings edits before persistence while OPEN.
- [x] 2.14 Keep market ingestion and open-position supervision alive when CLOSED.
- [x] 2.15 Prevent session opening without a valid accepted snapshot.
- [x] 2.16 Make close-session idempotent and safe during persistence degradation.

### 2D. V2 console settings surface

The initial usable surface is the executable `v2-console` TUI. It is a
presentation-only operator surface over the SettingsPort/model. It MUST use a
persistent Ratatui panel layout and Crossterm event loop; a prompt/line-oriented
REPL is explicitly rejected. It is tested with Ratatui TestBackend rendering,
event/state tests, and a manual keyboard/resize usability pass.

- [x] 2.17 Implement the V2 console Settings view from snapshots and SettingsPort.
- [x] 2.18 Show staged, saved, open/locked, validation-error, and unavailable states.
- [x] 2.19 Use a catalog-backed selector; never accept free-text currency pairs.
- [x] 2.20 Keep rendering and terminal input outside the canonical runtime path.
- [x] 2.20a Add the headless `v2-runtime-service` owner process for session,
  persistence, supervision, and typed operator commands.
- [x] 2.20b Replace console-local SettingsPort ownership with an attach/detach
  Unix-socket OperatorPort client and explicit unavailable-state rendering.
- [x] 2.20c Document service-first startup and prove the console is not the
  runtime lifecycle owner.

### 2E. TDD, integration, and audit proof

- [x] 2.21 Add failing-first tests for closed editability and open-session rejection.
- [x] 2.22 Add selector normalization and unsupported-pair tests.
- [x] 2.23 Add restart, corrupt-record, unsupported-schema, and persistence-order tests.
- [x] 2.24 Add revision/fingerprint identity and stale-update tests.
- [x] 2.25 Add a delayed repository/publication test proving settings work cannot
  increase canonical lag or interrupt supervision.
- [x] 2.26 Add runtime injection and snapshot immutability tests.
- [x] 2.27 Measure settings validation, serialization, persistence, and publication latency.
- [x] 2.28 Write the Roadmap-2 auditor review and record remaining operational risks.
- [x] 2.29 Add an integration proof with a deliberately blocked Settings
  repository showing canonical event acceptance and Position supervision
  continue until persistence is released.
- [x] 2.30 Close the generic Settings-authority audit: preserve the complete
  candidate across persistence, publish one exact runtime-applied snapshot,
  pin that identity on OPEN, prevent staged values from leaking into runtime
  consumers, preserve unrelated fields during selector edits, restart adapters
  only when their applied projection changes, and expose selected/saved/applied
  identity plus explicitly deferred consumers in the TUI.
- [x] 2.31 Replace field-specific internal runtime configuration with one
  immutable shared `SettingsSnapshot` instance per applied revision. Every
  settings-aware internal module MUST retain that complete instance and read
  only the fields it owns; tests MUST prove pointer identity and atomic
  replacement across Runtime, Market, and Context. Reduced configuration is
  allowed only at an external adapter boundary, where it MUST retain the
  source revision/fingerprint and MUST restart only when its projected values
  change. No adapter DTO or connection may be created before a complete
  runtime-applied snapshot exists.

### Roadmap-2 exit gate

Settings are a complete, persistent, versioned, catalog-backed module. The
runtime receives one exact accepted snapshot at a closed-session apply
boundary, shares that same immutable instance with every settings-aware
internal module, and pins that same identity at session open. Internal modules
must not create authoritative field-specific copies. Open sessions
cannot be edited. Closed sessions can be edited safely. Restart and corruption paths
are tested. The console is read-only with respect to runtime authority.
No settings operation blocks canonical ingestion or Position Risk. A blocked
repository integration proof demonstrates this independently of timing luck.

## Roadmap 3 — Bounded headless coordinator and lag telemetry

Implementation location: `versions/v2/` only. This completed phase remains the
non-blocking coordination contract for every later module.

- [x] 3.1 Define the normalized event ingress contract with monotonic revision,
  received timestamp, canonical timestamp, source identity, and failure state.
- [x] 3.2 Implement bounded canonical admission with stale/out-of-order
  rejection and explicit `IngressOutcome` classification.
- [x] 3.3 Implement separate bounded queues for publication, persistence, and
  diagnostics. Each queue MUST expose capacity, depth, high-water mark,
  saturation, drops, and coalesced-item counters.
- [x] 3.4 Keep canonical state and Position supervision on the critical
  in-memory path. They MUST NOT wait for publication, persistence, diagnostics,
  recovery, or rendering queues. Document the ownership and drop policy for
  every derived queue.
- [x] 3.5 Add stage envelopes for canonical, market, feature, thesis,
  opportunity, execution, Risk, Decision, and Shadow boundaries without
  inventing stage values that do not yet exist.
- [x] 3.6 Add lag telemetry for ingress, canonical, stage, publication, and
  persistence paths with p50/p95/p99/max fields and deadline misses. Expose
  queue depth/capacity/saturation/drops and supervision age in the same
  versioned runtime snapshot.
- [x] 3.7 Add deterministic tests for stale revisions, saturated publication,
  persistence, and diagnostics queues; prove bounded memory, coalescing,
  delayed consumers, and supervision continuity. The proof MUST show that a
  blocked derived queue does not block canonical acceptance.
- [x] 3.8 Add a runtime-service integration test proving the service publishes
  current snapshots while canonical state and supervision continue. The TUI
  MUST show `HEALTHY`, `DEGRADED`, or `SATURATED` with the affected queue and
  its reason; it MUST NOT calculate replacement metrics.
- [x] 3.9 Add the Roadmap-3 auditor review with queue, latency, memory,
  degradation, and deferred-authority evidence.

### Roadmap-3 exit gate

The coordinator accepts only ordered normalized events, remains bounded under
slow consumers, exposes lag and degradation explicitly, and never waits on
storage, diagnostics, recovery, or rendering. Canonical state and Position
supervision remain healthy when any derived queue is blocked or saturated. The
runtime-service snapshot contains measured coordinator and queue state, and the
console shows the affected queue, depth, capacity, drops, coalescing, and
reason. No downstream decision module starts before this gate passes.

## Roadmap 4 — Market data and canonical state

Implementation location: `versions/v2/` only. The exchange adapter is a data
boundary, not a decision module. It may produce evidence and unavailable
states, but it MUST NOT produce entries, Risk decisions, orders, or hidden
fallback values. Public market data is read-only and live execution remains
disabled.

### 4A. Contracts and adapter boundary

- [x] 4.1 Define `MarketInputPort`, normalized trade/depth/mark-price events,
  adapter errors, source metadata, and explicit availability/failure states.
  Binance payload types MUST remain inside the adapter crate.
- [x] 4.2 Add an asynchronous Binance public-data adapter with subscription
  management for trades, depth, mark price, funding, and open interest. The
  adapter MUST use bounded ingress, reconnect with bounded backoff, and never
  block canonical runtime, supervision, persistence, or TUI work.
- [x] 4.3 Normalize exchange timestamps, receive timestamps, symbol identity,
  event sequence metadata, and source uncertainty into V2 contracts. Preserve
  enough sequence information to validate order-book deltas downstream.

### 4B. Sequence safety and local order book

- [x] 4.4 Implement explicit connection/recovery states: `DISCONNECTED`,
  `CONNECTING`, `STREAMING`, `VALID`, `GAP_DETECTED`, `STALE`, `RECOVERING`,
  and `UNAVAILABLE`, with reason, timestamps, retry count, and last valid
  sequence.
- [x] 4.5 Implement snapshot-plus-delta local order-book reconstruction. Apply
  only valid sequences, reject out-of-order or overlapping-invalid updates,
  and recover asynchronously after a gap. Do not expose a stale book as valid.
- [x] 4.6 Support one reconstruction path with operator-selected `L1`, `L5`,
  `L10`, and `L20` views. Preserve bid/ask depth, spread, best levels, book
  age, sequence, and validity without duplicating reconstruction logic.
- [x] 4.7 Add freshness, gap, reconnect, and unavailable-book policies. A
  missing or invalid book MUST remain `UNAVAILABLE` or `INVALID`; it MUST NOT
  be converted into neutral evidence.

### 4C. Runtime integration and operator evidence

- [x] 4.8 Publish bounded canonical market state and provenance into the
  coordinator as `NormalizedEvent` plus a market-state envelope. Canonical
  acceptance MUST remain independent from persistence, diagnostics, recovery,
  and TUI publication queues.
- [x] 4.9 Extend the versioned runtime snapshot with connection state, source,
  last event age, last valid sequence, gap/recovery counters, book validity,
  selected depth view, and explicit failure reason. The TUI MUST render these
  values without calculating market health locally. It MUST show `LIVE PUBLIC`,
  `OFFLINE`, `VALID`, `STALE`, `RECOVERING`, and `UNAVAILABLE` distinctly,
  with semantic colors, reasons, and runtime-provided freshness bars.
- [x] 4.10 Extend Settings with explicit subscriptions, book depth, stale-data
  threshold, missing-data policy, disagreement policy, gap policy, reconnect
  limits, and recovery backoff. Settings changes remain closed-session only.

### 4D. Replay, integration, and audit proof

- [x] 4.11 Add characterization fixtures from real public payloads for trades,
  snapshots, valid deltas, out-of-order deltas, gaps, reconnects, stale data,
  invalid symbols, and unavailable authority.
- [x] 4.12 Add deterministic replay and integration tests proving that valid
  sequences reconstruct the same book, gaps trigger recovery, stale books are
  unavailable, and delayed recovery cannot block canonical ingestion or
  supervision.
- [x] 4.13 Add a bounded live smoke test using public data with no credentials
  and no order path. Record connection, event, sequence, freshness, queue, and
  memory evidence; make network-dependent tests opt-in and reproducible.
- [x] 4.14 Add the Roadmap-4 auditor review covering adapter isolation,
  sequence safety, recovery, freshness, memory bounds, provenance, and the
  explicit absence of decision or live-execution authority. The review MUST
  also verify stable panel responsibilities, aligned columns/rows, persistent
  header identity, deterministic resize behavior, and the V2 console principles
  in `versions/v2/adr/0003-console-observability-principles.md`.

### Roadmap-4 exit gate

Real public market data can enter V2 only through the market-input port. The
adapter normalizes events without leaking exchange types, reconstructs a
sequence-valid local book, marks gaps/stale data unavailable, recovers
asynchronously, and publishes measured state through the bounded coordinator.
The runtime and TUI show source, freshness, sequence, validity, recovery, and
failure reasons. Replay and characterization tests pass, the live smoke test
proves read-only ingestion, and no intelligence, Risk, Entry, Execution, or
live-order authority is enabled by this phase.

## Roadmap 5 — Operational horizon and multi-scale context

- [x] 5.1 Define and persist one `OperationProfile` owning the operator-selected
  operation horizon plus target, stop, timeout, maximum holding, decision
  cadence, expiry, costs, and uncertainty.
- [x] 5.2 Implement bounded incremental aggregators over canonical market/book
  state and expose `FastContext` and `SlowContext` observational snapshots for
  microstructure timing and structural/volatility regime. A versioned
  `ContextWindowPolicy` SHALL derive their time-, event-, or volume-based
  windows from the selected operation horizon. Derived windows must be visible,
  reproducible, exchange-agnostic, and not independently editable or able to
  create an entry authority.
- [x] 5.3 Separate `lookback window`, `forecast horizon`, `holding limit`, and
  `decision cadence` in contracts and tests; do not derive one from another
  without an explicit policy.
- [x] 5.4 Measure profile readiness, candidate coverage, signal-life decay, and
  net-value coverage across candidate operational horizons using replay-safe
  inputs; do not assume a fixed minute window is predictive.
- [x] 5.5 Add barrier-authority and unavailable-payoff tests. Missing target,
  stop, or timeout authority remains `UNAVAILABLE`; no constant micro-target
  fallback is permitted.
- [x] 5.6 Add operation-specific cost and uncertainty reconciliation, including
  fees, spread, slippage, impact, timeout erosion, and safety margin without
  double counting.
- [x] 5.7 Add read-only TUI evidence for operation profile, fast/slow context
  readiness, coverage, signal-life evidence, and dominant unavailable reasons.
- [x] 5.8 Add the auditor review proving that multi-scale context cannot bypass
  the single operation authority or manufacture profitability evidence.

## Roadmap 5A — Real-market observability slice

This is a bounded pull-forward of the market/book foundation from Roadmap 10.
It exposes only Roadmap-4/5 evidence and MUST NOT implement thesis,
opportunity, Risk, Entry, execution, targets, utility, or trade signals.

- [x] 5A.1 Define a versioned `MarketVisualSnapshot` with explicit source,
  timestamp/age, validity, sequence, trade/mark/mid/microprice, referenced
  change, spread, imbalance, realized volatility, bounded depth, and price
  series contracts.
- [x] 5A.2 Implement a runtime-owned, time-coalesced, bounded price-series and
  depth projector; prove fixed memory under faster raw input and preserve
  detach/reattach consistency.
- [x] 5A.3 Extend bounded operator publication and its wire mapping with the
  complete visual snapshot, explicit option/unavailable encoding, and
  round-trip contract tests.
- [x] 5A.4 Refactor the console Market workspace into its own rendering module
  before adding behavior; keep all domain calculations in runtime-core.
- [x] 5A.5 Render a price header with current trade/mark, direction, explicit
  reference interval, source, authority, age, and sequence.
- [x] 5A.6 Initially render a Ratatui line chart from the bounded runtime series
  with deterministic axes, empty/single-point handling, and no candle fiction.
  Superseded at the operator surface by 5A.16; retained as implementation
  history rather than a current UI requirement.
- [x] 5A.7 Render an ordered bid/ask ladder with aligned price, quantity,
  cumulative quote depth, and proportional presentation-only depth bars.
- [x] 5A.8 Render mid, microprice, spread, imbalance, volatility, context
  coverage/readiness, gap/recovery, and last-known/non-authoritative states.
- [x] 5A.9 Add deterministic `TestBackend` coverage for valid, stale/gap,
  unavailable, detach/reattach, narrow, and resized rendering; prove slow
  rendering cannot affect canonical ingestion or supervision.
- [x] 5A.10 Run the full validation ring and a bounded credential-free Binance
  public-data usability proof; record source, boundedness, correctness,
  limitations, and auditor decision.
- [x] 5A.11 Remove visual projection and snapshot encoding from the canonical
  path. Publish one reusable processed `MarketObservationSnapshot` through a
  capacity-one non-blocking bypass, project on a secondary worker, serve TUI
  reads from a cache, expose visual drops, and prove 1,000 canonical events
  continue while the visual consumer remains saturated.
- [x] 5A.12 Merge Runtime health and Queues & lag into one responsive
  full-workspace view with a critical-path summary, aligned latency
  distribution, semantic queue gauges, complete bounded-queue counters, and a
  deterministic compact layout; remove duplicated navigation and metrics.
- [x] 5A.13 Propagate each accepted closed-session market-settings revision to
  the canonical market owner and active adapter. Reset symbol/depth evidence
  until a fresh exchange snapshot arrives, reject late events from the prior
  symbol, restart an active adapter on revision change, and distinguish
  selected versus runtime-applied pair/depth in the TUI. Prove L5 -> L20 ->
  L10 application and a balanced bounded viewport for deep books.
- [x] 5A.14 Redesign Overview and Settings as responsive, grouped workspaces
  with stable rows, aligned selected/saved/applied authority, explicit operator
  guidance, and deterministic compact rendering. Make the independent operator
  snapshot cache lossless with respect to concurrent TUI readers so saturated
  publication, persistence, or diagnostics queues remain visible without
  freezing the console. Prove the TUI observes but does not drain those queues.
- [x] 5A.15 Correct Settings comparison-table geometry so property labels,
  `SELECTED`, `SAVED`, and `RUNTIME` headers and every value share one reusable
  fixed-column definition. Remove repeated authority words from data cells and
  add coordinate-level Ratatui regression tests for market, leverage, and
  identity rows at normal width.
- [x] 5A.16 Retire the observed-price chart from the Market workspace, promote
  the order-book ladder to the primary region, and keep runtime-calculated
  context aligned beside it. Preserve current price/change in the header and
  reserve future screen composition for versioned downstream module snapshots;
  do not invent placeholder Thesis, Opportunity, or Risk authority.

## Roadmap 5B — Institutional market evidence collection

This phase remains pre-predictive. It collects a finite set of economically
distinct public evidence families, proves point-in-time quality, and records
reproducible datasets. It MUST NOT add targets, trade direction, Risk gates,
execution authority, or an open-ended indicator catalog.

- [x] 5B.1 Freeze an evidence registry for executed flow, liquidity dynamics,
  derivatives pressure, partial forced flow, spot/perpetual confirmation, and
  existing volatility/activity context. For each family document hypothesis,
  theoretical source, formula, unit, expected horizon, source contract,
  limitations, missing-data policy, version, and explicit rejection criteria.
- [x] 5B.2 Extend the complete Settings contract with explicit Binance Futures
  and Spot evidence subscriptions, open-interest polling cadence, source-
  specific freshness, maximum cross-source join skew, evidence-set version,
  and dataset policy. Keep edits closed-session-only and preserve one shared
  immutable Settings authority.
- [x] 5B.3 Define normalized point-in-time contracts for futures aggressor
  trades, mark/index/funding, sampled open interest, liquidation snapshots, and
  spot reference events. Preserve venue, instrument, event time, receive time,
  sequence/sample identity, source revision, freshness, and explicit partial
  or unavailable authority.
- [x] 5B.4 Add the first RED contract/fixture suite for valid, stale, missing,
  out-of-order, disconnected, rate-limited, delayed-open-interest,
  partial-liquidation, and excessive cross-source-skew cases before adding any
  new production behavior.
- [x] 5B.5 Extend the Binance Futures adapter with aggregate-trade aggression
  and mark/index/premium/funding evidence while preserving exchange payloads at
  the external boundary and proving reconnect/subscription behavior.
- [x] 5B.6 Add a separately bounded open-interest poller with rate-limit,
  backoff, sample identity, observed cadence, and stale/unavailable behavior;
  never present sampled open interest as an event-complete stream.
- [x] 5B.7 Add forced-liquidation snapshot ingestion with explicit partial-
  coverage semantics, side/quantity/price provenance, bounded burst handling,
  and tests proving it cannot be labeled total liquidation volume.
- [x] 5B.8 Add a Binance Spot reference adapter for the configured underlying
  pair with synchronized trades and the minimum price/book evidence required
  for spot/perpetual confirmation. Do not add another venue in this phase.
- [x] 5B.9 Implement a separate bounded Market Evidence stage after canonical
  source state. Keep the sequence-valid book as liquidity-state authority and
  expose small independent calculators for executed flow, liquidity dynamics,
  derivatives pressure, and spot/perpetual confirmation.
- [x] 5B.10 Implement executed-flow evidence for signed quote notional, buy/sell
  imbalance, event/volume intensity, size concentration, and persistence using
  bounded incremental windows. Prove units, sign convention, warm-up,
  freshness, fixed memory, and deterministic replay.
- [x] 5B.11 Implement liquidity-dynamics evidence for multi-level OFI, depth
  addition/withdrawal, depletion, replenishment, absorption/resilience inputs,
  and cause uncertainty. Never classify every depth reduction as a
  cancellation or execution without supporting public evidence.
- [x] 5B.12 Implement derivatives-pressure evidence for mark/index divergence,
  premium/basis, funding state, open-interest change, and liquidation bursts.
  Preserve each component independently so missing sampled inputs cannot be
  replaced by zero or hidden inside one score.
- [x] 5B.13 Implement spot/perpetual confirmation with latest-common-time,
  join-skew, overlap coverage, lead/lag evidence, and divergence. Reject future
  leakage and mark the family partial/unavailable when alignment exceeds its
  policy budget.
- [x] 5B.14 Add one versioned Evidence Snapshot with per-family value, unit,
  source, event/receive time, freshness, coverage, authority, limitation,
  definition version, and status lifecycle: `PROPOSED`, `COLLECTED`,
  `QUALITY_VERIFIED`, `VALIDATED_FOR_RESEARCH`, or `REJECTED/REDUNDANT`.
- [x] 5B.15 Add an asynchronous segmented market-dataset recorder with
  schema/feature versions, source identities, event/receive time ranges,
  counts, gaps, checksums, completeness manifests, retention, and explicit
  incomplete ranges. Prove slow storage never blocks canonical processing or
  supervision; keep this dataset separate from the Roadmap-9 decision ledger.
- [x] 5B.16 Measure per-source cadence/coverage, age/receive lag, sequence/gaps,
  reconnect and rate-limit state, drops/coalescing, queue occupancy/high-water,
  processing p50/p95/p99/max, memory, recorder lag, and cross-source join skew.
  No performance or quality claim may be accepted without a repeatable harness.
- [x] 5B.17 Extend the read-only Market workspace with aligned Flow, Liquidity,
  Derivatives, and Spot/Perpetual evidence supplied by the runtime. Show
  freshness, coverage, partial/unavailable reasons, and source limitations;
  retain the primary book region and add no local calculations, decorative
  charts, or directional signal.
- [x] 5B.18 Run the TDD validation ring: capture the initial failures, pass
  narrow calculator/adapter suites, contract and replay suites, bounded
  saturation/load tests, manifest verification, deterministic TUI tests, and a
  credential-free Binance Futures/Spot smoke test.
- [x] 5B.19 Produce a collection-quality and redundancy report using strictly
  point-in-time datasets. This phase may reject incomplete or redundant
  families, but it MUST NOT promote predictive evidence; Roadmap 6 requires a
  separate temporal holdout and ablation before consuming any family.
- [x] 5B.20 Complete the auditor review proving finite scope, source honesty,
  point-in-time correctness, reproducibility, bounded non-blocking behavior,
  operator clarity, and zero decision authority.
- [x] 5B.21 Remediate the Binance 2026 Futures WebSocket route migration by
  separating depth/book traffic onto `/public` from aggregate trades,
  mark/index/funding, and partial liquidations on `/market`. Expose independent
  route health, make compact TUI unavailable reasons visible, and strengthen
  the credential-free smoke proof so book traffic alone cannot satisfy the
  Futures evidence gate.
- [x] 5B.22 Define and document distinct `source_event`, local `received`,
  `canonical_accepted`, `evidence_ready`, and `persisted` timestamp semantics.
  Separate source-receive lag, canonical-processing latency, end-to-end age,
  evidence-processing latency, and recorder lag; never alias stages or clamp
  invalid clock order into a measured zero.
- [x] 5B.23 Add failing-first regression tests reproducing zeroed canonical
  latency, aliased ingress/canonical metrics, the hardcoded Market Evidence
  current value, empty-window zero fiction, and source clock skew.
- [x] 5B.24 Implement bounded latency distributions with current, sample count,
  window capacity, p50/p95/p99/max, and `NO_SAMPLES`/`WARMING`/`READY`
  authority for Futures public, Futures market, Spot, sampled Open Interest,
  canonical processing, Market Evidence, and recorder paths.
- [x] 5B.25 Extend the versioned operator snapshot and append-only wire contract
  with the complete latency distributions. Keep the TUI presentation-only,
  remove every hardcoded latency value, and render aligned semantic rows in
  normal and compact layouts.
- [x] 5B.26 Prove source clock skew, empty and warming windows, bounded memory,
  socket round-trip compatibility, saturated observer lanes, and delayed
  recorder behavior without blocking canonical processing or supervision.
- [x] 5B.27 Add a repeatable credential-free live telemetry harness that
  verifies nonzero sample accumulation and internally consistent percentile
  ordering without using network success as the only correctness proof.
- [x] 5B.28 Re-run the complete validation ring and amend the Roadmap-5B audit
  with measured latency semantics, remaining clock limitations, and an
  explicit auditor decision before restoring the phase to complete.

### Roadmap-5B exit gate

All six declared evidence families have versioned contracts, deterministic
RED-to-GREEN tests, source-quality telemetry, explicit limitations, replayable
dataset manifests, and an understandable read-only operator surface. Binance
Futures/Spot smoke tests and saturation tests pass without blocking canonical
processing. Every latency family preserves its own clock semantics and bounded
distribution readiness; empty or skewed measurements are never presented as
zero. No family is silently promoted to prediction, and Roadmap 6 remains
blocked until this corrective telemetry closure plus temporal validation and
ablation admit its inputs.

## Roadmap 5C — Canonical internal measurement units

This is a foundation correction, not a feature or predictor. It applies to all
production crates under `versions/v2/` and MUST preserve existing authority,
boundedness, replay behavior, and external compatibility.

- [x] 5C.1 Inventory every production cross-module quantitative field and
  freeze `measurement-contract-v1`: time, bps, fraction, ratio, quote-per-base
  price, base quantity, quote amount, rates, and dimensionless counts.
- [x] 5C.2 Add RED tests for checked seconds/milliseconds-to-microseconds,
  fraction/bps conversion, finite/range validation, quote-notional arithmetic,
  stable unit codes, and unknown-unit rejection.
- [x] 5C.3 Implement the framework-neutral runtime-core measurement module and
  migrate internal conversion arithmetic to that single owner. Settings and
  exchange/provider representations remain explicit boundary inputs only.
- [x] 5C.4 Replace free-form evidence units with the closed typed unit contract;
  preserve append-only socket compatibility and record the measurement
  contract version in evidence and dataset schemas/manifests.
- [x] 5C.5 Audit and migrate every current V2 production module so public scalar
  fields use a semantic type or explicit unit-qualified name. Add an
  architecture guard that rejects ambiguous fields and duplicated conversion
  constants outside their declared boundary/formatting owners.
- [x] 5C.6 Keep the TUI presentation-only: render labels from typed snapshot
  units and use shared formatting helpers for human-readable time and percent;
  add normal/compact deterministic rendering tests.
- [x] 5C.7 Run unit, workspace, wire, dataset, replay, architecture,
  file-length, and runtime-stabilization validation; record the Roadmap-5C
  inventory/auditor decision and only then authorize Roadmap 6.0.
- [x] 5C.8 Add failing-first contract tests proving every temporal value in the
  accepted/applied Settings snapshot is already canonical microseconds, the
  same complete snapshot allocation reaches all internal modules, and no
  consumer-side Settings conversion accessor is required.
- [x] 5C.9 Introduce the current canonical Settings persistence schema and
  migrate supported legacy seconds/milliseconds exactly once while loading.
  Validate legacy identity before migration; fail closed on corrupt,
  overflowing, or unsupported records.
- [x] 5C.10 Migrate operation policy, context, reusable market observations,
  operator snapshots, wire transport, and TUI formatting to canonical temporal
  fields. Human seconds/minutes remain presentation-only.
- [x] 5C.11 Translate canonical microseconds to `Duration` only in external
  adapter DTO construction, retaining source revision/fingerprint and restart
  semantics. Remove obsolete internal Settings conversion accessors.
- [x] 5C.12 Strengthen the repository guard so internal production contracts
  cannot reintroduce temporal `_secs`/`_ms` fields or consumer-side Settings
  conversion. Explicitly allow provider, persistence-migration, and
  presentation boundaries.
- [x] 5C.13 Run narrow RED/GREEN, persistence migration, wire compatibility,
  replay, workspace, strict lint, architecture, file-length, and bounded
  runtime validation; amend the Roadmap-5C auditor review before restoring
  Roadmap 6.0 as the frontier.

### Roadmap-5C exit gate

Every current internal quantitative boundary is covered by the versioned unit
matrix. Accepted Settings are persisted and distributed in canonical units;
no internal consumer normalizes operator units. Boundary conversions are
centralized and tested; no arbitrary unit text or ambiguous production scalar
remains; wire/dataset/TUI consumers retain explicit unit identity; legacy
records migrate once; and canonical processing remains bounded and
non-blocking.

## Roadmap 6 — Thesis and online opportunity

Planning revision2026-12-02; implementation authorized2026-12-03 and base
tagv1.0.0 remains preserved. This section supersedes the old6.0 runtime-replacement
instruction. Research/planning preceded the approved technical implementation,
which is complete through6.5.3;6.6 independent review is closed after narrow
generation/completion fixes. The separately authorized
6.0c/6.5.2 bounded attempt closed INCONCLUSIVE, not predictive admission or
authorization for a new capture/fitting campaign.6.2.2 remains OPEN.
Exact modules/budgets:versions/v2/contracts/roadmap-6-analysis-plan.md.
Research:versions/v2/research/roadmap-6-analysis-research.md.

2026-12-03 order-book planning extension: all five book modules are in scope.
Exact definitions/Settings/TDD: versions/v2/contracts/order-book-analysis-plan.md.
Execution order after approval is 6.0 -> book-input portion of6.1.1/6.1.2 -> 6.B0..6.B7 ONE AT A
TIME -> 6.1.3/6.1.4/6.1.5 -> evaluation/admitted opportunity/publication exits.
The B0/B1/C1 benchmark keeps six inputs; five descriptive book families do not
silently become predictors. Code/TDD approved by the operator on 2026-12-03.
6.0c was subsequently frozen for the bounded6.5.2 attempt; no long capture/fitting
is implied. Initial manifest:
versions/v2/contracts/manifests/book-analysis-initial.md.

- [x] 6.0 Audit existing input/extension seams read-only and freeze the first
  slice manifest: exact reusable typed publications, missing ports, permitted
  source touches, compatibility proof and disable path. No lock/queue/owner
  replacement, source duplication or migration of the working base.
- [x] 6.0a.1 Deliver the primary-paper/public-institution research report with
  formula/input distinctions, horizon limits and finite priority/disposition
  inventory; explicitly distinguish collected quality from predictive value.
- [x] 6.0a.2 Define the replaceable layer, small modules, acceptance proposals,
  dependency order and finite RED/GREEN plan; reconcile roadmap/design/specs.
- [x] 6.0a.3 Document each current metric's identity, native publication/owner,
  input/formula/unit/domain, clock/window, quality and missing behavior in
  versions/v2/contracts/analysis-metric-interfaces.md. Distinguish existing
  contracts from conditional metadata/read-port gaps and unimplemented new API.
- [x] 6.0a.4 Specify the closed first calculation scope in layer-plan section 2A:
  six exact reused predictors, descriptive sign agreement/conflict, B0/B1/C1
  center and q10/q50/q90, endpoint/label and scoring formulas, required inputs,
  unavailable behavior and explicit deferrals. This is planning, not code approval.
- [x] 6.0a.5 Plan all five book modules individually with sources/hypotheses,
  formula/unit/coverage/region contracts, same complete Settings Arc, bounded
  RED/GREEN/acceptance, sequential dependencies, cached TUI publication and
  explicit later predictive admission. Reconcile roadmap/specs/deferrals.
- [x] 6.0b Record the operator's explicit decision on the report, implementation
  slices and validation budgets. STOP before production code until approved;
  a planning-complete CLI result or silence does not satisfy this task.
- [x] 6.0c After approval, freeze B0/B1/C1 inputs, outcome/horizon, model versions,
  chronology, fit/calibration sizes, dependence treatment, three test blocks,
  scoring/ablation criteria and finite campaign/retention ceiling. No campaign
  starts merely because an inference module can run.
  Authorized2026-12-03 by the explicit6.5.2 execution request. Frozen protocol
  and finite available-cohort budget: versions/v2/contracts/manifests/
  statistical-study.md.128fit/128calibration/166+167+167test, fixedridge1,
  1000fixedseedrun-weightedcircularblock10bootstrap,4diagnostic removals,
  whole4096row/16MiB cap;<=60s available-data attempt. No raw capture/retry or
  default Settings substituted for absent real authority. Study outcome may
  legitimately be INCONCLUSIVE; this does not admit predictive6.2.2.
- [x] 6.1.1 Add only the independent analysis contract package: versioned input,
  result, reason, estimator port and model/admission identity. Book and baseline input/model/admission/estimator
  types are implemented in independent modules. Pin invalid schema,
  units, provenance and ranges with failing tests before behavior.
  Preserve normalized provider-independent semantics/capability requirements;
  do not implement deferred alternative-market adapters or a connector framework.
  Bind selected inputs to their metric registry contract; test unit/namespace,
  scope/window, zero/missing, selected-input loss and compatibility independently.
- [x] 6.1.2 Add pure input admission using the same complete Settings Arc:
  causal clocks, source-specific generations, quality, coverage and skew.
  Book admission and native context/flow/liquidity admission are implemented.
  Reject future/stale/mixed inputs; retain valid independent optional sections.

### Sequential book-analysis slices — complete each before the next

All24 book tasks below are implemented and source-bound evidence is sealed.
Their individual checkboxes/receipts, not planning completion, establish that
status. Each slice qualified only new/invalidated proofs and cleaned its owned
artifacts. The same total analysis budget applies across all modules.

- [x] 6.B0.1 Audit the actual deep immutable input and freeze a narrow contract/
  source-touch manifest: supported price range per side, L1000-bound coverage,
  grid, clocks, generations, complete Settings, output IDs/units and old readers.
  No TUI ladder, duplicate book, collector or canonical-owner rewrite.
- [x] 6.B0.2 Write bounded RED for proposed full-object Settings validation,
  CLOSED Apply/OPEN rejection, legacy decode/default OFF, hash/no-op save,
  `Arc::ptr_eq` across all five modules, wrong allocation rejection and stale job.
- [x] 6.B0.3 Implement only the compatible Settings/contract manifest to GREEN;
  keep canonical units/full Arc, validate capacity arithmetic before Apply and
  seal one affected Settings/reader ring. No private reduced module configs.
- [x] 6.B1.1 RED: profile numeric oracle, exact band edges, empty versus uncovered,
  asymmetric depth, invalid grid/overflow, visual L5/L20 independence.
- [x] 6.B1.2 GREEN: one shared distance-band traversal and marginal/cumulative
  quote profile over deepest supported input; preserve per-band quality/identity.
- [x] 6.B1.3 Accept profile purity/source immutability, formula/measurement version,
  deterministic rounding and bounded output. Reuse unchanged source proofs.
- [x] 6.B2.1 RED: 300/100 imbalance=0.5, negative/extreme cases, empty/empty None,
  incomplete far region, marginal/cumulative mismatch and invalid identity.
- [x] 6.B2.2 GREEN: pure imbalance from accepted profile, no second level scan,
  missing-as-zero or alias to native whole-region imbalance.
- [x] 6.B2.3 Accept independent near/far quality, canonical Ratio/version and
  propagation of required-input loss without erasing valid independent bands.
- [x] 6.B3.1 RED: largest-level share/ties, interior gap/tick oracle, one-level
  versus empty, edge/truncation and no inferred out-of-support gap.
- [x] 6.B3.2 GREEN: concentration/gap summaries from shared profile traversal;
  publish actual price/region/coverage with no support/resistance/spoofing claim.
- [x] 6.B3.3 Accept deterministic bounded summaries and missing distinctions;
  register their project definitions and literature limits next to formula proof.
- [x] 6.B4.1 RED: same-price sampled occupancy/run oracle, rank/midpoint movement,
  replaced candidate, missing cadence, loss/generation/reset/expiry and capacity.
- [x] 6.B4.2 GREEN: compact bounded absolute-price anchor tracker, qualified-time
  occupancy and separate temporal coverage; never store a rolling book archive.
- [x] 6.B4.3 Accept warm-up, unknown intervals and explicit partial tracking;
  no assertion of individual-order or between-sample continuous survival.
- [x] 6.B5.1 RED: matched-price additions/reductions, moving-midpoint/no artificial
  flow, fixed-region episode 100->60->80->96, deeper drop/over-recovery,
  zero baseline, insufficient coverage, gap/reset and censored expiry.
- [x] 6.B5.2 GREEN: one bounded previous/current price merge in fixed regions;
  freeze episode denominator/anchor and publish sampled recovery time bracket.
  Do not reuse moving-band deltas or identify cancellation versus execution.
- [x] 6.B5.3 Accept canonical quote/Ratio/time identity, source-local failure,
  bounded state/expiry and explicit distinction from legacy liquidity evidence.
- [x] 6.B6.1 Publish one optional versioned BookAnalysisSnapshot with all five
  module outputs/reasons, clocks/coverage/full Settings identity; test old reader,
  absent section and consumer selection without recalculating features.
- [x] 6.B6.2 RED/GREEN for aligned band columns, applicable imbalance bars,
  concentrations/gaps, sampled persistence and recovery status in narrow/wide
  TUI; preserve settings/session/Ctrl+P. One bounded usability review.
- [x] 6.B6.3 Run one scoped new-lane failure/lag/memory proof after composition:
  same total 8MiB budget, bounded leases/records, timeout/replacement, blocked
  TUI/storage and continued base progress; seal evidence/clean owned artifacts.
- [x] 6.B7.1 RED/GREEN for predictor feature selection from the SAME immutable
  book publication: exact formula/region/window/units, causal provenance,
  required/optional schema, full Settings identity and invalid/missing rejection.
- [x] 6.B7.2 Freeze one-by-one prospective hypotheses for profile, imbalance,
  structure, persistence and recovery against a frozen comparator, <=2 new
  scalars per family/<=16 inference scalars. No change to six-input B0/B1/C1.
- [x] 6.B7.3 Document separate trial/time/memory approval before any extension
  study; fresh later holdout for outcome-selected candidates, matched-origin
  diagnostics and ACCEPTED/REJECTED/INCONCLUSIVE without automatic retries.

Closure2026-12-03: 6.B0..6.B7 =24/24. Last six: unified ANALYSIS1 on the existing
socket, shared full-Arc worker/cache/TUI/predictor selection, finite new-lane proof,
renderer usability review and independent findings resolved. Evidence/report:
versions/v2/audits/roadmap-6-book-attachment.md. Future hypotheses and finite
study gate: versions/v2/contracts/book-predictor-extension.md. Whole Roadmap6
and6.0c are NOT closed; no model/campaign admission follows automatically.

### Baseline and prediction — after the book slices

- [x] 6.1.3 Add reuse-only feature selection for book/context/executed flow/
  liquidity; preserve existing meanings and source authority. No recomputation
  for the TUI, event OFI from coalesced frames or observer-depth truncation.
  Closure2026-12-03 for6.1.1–6.1.3: pure typed native publications, current
  source-specific admission and exact six-slot selection; no changes to collection
  or the existing book selector. Model results bind the original request Arc and
  accepted admission. Legacy missing lineage stays explicit until outer6.3 binding.
  Contract/evidence: versions/v2/contracts/baseline-input-selection.md and
  versions/v2/audits/baseline-input-selection.md. No estimator algorithm/study.
- [x] 6.1.4 Add the replaceable B0/B1 baseline and sole C1 challenger implementation
  and bounded model
  artifact loading boundary; no inline fit and no assumed confidence/target.
  Prove substitution by two deterministic estimators behind the same port.
  Preserve section 2A's four B1 inputs plus two C1 inputs, native units,
  earlier-fit/calibration chronology and ordered residual quantiles.
  Closure2026-12-03: immutable B0/B1/C1 through the existing port; exact
  coefficients/residual fit/content identity and causal origin/expiry; bounded
  separate artifact adapter with one persistent optional worker/result slot.
  16 new tests plus scoped compatibility/quality gates; no old approved suite,
  fitting or runtime activation. Contract/evidence: versions/v2/contracts/
  baseline-estimators.md and versions/v2/audits/baseline-estimators.md.
- [x] 6.1.5 Add descriptive thesis and explicit invalidation/support/conflict
  evidence. Keep ADVISORY without predictive probability until empirical admission;
  transient fast deterioration must not silently rewrite structural context.
  Initial thesis is section 2A's descriptive tuple/sign mapping, not a new
  structural trend/regime classifier or a weighted probability score. Slow
  volatility is context; coincident fast/slow book points are not two votes.
  Closure 2026-12-03: versioned six-slot descriptive snapshot, joint sign tuple,
  named support/conflict/missing reasons and per-reading/common expiry. The same
  full Settings/original input Arcs and shared current-watermark qualification
  bind construction/reuse; no source/base changes or model/order authority.
  Nine NEW tests, one changed-source cohort, strict scoped quality and resolved
  independent review. Contract/report: versions/v2/contracts/descriptive-thesis.md
  and versions/v2/audits/descriptive-thesis.md. Later 6.3 retains the existing lane.
- [x] 6.2.1 Add horizon-specific opportunity contract and unavailable path:
  ordered quantiles, expiry and uncertainty; next-tick and H-minute models cannot
  substitute for each other. No constant micro-target fallback.
  Closure 2026-12-03: checked immutable OpportunitySnapshot, typed time/NextTick
  distinction, fixed terminal quantile uncertainty, exact source/request/full
  Settings Arcs and original expiry. Invalid candidates become numeric-free
  Unavailable with explicit reason, without holding rejected result/history.
  Shared construction/reuse checks qualify current owners, causal origin and the
  same remaining 8MiB budget. Nine NEW tests, bounded cohort and read-only review
  passed; no base/formula/dependency/Settings/runtime/TUI or existing test edit.
  Contract/report: versions/v2/contracts/horizon-opportunity.md and
  versions/v2/audits/horizon-opportunity.md. 6.2.2 still waits for6.5; next ungated
  technical slice is6.3.1, not a production predictive admission.
- [ ] 6.2.2 After6.5 statistical admission, connect only accepted estimator and
  feature-set versions to predictive opportunity; missing/rejected/inconclusive
  inputs remain collected-only or unavailable rather than silently neutral.
  NEW capture authorization2026-12-07: start ONE fresh calendar-v3 native study
  with qualified rss-observer-v1, same saved/full Settings and all original
  statistical/resource limits. Compile only; no approved tests/readiness replay,
  old rows, auto-retry or extension. Verify actual native anchor plus complete
  RSS observations; record run/result in audits/rss-live-study.md under V2 and
  RESUME.md. This checkbox stays OPEN until genuine accepted current handoff.
  RSS engineering QUALIFIED:22 distinct NEW cases GREEN, independent ACCEPT,
  native/Rust/Settings/statistical criteria and sealed data unchanged. All
  deadlines, excess/exit and cleanup failures are bounded. Report: versions/v2/
  audits/rss-supervision.md. No replacement capture/Release or approved replay;
  this closes operational maintenance only and leaves this checkbox OPEN.
  RSS maintenance2026-12-07: one-run interruption by ps sampling timeout.
  Qualify controller-only asynchronous bounded RSS observation with NEW TDD,
  2s probe/30s maximum unverifiable gap, unchanged512/64MiB. Genuine process exit,
  excess, source/disk/Settings/study limits remain terminal. No new capture,
  Rust rewrite or old-body replay. Manifest: versions/v2/contracts/manifests/
  rss-supervision.md. Engineering closure does not close this statistical box.
  NEW execution authorization2026-12-07: launch ONE fresh calendar-v3 empirical
  attempt after compile-only Release build/cleanup; no approved test or readiness
  replay. Same full Settings and fixed128/128/500/counts/thresholds112h/resources.
  No old outcomes, automatic retry or extension. Record run/status/terminal result
  in versions/v2/audits/calendar-live-study.md and RESUME.md. Mark this task only
  after genuine statistical acceptance AND ordinary current opportunity handoff.
  Current2026-12-06: define AND implement reconstruction-aware protocol v3 under
  versions/v2/contracts/manifests/calendar-procedure-study-v3.md. Literature and
  independent method review -> distinct protocol/private authority -> NEW causal
  TDD/calendar Gaussian multiplier inference -> existing worker/sink/selector ->
  independent source review/static qualification/cleanup. Preserve native raw
  epochs/guards and128/128/500/thresholds/caps; v2 semantics/results unchanged.
  NO new capture is authorized. Protocol engineering cannot check this box.
  Protocol engineering QUALIFIED:16 NEW cases GREEN, independent method/core/
  integration ACCEPT, scoped static checks PASS. Reuse existing actor/full Settings/
  native port/sink via explicit future --calendar; source/native guards unchanged.
  Report: versions/v2/audits/calendar-protocol-v3.md. No empirical run, restart or
  Release deployment. This checkbox and55/56,199/234 counts remain unchanged.
  Maintenance2026-12-06: the latest study is TERMINAL INCONCLUSIVE/Discontinuous
  with two common valid test outcomes. Correct only proven native-generation
  defects under versions/v2/contracts/manifests/native-generation-integrity.md:
  new causal RED/GREEN, loss/overflow ordering, same full Settings, no base or
  statistical-policy rewrite, independent review and cleanup. NO new validation
  is authorized. This maintenance does not close this statistical checkbox.
  Source correction CLOSED:10 NEW cases GREEN5.81s, independent ACCEPT and
  scoped static checks; owned build removed. Proof/limitations/launcher caveats:
  versions/v2/audits/native-generation-integrity.md. Genuine raw epochs remain.
  Current correction2026-12-05: real attempt ended INCONCLUSIVE at06:23,
  with zero C1/mature rows. Follow contracts/manifests/c1-input-repair.md in V2:
  pin operational versus source failures; add bounded typed sampled witnesses;
  correct native capture/label timing and latest-pair scope; prove real C1-origin
  H10min maturity within one85min operational qualification. Preserve earlier
  tests/receipts and actual full Settings; no new statistical attempt or model
  admission is implied. This checkbox remains statistical, not an engineering proxy.
  Operational correction CLOSED2026-12-05: same full Settings revision1/
  fingerprint871e780ecaa5e7b6; ordinary service/TUI74 C1 rows and1 valid H10min
  maturity; native qualifier41 six-field origins and1 causal maturity within
  4215.858s/5100s. The actual endpoint preceded its deadline by141564us; the
  negative return was accepted.37 NEW scoped cases and independent source/receipt
  review accepted; approved suites not replayed, owned processes/artifacts retired.
  Report: versions/v2/audits/c1-input-repair.md. No predictive admission:
  a compatible frozen statistical protocol and separate real campaign remain
  deferred. Keep6.2.2 unchecked and counts55/56,199/234 unchanged.
  New execution2026-12-05: implement the fixed real adaptive-procedure protocol in
  versions/v2/contracts/manifests/live-procedure-study.md, with same full actual
  Settings and existing native cache/learner. Thirty-nine distinct new finite cases
  now pass, plus scoped architecture/unit guards; independent handoff review
  resolved. One180s native preflight exposed bounded flow retention pressure;
  explicit active-window resource policy and transient-slot correction have new
  finite RED/GREEN proof. Legacy semantics/formulas/Settings/quality gates remain
  unchanged. Next: one fixed campaign with early bootstrap failure, source-bound
  audit, resource limits and no score-driven retry. Neither synthetic500-row proof nor
  running acquisition satisfies this unchecked empirical gate. No Risk7/8 work.
  Execution request2026-12-04 authorizes necessary authentic evidence; operator
  selects BTCUSDT/H10min. Preflight/independent live-feasibility findings:
  versions/v2/audits/real-evidence-feasibility.md. Before acquisition, resolve
  trained-model scope clarification and preregister a distinct real-clock
  protocol: truthful actual timestamps plus slot identities/bounded lateness,
  finite pre-test sealing gap, explicit omission/epoch/re-warm rules and frozen
  candidate allowances/hard duration cap. Preserve v1/counts/acceptance criteria;
  no backdating, automatic score-driven extension or raw archive. New bounded
  scheduler/collector/admission TDD only, existing native ports/cache/full
  Settings, no base rewrite or approved-test replay. Then obtain qualified real
  common-origin evidence; connect ONLY admitted versions. No feed/session,
  corrected protocol, collector or new model integration is claimed yet.
  Pilot closure2026-12-04: selected short operational pilot CLOSED within original
  cutoff; interrupted window/193.03s gap and two client defects preserved. Final
  phase704.73s/703samples,58372events/final VALID1000x1000, identical Settings;
  sampled RSS44.79/3.41MB and reported ownership within existing limits. DEBUG
  latencies/deadline misses are material; no performance/admission PASS. Nine
  NEW finite client cases only. Report versions/v2/audits/live-validation-pilot.md.
  Source/algorithm crates unchanged; original6.2.2 stays OPEN/INCONCLUSIVE with
  absent comparative outcomes/scores. Separate bounded performance diagnosis and
  native real-clock procedure study/admission remain; no automatic capture,
  threshold reduction, approved-test replay or Risk/execution activation.
  Current statistical execution2026-12-05: follow the distinct sampled protocol
  in versions/v2/contracts/manifests/sampled-procedure-study.md. Keep the actual
  full pilot Settings;128/128/500 and all scoring/dependence thresholds unchanged.
  Add only protocol-bound sampled authority, accepted native suspension/dedup
  semantics and irreversible short-run early refusal. ONE112h maximum attempt,
  first4h bootstrap gate,512/64MiB RSS and16+4MiB disk. No readiness/test replay,
  base rewrite or automatic retry. Running/INCONCLUSIVE does not check this task.
  The first sampled launch stopped at65s/3origins/0C1/0mature with
  MissingProvenance. Its sealed result stays INCONCLUSIVE. The preregistered
  conditional correction in sampled-procedure-study.md fixes only cached-stale
  deferral/pre-floor classification; four NEW causal cases, independent review,
  then ONE fresh replacement under identical limits. No third attempt.


  NEW user authorization2026-12-06: native-reference acceptance correction under
  versions/v2/contracts/manifests/native-reference-acceptance.md, finite new-only
  tests, same full Settings, independent review and ONE fresh actual study.
  Busy state reads and duplicate invalid publications must not manufacture new
  source-loss boundaries; genuine loss/safety/freshness guards remain. Retain
  all original counts/thresholds/time/memory caps and sealed prior outcomes.

- [x] 6.3.1 Add small deterministic explanation mapping from exact input/model
  references to supporting/conflicting/unavailable reasons. Agreement count is
  not a calibrated probability; no duplicated market calculation.
  Closure2026-12-03: six bounded precomputed rows, separate thesis/opportunity
  reasons and exact original input/model/full Settings references. Optional
  typed-unit external DTO and bounded lossless codec preserve contradiction,
  absence and source/scope/version identity without a new connection. Ten NEW
  tests accepted; lower-clock, header/row and required-input findings reproduced
  then fixed and independently confirmed. No old approved suite, base/formula/
  Settings/service/TUI rewrite. Contract/report: versions/v2/contracts/
  analysis-explanation.md and versions/v2/audits/analysis-explanation.md.
  Next6.3.2 extends existing lane/cache;6.3.3 uses the same ANALYSIS1 envelope.
- [x] 6.3.2 Add the default-disabled outer analysis lane with one pending job,
  one running job and one result cache; no base crate imports the concrete
  implementation. Late/panicked/saturated work degrades only this layer.
  Closure2026-12-03: existing v2-analysis worker/cache now compose native owner
  publications, thesis, NotAdmitted opportunity and explanation with the SAME
  complete Settings/input/result Arcs. No second collector/worker/queue/socket;
  latest provider publication is the single pending slot. Native token/loss
  fences, actual accepted flow/pair lineage and conservative history certificates
  reject mixed authority. One staged aggregate commit,20ms outer deadline and
  same8MiB budget; typed cache reuse rechecks current source/settings/expiry.
  Thirteen NEW finite tests accepted, including real canonical/supervision
  progress500/500 while analysis was blocked. Three independent findings had
  focused RED/GREEN and confirmed fixes. No approved base/source/model suite
  rerun, raw recording or live campaign. Only compile compatibility was checked.
  Contract/report: versions/v2/contracts/analysis-composition.md and
  versions/v2/audits/analysis-composition.md. Next6.3.3 attaches SAME ANALYSIS1/TUI;
  no predictive activation.6.2.2/6.5 and separate6.0c approval remain deferred.
- [x] 6.3.3 Add optional versioned operator publication and readable narrow/wide
  TUI evidence/thesis/range/reason fields. Preserve old readers and existing
  Settings/session/Ctrl+P behavior; one bounded usability review.
  Closure2026-12-03: optional sections.assessment extends SAME ANALYSIS1 response,
  reusing the accepted explanation DTO/validator with copied native timing/bytes.
  No second query/socket/cache/worker; projection outside cache guard, exact full
  Settings Arc/current-source/loss/expiry checks before serving. Old omitted
  sections/readers and strict SNAPSHOT remain compatible. Analysis defaults to
  thesis/terminal-range summary, adjacent six-row evidence/reason view, then
  five preserved book pages; [/ ] cycles all seven. Normal and short layouts
  preserve aligned native units, explicit NotAdmitted range and settings hash.
  Real80x24 content keeps all six rows; invalid/expired receipts hide old numbers.
  Fifteen NEW distinct finite proofs accepted; three focused independent RED/GREEN
  fixes confirmed. Existing source/model/workspace suites and earlier cohort were
  not replayed. Optional service/console strictClippy and new fixture checks pass;
  owned build artifacts cleaned after compact evidence. Contract/report:
  versions/v2/contracts/analysis-tui-attachment.md and
  versions/v2/audits/analysis-tui-attachment.md. Next6.4.1 payoff-authority contract;
  no empirical model, study, cost/Risk/action authority activated.
- [x] 6.4.1 Specify target/stop/timeout estimate authority and first-passage
  limitations separately from terminal-return ranges. Missing path/payoff/cost
  authority remains unavailable; do not turn endpoint quantiles into hit chances.
  Closure2026-12-03: small checked non-executable BarrierIntent and private
  unavailable-only PayoffAuthoritySnapshot specify independent path, executable
  payoff and complete-cost gates. Exact original request/input/SAME full Settings
  Arcs, borrowed current native midpoint/source, side/version/H, original deadline
  and bounded source expiry are checked at construction AND reuse. Endpoint range
  validation reuses OpportunitySnapshot but retains no model/result/number lease
  and never supplies first-passage/payoff/cost authority. Thirteen NEW finite
  proofs passed, including same-endpoint/extrema different-order witnesses,
  chronology/source/identity/budget failures; read-only review found no actionable
  issue. No producer/base/Settings/formula/service/TUI/wire/dependency/old-test edit
  or old accepted suite replay. Pure contracts add no I/O/lock/thread/queue or
  canonical callback. Contract/theory/report: payoff-authority.md under
  versions/v2/contracts, theory and audits. Next6.4.2 pins later7/8 handoff;
  future path models/empirical study/economics/Risk remain separate gated work.
- [x] 6.4.2 Pin the future7/8 handoff: positive direction with poor/missing net
  economics yields WATCH/NO_TRADE downstream. No fee/slippage/impact engine,
  Risk veto, sizing, final Decision or order authority is implemented in6.
  Closure2026-12-03: one versioned read-only Economics/Risk input port and
  privately constructed immutable handoff retain the exact original analysis,
  payoff, request/input and SAME full Settings Arcs. Existing validators qualify
  the full section graph/current owners/model/vector, both assessment clocks,
  earliest original expiry and verified ownership under the same8MiB remainder.
  External negative-only economics limitations pin WATCH/NO_TRADE or NO_TRADE;
  direction/quantiles never override these restrictions. Analysis cannot grant
  entry or Risk approval; no downstream engine/port is invoked. Thirteen NEW
  finite proofs passed, including same-object fanout, positive evidence with
  missing/insufficient economics, mixed reference/clock/capacity rejection and
  original payoff-intent expiry. Independent review found no actionable issue.
  No base/producer/formula/Settings/service/TUI/wire/dependency/old-test rewrite
  or approved-suite replay. Contract/scope/report: analysis-handoff.md under
  versions/v2/contracts, contracts/manifests and audits. Next6.5.1 is bounded
  artificial-clock forward evaluation; no statistical study or7/8 engine starts.
- [x] 6.5.1 Add the compact forward-evaluation module with artificial-clock
  RED/GREEN for label maturity, future leakage, overlapping label purge and
  fit/calibration/test separation. Raw recording remainsOFF by default.
  Closure2026-12-03: separate pure compact evaluator reuses existing native
  admission/prepared artifacts and SAME full Settings. Frozen roles/origins/H,
  actual consumer-observation clocks, causal endpoint-age bound, irreversible
  maturity, overlap purge and earlier fit/calibration/model pin are qualified.
  Proper terminal scores preserve valid labels on score failure. Fixed4096-row/
  16MiB peak budget, borrowed outputs and no retained native/deep leases; capacity
  stops registration without blocking existing maturation. Seventeen NEW finite
  tests pass; independent publication-identity finding reproduced/fixed/rechecked.
  No source/base/Settings/service/TUI/old-test rewrite or approved-suite/cohort
  replay. Contract/theory/scope/report: forward-evaluation.md under versions/v2/
  contracts,theory,contracts/manifests,audits. No6.0c/6.5.2 study, fit or predictive
  admission.6.5.2 remains approval-gated;6.5.3 technical qualification not started.
- [x] 6.5.2 Only under the separately approved finite study budget, compare
  B0/B1/C1 and remove one family at a time on matched eligible origins. Report
  proper scores, calibration/width, dependence, coverage, exclusions and regimes;
  preregister removals as diagnostics, never validate a selected reduced variant
  on those same held-out outcomes; a new selection needs fresh later evaluation.
  ACCEPTED_FOR_RESEARCH/REJECTED/INCONCLUSIVE are all final study outcomes.
  Closure2026-12-03: approved/frozen6.0c protocol and complete pure seven-variant
  comparison implemented with SAMEfullSettings and ONE original temporal outcome
  evaluator. Earlier128fit/128calibration seal BEFORE test; predictions frozen at
  each origin; first166/167/167 matched held-out origins, four diagnostic family
  removals, proper scores/coverage/width/block/context reporting and run-weighted
  fixedseed1000 circularblock10 paired uncertainty. Whole4096row/16MiB limit.
  Actual bounded available-cohort attempt CLOSED INCONCLUSIVE: no active applied
  Settings/qualified cohort supplied;0real rows, no model fitting/comparison or
  scores/CI. Nonexhaustive64-entry metadata inventory; raw archives unread.
  Authentic128/128/500 chronology/comparison remains the empirical gap.17NEW
  technical tests pass; three independent findings plus finite-mean overflow
  reproduced/fixed/rechecked. No base rewrite/approved-suite/cohort replay.
  Contracts/theory/scope/audit: statistical-study.md under versions/v2; real
  attempt: versions/v2/research/study-b0-b1-c1-2026-12-03.json. No predictive
  admission/automatic retry.6.5.3 remains separately requested next technical work.
- [x] 6.5.3 Qualify only the new analytical boundary: affected compatibility,
  upstream progress under failed/blocked analysis and bounded lag/memory. Reuse
  valid source-bound base proofs; no unchanged workspace/load/live campaign loop.
  Closure2026-12-03: new isolated fixture compiles actual accepted native/provider/
  lane/cache/attachment libraries; no product source or prior test body changed.
  Nine new Rust joined/telemetry/heap characterizations pass, plus missing-module
  RED ->two GREEN process-guard cases. SAMEfullSettings/originalArcs across cache,
  payoff/handoff/two consumers/study. Consumer rejection/blocking and contended
  cache do not corrupt valid online publication; retained leases retire. One128
  new L2 join cohort: native+worker upper-bound p95=114us,p99=129us,max151us,
  observer+codecroundtrip p95=354us, downstream p95=107us. Dispatch-age injection
  and existing worker telemetry forwarding remain distinct. Online2995458B<8MiB,
  research8423052B<16MiB; caller-visible extra requested-heap peak6260716B and
  final==baseline1046668B, no RSS/stack/internal-allocator claim.11accepted
  receipts/190current code hashes reconciled,187dependency pins preserved;
  old canonical500/supervision500/L1000/wire/algorithm proofs reused, not rerun.
  Independent review confirms bounded process guard/reporting and no residual
  finding. Initial execution had120s compile+test guard; new10s process-group
  runner tested with blocked child and existing binary --list ONLY, no replay.
  Contract/scope/report: analysis-qualification.md under versions/v2/contracts,
  contracts/manifests,audits; source-bound receipts retained/owned artifacts cleaned.
  Next6.6 separate review; real6.5.2 INCONCLUSIVE and6.2.2 admission gap unchanged.
- [x] 6.6 Review the completed approved slices independently against research,
  actual input authority, replacement boundary, TDD/latency evidence and operator
  understanding. Seal deferred items; close6 only after its implementation exits,
  never from report completion or a passing technical suite alone.
  Closure2026-12-04: read-only Pauli phase review raised two P2 defects. Four
  narrow production paths fix generation-before-sequence in liquidity metadata/
  native epoch reset, plus lost terminal status/marker under final-commit
  contention. Six NEW regressions pass, including actual owner recovery,
  independent-book preservation, no failed-job recomputation/recount, dropped
  successful-result retirement and current Settings/disable rechecks. SAME full
  Settings, fixed suppression metadata charged within8MiB, no queue/result lease
  added. Removing the native reset restores the old calculator byte-for-byte;
  formulas remain unchanged. Scoped Clippy/format/ceilings and V2 static guards
  pass; no approved native body/cohort repeated. Initial200source identities/
  14receipt records/20child receipts reconcile to197unchanged and202final current
  sources with the fixes/new tests separately bound. Independent final review:
  no actionable residual within scope. Current-status docs reconciled, deferrals
  sealed, compact evidence retained and owned artifacts cleaned. Report:
  versions/v2/audits/roadmap-6-review.md. Phase6 is47/48, not closed:6.2.2 still
  requires authentic empirical comparison/trusted admission. No automatic
  capture/refit/retry or Risk7/Economics8 activation.

### Adaptive lifecycle extension — explicit operator approval2026-12-04

This extends Phase6 above the working base. Exact scope/policy/theory:
versions/v2/contracts/manifests/adaptive-models.md,contracts/adaptive-models.md
and theory/adaptive-models.md. Static-v1 remains reference; empirical6.2.2 is not
closed by these technical tasks. No old approved body/campaign replay.

- [x] 6.A.1 Add full-snapshot adaptive Settings policy and append-only schema11;
  pin legacy defaults/hash/roundtrip/no-op/CLOSED behavior with new TDD.
- [x] 6.A.2 Define immutable model lease/publication/lifecycle contracts and
  checked internal preparation; preserve external CLOSED artifact authority.
- [x] 6.A.3 Add bounded truthful delayed-outcome rows and causal rolling fit/cal
  selection; reuse one ridge/scoring kernel without changing native formulas.
- [x] 6.A.4 Add one frozen candidate and later common-origin paired screening,
  omission/expiry/parent rules; no clock-only promotion or fabricated admission.
- [x] 6.A.5 Add atomic nonwaiting active/previous replacement and bounded model
  leases; retain each evaluation's exact model/vector, reject stale completion.
- [x] 6.A.6 Attach one optional background learner to existing service/cache,
  full Settings and model-epoch currentness; no source/queue/socket/base rewrite.
- [x] 6.A.7 Show lifecycle/Settings in snapshot-only TUI over existing ANALYSIS1;
  compatible optional readers, typed CLOSED edits, aligned compact/wide views.
- [x] 6.A.8 Qualify new joins/fault/resource/lag bounds, independently review
  primary-source fidelity and empirical limitations, document and clean artifacts.

## Roadmap 7 — Entry Risk and Position Risk


- [ ] 7.1 Implement independent Entry Risk and Position Risk ports.
- [ ] 7.2 Add stale data, book validity, spread/depth, volatility, loss-budget,
  concentration, signal-age, deadline, and kill-switch vetoes.
- [ ] 7.3 Run Position Risk on every canonical event while a position is open.
- [ ] 7.4 Add bounded-latency tests and p50/p95/p99 Risk evidence.
- [ ] 7.5 Extend Settings with explicit position-supervision thresholds before
  Risk consumes them.
- [ ] 7.6 Prove intelligence cannot bypass Risk authority.
- [ ] 7.7 Add the auditor review for veto completeness and protection continuity.

## Roadmap 8 — Execution economics and Shadow lifecycle

- [ ] 8.1 Implement non-overlapping fees, spread, slippage, impact, and
  management/timeout erosion.
- [ ] 8.2 Extend Settings with slippage, fill mode, funding, impact, minimum
  net edge, and safety-margin policy.
- [ ] 8.3 Implement quantity sizing from loss budget, notional, leverage,
  depth, and venue constraints.
- [ ] 8.4 Implement Shadow lifecycle, partial actions, timeout, and replay.
- [ ] 8.5 Keep live order authority unreachable and disabled.
- [ ] 8.6 Add cost reconciliation and lifecycle auditor evidence.

## Roadmap 9 — Audit and deterministic replay

- [ ] 9.1 Persist settings identity, ordered event revisions, stage assessments,
  authority, costs, barriers, sizing, vetoes, actions, lag, and queue state.
- [ ] 9.2 Keep live diagnostics and historical replay separate.
- [ ] 9.3 Reproduce decision classification and unavailable/veto reasons.
- [ ] 9.4 Add corruption, partial-write, and replay compatibility tests.
- [ ] 9.5 Add the auditor review for reproducibility.

## Roadmap 10 — Full read-only console observability

- [ ] 10.1 Integrate the Roadmap-5A market/book foundation with the stabilized
  horizon, thesis, opportunity, Risk, execution, and audit snapshots without
  duplicating runtime-owned market calculations.
- [ ] 10.2 Add thesis/opportunity and Risk/gate views with dominant blockers.
- [ ] 10.3 Add Shadow positions, events, queues, lag, and audit views.
- [ ] 10.4 Prove stale snapshots, resize, rendering backpressure, and attach/
  detach cannot affect canonical processing.

## Roadmap 11 — Offline acceptance and bounded Shadow campaign

- [ ] 11.1 Freeze symbols, settings, evidence, objective, and finite duration.
- [ ] 11.2 Require replay equivalence and cost/lifecycle reconciliation.
- [ ] 11.3 Require lag, queue, memory, freshness, and supervision health.
- [ ] 11.4 Require natural side coverage and explicit `NO_TRADE` classification.
- [ ] 11.5 Verify live execution remains unreachable.
- [ ] 11.6 Record auditor approval or rejection with deferred risks.
- [ ] 11.7 Complete final V2 acceptance.

These phases are dependency-ordered. No downstream phase may be started by an
opportunistic change before the preceding exit gate passes.

## Deferred future backlog — Alternative market/provider adaptation

DEFERRED by the operator2026-12-03. This is not the next apply batch, not part of6,
and not an instruction to implement anything now. Entry requires successful
validation of the current base and analysis/decision-facing contracts plus an
explicit future prioritization decision. No automatic change of provider or market.

- [ ] F.1 Only when activated, select the instrument/provider and inventory real
  feed capabilities, timing/session rules, units/multipliers and unavailable facts.
- [ ] F.2 Freeze a narrow adapter/normalization manifest against the stable
  versioned interface. No upper-layer algorithm rewrite, duplicated ownership or
  silent semantic/schema change; incompatible inputs need a reviewed version.
- [ ] F.3 Implement only the selected future adapter with bounded TDD/conformance:
  equivalent normalized fixtures, clocks, units, continuity/recovery, quality,
  optional/required capabilities and failure isolation. Preserve provider identity.
- [ ] F.4 Prove applicable analysis output equivalence, existing reader/Settings
  compatibility and critical-path bounds, with the current adapter retained for
  rollback. Missing funding/RPI must not be fabricated or required universally.
- [ ] F.5 Validate market/instrument/horizon-specific predictive admission and
  future economics separately. A conforming connector does not authorize reuse
  of a Binance-trained model or live orders in another market.
