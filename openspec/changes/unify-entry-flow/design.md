## Context

Paths are relative to `versions/v2/`. This design was written against the
code at `qa` 7de5fe8. The main flow is: `MarketWorker::poll_sources`
(`crates/runtime-service/src/market_worker_sources.rs:27`) polls each adapter,
`accept_polled_event_inner` (`workers_market.rs:161`) applies the event to the
canonical runtime under one lock and publishes an `EvidenceWorkItem { event,
market, context, settings }` (`evidence_pipeline.rs:46`) to a bounded
post-accept queue; the evidence worker applies the evidence stage and the
optional analysis owner (`evidence_pipeline_worker/command.rs:46-49`).
The signal shadow bypasses all of it (`crates/signal-shadow/src/feeds.rs`).

## Goals / Non-Goals

Goals: one intake; directional evidence, zones and trigger hosted in the main
flow; the shadow reduced to the local mode of an execution port; identical
units and immutable inputs across every decision.

Non-Goals: any real order path; any admission change (`direction.mode =
measure`); any change to a frozen contract without operator approval.

## Units sheet

Canonical vocabulary: `crates/runtime-core/src/measurement.rs`, contract
`contracts/measurements.md`, ADR 0005, guard `scripts/check-measurement-units.sh`.

| Quantity | Type | Defined at | Rule |
| --- | --- | --- | --- |
| Timestamp | `UnixMicros = u64`, field suffix `_us` | measurement.rs:9 | microseconds since the Unix epoch |
| Duration | `DurationMicros = u64`, suffix `_us` | measurement.rs:11 | microseconds; `std::time::Duration` only at OS boundaries |
| Price | `PriceQuotePerBase = f64`; exact `PriceTicks(i64)` | measurement.rs:13, exact_grid.rs:13 | quote per one base |
| Quantity | `BaseQuantity = f64`; exact `QuantityLots(i64)` | measurement.rs:15, exact_grid.rs:17 | base units |
| Money | `QuoteAmount = f64`, suffix `_quote` | measurement.rs:17 | quote units |
| Return, cost, distance, volatility | `BasisPoints = f64`, suffix `_bps` | measurement.rs:21 | sigma is bps over a stated horizon |
| Probability, share, strength | `Fraction = f64` in `[0, 1]` | measurement.rs:25, `validate_fraction` :234 | never a percent |
| Signed imbalance | `Ratio = f64` in `[-1, 1]` | measurement.rs:23, `validate_ratio` :242 | |
| Leverage | `LeverageMultiple = f64` | measurement.rs:27 | |
| Settings identity | `revision: u64`, `fingerprint: u64` (FNV-1a 64) | settings.rs:414, operation-settings/src/lib.rs:84 | |

Named conversions (the only ones allowed): measurement.rs `seconds_to_micros`
:116, `millis_to_micros` :122, `fraction_to_bps` :128, `bps_to_fraction` :141,
`relative_change_bps` :189, `spread_bps` :200, `quote_notional` :213;
exact_grid.rs `InstrumentGrid::level` :119.

Known deviations in existing code (not repaired here; recorded as debt):
operation settings in seconds, milliseconds and minutes (`sections.rs:48-50,
100-101, 118-124`, `sections_exit.rs:44-45, 59, 122-124`); inline `* 1_000`,
`* 1_000_000` and `* 10_000.0` scaling in `entry-signals` (`ofi.rs:154`,
`sweep.rs:60`, `response.rs:53`, `first_passage.rs:71`, `context.rs:50`) and
`signal-shadow`; first-passage probabilities typed `Ratio` in
`execution-economics/src/utility.rs:9-11` and bare `f64` elsewhere;
`BookLevel` defined twice (`runtime-core/src/market.rs:44`,
`execution-economics/src/depth_impact.rs:16`).

Rule for all new code: reuse these exact units; no bare number with an
implicit unit crosses a module boundary; one unit per quantity everywhere;
a conversion happens only at an edge, in one named function, with a test.
New settings keys are microseconds (`_us`) and basis points (`_bps`).
`entry-signals` may not depend on `runtime-core`
(`scripts/check-risk-engine-boundary.sh:58`), so its new types carry the same
units as validated newtypes and `u64` microsecond fields instead of importing
the aliases.

## Immutability sheet

Today:

- General Settings: `SettingsCandidate` (editable) becomes
  `Arc<SettingsSnapshot>` with private fields, a revision (previous + 1) and an
  FNV-1a fingerprint per schema (`runtime-core/src/settings.rs:411-451, 550`);
  it cannot change while a session is open. The same `Arc` travels with every
  `EvidenceWorkItem`.
- Operation settings: `OperationCandidate::accept(revision)` validates and
  returns `Arc<OperationSnapshot>` with private fields
  (`operation-settings/src/lib.rs:72-103`); the fingerprint is FNV-1a 64 of the
  canonical rendered text (`text.rs:82`); the signal shadow stores body,
  fingerprint and revision (`signal-shadow/src/store_settings.rs:22-45`) and
  each candidate row records the revision (`candidate.rs:68`).
- Violations found: `session.terms.target_distance_bps` and
  `stop_distance_bps` are overwritten per decision
  (`signal-shadow/src/decide.rs:80-81`, `risk-shadow/src/live.rs:219-220`);
  `PlanTerms` starts from the hard-coded `reference_terms()`
  (`risk-simulation/src/scenario.rs:126`) outside any settings; `risk-shadow`
  loads no settings and records no revision; intake thresholds are literals
  (`adapter_contract.rs:298-300`, `subscription.rs:7`, `spot_adapter.rs:37`).

Rule for all new code: settings are loaded once into an immutable snapshot and
passed by shared reference; a change is a new revision with a new
fingerprint; every decision records revision and fingerprint; evidence and
decision inputs are values built once by a validating constructor, with
private fields, no setters and no interior mutability; each decision is a pure
function of ONE frozen input snapshot taken at one instant on one clock
(exchange event time), so nothing can change mid-decision.

## Decisions

### 1. Host: the post-accept evidence seam

Direction, zones and trigger become one independently disableable owner
(`DirectionOwner`) next to the analysis owner at
`evidence_pipeline_worker/command.rs:46-49`. Its input is the existing
`EvidenceWorkItem` (event, immutable `MarketStateSnapshot`, `ContextSnapshot`,
shared settings) plus the evidence-stage snapshot. It never runs under the
canonical lock and canonical acceptance never waits for it (ADR 0007).
Because the main loop interleaves sources by arrival, the owner first passes
events through the bounded event-time merge (A0) so depth and trades are seen
on the exchange clock.

### 2. Boundary types

`MarketEvent` + `MarketStateSnapshot` -> frozen `DirectionInput` (one instant,
one clock, settings fingerprint) -> each `EvidencePiece` returns one immutable
`Evidence` -> fusion returns `DirectionCall { side | NO_TRADE, strength,
contributing evidence }` -> trigger and zones produce the existing
`BarrierRequest` (`analysis-contracts/src/payoff.rs:21-33`, policy
`barrier-intent-v1`, unchanged) -> `BarrierIntent` -> `CostPlanRequest`
(`risk-contracts/src/plan_request.rs:96`) -> `build_cost_plan` ->
`v2_risk_engine::assess_entry` (`risk-engine/src/aggregate.rs:12`).
Risk keeps its veto; nothing bypasses it.

### 3. Execution port

New pure crate `crates/execution-port`: trait `ExecutionVenue` (open, step,
close, report) and `ExecutionMode { Shadow, Real }`. `Shadow` wraps the
existing simulation (`risk-simulation`: `Session`, `OpenTrade::open_with_utility`,
`step`, `TradeReport`). `Real` is a constructor that always returns
`LiveExecutionDisabled`; it holds no endpoint, no credential and no order
code. `crates/signal-shadow` keeps persistence and reports and loses
`feeds.rs` and `signals.rs`.

### 4. Measure mode

`direction.mode = measure` records every piece's vote and scores it against
the clock control at 5, 10 and 20 minutes. It changes no admission.

## Frozen items that need operator approval, one by one

No item below is changed by this change's A0 and A1 slices.

| # | Item | Where | Change the plan needs |
| --- | --- | --- | --- |
| 1 | `HandoffEntryAuthority::NotGranted` | `crates/analysis-contracts/src/handoff.rs:13-16`; `contracts/analysis-handoff.md:36, 58, 113-119`; tests `crates/market-analysis/tests/analysis_handoff.rs:23, 50` | None in `measure`. Any acting mode needs a final Decision authority defined first; the handoff must not be turned into a permission |
| 2 | `EntryAuthority::NotGranted` | `crates/risk-contracts/src/risk_verdict.rs:28-31`; tests `crates/execution-economics/tests/risk_verdict.rs:71, 158` | Same as 1 |
| 3 | `ContextWindowPolicy v1` | `theory/context-windows.md:14-23`; `crates/runtime-core/src/horizon.rs:40-46` | The ladder (thesis 10 min; context 20/40/80 min; risk 30-60 s; timing 1-5 s) is a second, versioned policy; the document says windows are "not additional Settings knobs" |
| 4 | Two-layer edge plan | `contracts/two-layer-edge-plan.md:7-10, 37, 43-47, 58-61, 67` | States "No new architectural layer is created" and binds direction to V2-6 with preregistered thresholds; hosting direction in the main flow needs an amended plan |
| 5 | Stable kernel | `contracts/market-observation-kernel.md:15-16, 29-31, 55-64, 224-228`; `adr/0007-stable-kernel-additive-extension.md:23-34, 46-52, 60-61` | The host uses the approved post-accept seam; ADR 0007 line 60 says no prediction, Risk, Entry or order authority follows, so the direction owner needs its own manifest and approval |
| 6 | General Settings schema | `crates/runtime-core/src/settings_compat_spec.rs:9, 22`; `contracts/settings.md:46, 196-215, 363` | `direction.mode`, intake thresholds and `ExecutionMode::Real` in the general schema are a new schema version; until approved they live in the operation settings |
| 7 | `ExecutionMode { Shadow }` | `crates/runtime-core/src/settings.rs:66-68`; `contracts/settings.md:46`; roadmap V2-8 "Simulation is the only execution adapter" | Declaring `real` (refusing) is a new named mode |
| 8 | Entry-signals dependency guard | `scripts/check-risk-engine-boundary.sh:58-59` | Allow `runtime-core` measurement aliases, or extract them to a leaf crate |
| 9 | Phase gates | `versions/v2/AGENTS.md:24-26`; roadmap "Order constraint (operator, 2026-12-08): stable foundations first" | Integration before the 24 h foundations gate closes needs the operator to restate the order |
| 10 | Shadow boundary guard | `scripts/check-risk-engine-boundary.sh:39-43, 78-79` | Removing `feeds.rs` and `signals.rs` and adding the port changes what the guard inspects |
| 11 | `AdapterStatus` field list | `crates/market-data-binance/src/adapter_contract.rs:181-211`, literal constructions in `runtime-service` | Not changed: health and drops are exposed by new methods |

## Change manifest: A0 and A1

- Class: compatible contract evolution (adapter) and additive extension
  (everything else). No kernel replacement.
- Existing files allowed to change, and why:
  `crates/market-data-binance/src/lib.rs` (module lines, empty-queue branch of
  `poll_with_companion`), `adapter_telemetry.rs` (one flag, per-kind drop
  count), `futures_worker.rs` (set the flag, call the silence watch),
  `adapter_contract.rs` (one config field, constants moved out),
  `crates/runtime-core/src/lib.rs` (module and export lines only),
  `crates/operation-settings/src/{lib,text,validate}.rs` (register the new
  section), `crates/entry-signals/src/lib.rs` (module and export lines).
- New files: `adapter_health.rs`, `stream_silence.rs`, `drop_ledger.rs`,
  `runtime-core/src/{event_time,event_time_merge,book_freshness}.rs`,
  `operation-settings/src/sections_intake.rs`,
  `entry-signals/src/evidence.rs`, each with its spec file.
- Compatibility proof: per-stream limits default to "no limit", so default
  behaviour is unchanged; `status().state == Unavailable` on worker exit is
  preserved; the existing adapter suite (304 tests) and the runtime-service
  worker-exit specs stay green.
- Failure boundary: a dead worker is an explicit error at `poll`; nothing is
  retried silently. Queue and latency: O(1) per event, no allocation on the
  hot path beyond the merge buffer, which is bounded.
- Persistence and replay: none. Disable or rollback: leave the limits unset.

## Change manifest: A2, A3 and A4

- Class: additive extension. No kernel file, frozen contract, contract
  test, protocol document, general Settings schema, guard script or
  `LocalOrderBook` is touched.
- Placement: pieces live in `crates/entry-signals/src/pieces/`, one piece
  per file, because that crate already owns the evidence contract and is
  pure (no clock, no I/O, no venue). Unsigned measures live in
  `crates/entry-signals/src/gauges/`. Their settings live in
  `crates/operation-settings/src/sections_{pieces,ported,gauges}.rs`, the
  crate that owns the immutable, fingerprinted operation snapshot.
- One vote rule (`pieces::engine`): a piece freezes one signed measurement
  `v` with its exchange time. `|v|` below the threshold is no signal;
  otherwise the sign is the side and `min(|v| / saturation, 1)` the
  strength. Warming, invalid, non-finite, future and stale inputs abstain
  with their reason. A piece has no weight and never reads another piece.
- Units: every input field carries its unit in its name (`_us`, `_bps`,
  `_quote`, `_base`); ratios are in `[-1, 1]` and fractions in `[0, 1]`.
  Conversions exist once, in `pieces::units`.
- Immutability: inputs are taken by value and frozen inside the piece;
  filter states (`KalmanTrend`, `HawkesProxy`) return a new state and
  never change the earlier one; every threshold, scale, window and blend
  constant comes from the accepted operation snapshot, whose fingerprint
  the evidence carries.
- Existing files allowed to change, and why:
  `crates/entry-signals/src/lib.rs` (module lines),
  `crates/entry-signals/src/evidence.rs` (two additive enum variants:
  `Abstention::StaleInput`, `EvidenceFamily::Positioning`),
  `crates/operation-settings/src/{lib,text,validate}.rs` (register the
  piece group).
- Compatibility proof: nothing calls the pieces yet; the earlier suites of
  both crates stay green and the boundary guard passes.
- Open, on purpose: no piece is wired to the runtime, none is validated,
  and the host mapping from the runtime snapshots to the frozen inputs is
  an integration task.

## Risks / Trade-offs

- The operation-settings `intake` section changes the fingerprint of the
  default candidate, so the next shadow run registers a new settings revision.
- Reordering by event time holds an event for at most the configured bound.

## Migration Plan

A0 and A1 land as independent local commits. Later slices follow the task
list, each after its approval.
