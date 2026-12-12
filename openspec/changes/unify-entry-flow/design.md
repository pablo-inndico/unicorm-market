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

## QA audit follow-up on f9c2611

The integrated QA tree at `f9c2611` matches the reviewed feature tree at
`8fff8af`. The saved measurement run `run-20261211T130431Z` on that feature
commit recorded 1,846 candidates and zero Shadow opens. The direction database
occupied 367 MiB after about 28 hours. The last saved counters reported zero
writer failures and drops for the direction and chain logs. The lifecycle
failure paths below follow from the source and require targeted fault tests.
The run provides measurement evidence. The statistical task 6.2.2 and the
production execution gates keep their separate exit conditions.

### 7.22 Bind the lifecycle to the applied instrument and Settings

**Cause and impact.** `runtime-service/src/evidence_pipeline_worker/command.rs:49-56`
passes the accepted Settings to the analysis owner and omits them from the
direction owner call. `direction_owner.rs:50-61` keeps rolling evidence and a
Shadow position for the life of the process. The closed-session pair selector
can apply another instrument in that process. A different book can therefore
enter existing state, and the current position record carries insufficient
identity to prove safe recovery in the new scope. This can contaminate both
the measurements and the simulated result.

**Implementation and benefit.** Carry the existing full applied Settings Arc
through the post-accept call. Bind the owner, pending candidates, Shadow
position, limit ledger and persisted records to venue, market type, instrument,
applied Settings identity and operation Settings identity at the owning
boundary. Use one shared scope for the run or for each compatible segment.
Reapplying the identical snapshot preserves its compatible state. A scope
change fences late work from the previous scope and retires that measurement
state. Open positions stay fenced under their original scope or are recorded
as interrupted under it. A fresh scope starts with fresh windows. Recovery
requires explicit scope equality. Older rows with insufficient identity remain
readable as legacy evidence and are ineligible for automated recovery.

**Proof.** Drive the normal close, apply and reopen commands from BTCUSDT to
ETHUSDT with a pending candidate and an open Shadow position. Verify that the
old book, limits, outcomes and position never join the new scope. Cover queued
old events, a no-op apply, and mismatched or unverifiable disk state on restart.

### 7.23 Share observation authority between measurement and Shadow

**Cause and impact.** `runtime-service/src/entry_flow_host.rs:69-85,147-151`
checks the stored validity flag and passes the last book exchange timestamp
as both observation time and depth time. The age in that path is always zero.
The direction host already checks freshness using local receive time.
`direction_owner.rs:144-159` also discards the rolling state's `Late` or
`Duplicate` result before forwarding trades to the passive fill measurement.
These paths can advance simulated outcomes from a book without current
freshness authority or from a trade the rolling state rejected.

**Implementation and benefit.** Derive one scoped observation for direction
and Shadow using the existing book freshness helper and an explicit local
observation clock. Keep exchange time for chronology and elapsed model
horizons, local receive age for freshness, and reject backwards or future
timestamps through the existing unit and validity contracts. Bind the
existing bounded event-time merge from 1.7 at the optional owner boundary
if ordering is needed. Propagate the accepted, duplicate and late outcome
so passive fills and virtual paths advance only on admitted observations.
Use existing health or timer notifications for total source silence so the
optional lane can record blindness and censor candidates when appropriate.
A stale price cannot resolve a target, a stop or a fill. Observability
and blind-time reporting continue even when a price is unavailable.
Canonical depth admission and its queues remain the data authority.

**Proof.** Feed continuing trades with frozen depth, then total silence and a
fresh recovery. Use artificial clocks to cover stale-at-checkpoint, revised
generation, and duplicate or late trades that would cross a passive order.
Verify no invented price, fill or terminal return and no clock regression.

### 7.24 Make Shadow transitions recoverable off the processing path

**Cause and impact.** `runtime-service/src/entry_flow_host.rs:196-224` sends a
trade close and the position-slot update independently through a lossy queue.
`execution-store/src/flow_log.rs:177-209` also writes the close ledger, trade
row and slot through separate operations. A queue drop, failed write or crash
between them can resurrect a closed position or lose the loss from the limit
ledger. A heartbeat currently records the send attempt as the save time.

**Implementation and benefit.** Reuse the existing writer with one typed
transition and a stable idempotency identity in the scope from 7.22. Commit
the position slot, trade record and limit ledger as a single transaction for
a close. Persist the opening identity and slot atomically as well. Track
durable acknowledgement independently of enqueue time. A transition waiting
for acknowledgement uses bounded reserved capacity, never a blocking send.
An uncertain or failed transition blocks further simulated openings and
publishes its reason while intake continues. At startup, reconcile committed
transitions once. An unclean session whose last transition cannot be accounted
for stays fenced for review. Keep best-effort audit samples distinct from
authoritative position transitions, report any gaps, and recover the last
durable heartbeat with the observed blind interval.

**Proof.** Inject queue saturation, SQLite failure, duplicate delivery and
interruption before and after commit through the existing host and store.
On restart verify a committed close appears exactly once in the ledger,
the closed position cannot reappear, and missing authority cannot restore
an empty loss ledger or allow a new open. Verify a slow writer leaves
canonical processing responsive.

### 7.25 Use the economic plan for reward to risk

**Cause and impact.** `entry-flow/src/chain.rs:184-202,232-255` uses the sum of
taker and maker fees for both sides of the ratio. `execution-economics/src/routes.rs:139-153`
prices the target per its liquidity and the protective stop as taker.
Spread and depth impact are already included in each net amount. The
displayed ratio and opening threshold can therefore disagree with the plan
that Risk sees for the same candidate.

**Implementation and benefit.** After the existing structure placement,
use the same validated `PlanFigures` passed to Risk. The opening ratio is
`target.net_quote / -stop.net_quote` when the denominator is positive and
both amounts are finite. Record absence and its reason when costs or coverage
are unavailable. A nonpositive target net or an unavailable ratio cannot
satisfy the opening filter. A valid ratio below the existing minimum keeps
the existing low-ratio verdict. Keep the threshold, measurement cohort and
independent Risk veto. Evaluate impact over the authoritative canonical depth
needed for the proposed quantity, independent of the TUI depth selector.
Reuse existing borrowed snapshots and early-stop the depth sweep. Label the
older fee-only ratio in historical rows instead of pooling it with the net
ratio. Preserve gross virtual paths separately from the hypothetical costs
of each route, including the measured resting variant.

**Proof.** Use plan fixtures where the fee-only ratio clears the threshold
and the route-net ratio falls below it after stop costs. Cover the exact
threshold, long and short, missing book coverage, positive loss denominator
and a quantity that needs more than L50. The candidate and its measurement
outcome are still recorded where their minimum evidence permits it, including
candidates that cannot open.

### 7.26 Bound disk usage and read work

**Cause and impact.** `direction-store/src/lib.rs:187-203` adds a row on each
measurement with no retention rule. The 367 MiB measurement database shows
that turning off raw recording alone does not bound disk use. The paged read
at `direction-store/src/lib.rs:104-128` still accumulates every decoded row
in memory. The same pattern is used for the chain log.

**Implementation and benefit.** Use a bounded policy owned by the existing
store and writer. Specify a time window and bytes per run before enabling
long unattended measurement. Keep budget numbers reviewable in operation
settings, with bounds, based on measured record size and write frequency.
Account for both SQLite files, journal or WAL files, status and service log.
Rotate or reclaim space off the evidence worker in bounded batches. Keep
position state and the required risk ledger window intact across retention
and restart. Retain coverage and truncation metadata so a report exposes
the portion available. Suspend optional logging safely when the budget
cannot be maintained. Reuse short pages, fix a high-water mark at report
start, and bound live report work by the retained window and validated
limits. Persist derived measurements only.

**Proof.** Use small limits and synthetic records to force retention and
budget exhaustion. Verify bounded files and reads, position and ledger
recoverability, and accurate range reporting while a concurrent writer
continues. Check the report cannot create or mutate the run folder.

### 7.27 Verify report provenance before computing statistics

**Cause and impact.** `flow-report/src/lib.rs:46-66` falls back to default
operation settings on any read error and then recomputes the scoreboard.
Even with a readable file, it does not check that the log rows belong to that
Settings fingerprint. A partial folder or a copied configuration can
produce believable statistics under a horizon or policy the run never used.

**Implementation and benefit.** Use the immutable settings saved for that
run and verify their identity against the run metadata and the retained
record scope from 7.22. Refuse only the affected derived statistics when
settings are missing, unreadable, legacy-unverifiable or mismatched. Keep
raw status and safely attributable counts readable with clear reasons.
Use the bounded report range from 7.26 so multiple tables refer to the
same evidence cutoff. This makes comparisons auditable without adding a
separate report writer or touching old runs.

**Proof.** Cover correct settings, missing file, read failure, and a valid
Settings file whose fingerprint differs from the log. Verify the same
read-only command reports the reason and emits no derived statistics for
those incompatible inputs. Include records arriving during the read.

### 7.28 Integration exit

The dependencies keep each proof on the same scope, clocks and economics.

```mermaid
flowchart LR
    scope["7.22 Instrument and Settings"] --> time["7.23 Observation authority"]
    time --> lifecycle["7.24 Durable transitions"]
    time --> economics["7.25 Net reward to risk"]
    lifecycle --> storage["7.26 Bounded storage"]
    storage --> report["7.27 Verified reporting"]
    economics --> report
    report --> audit["7.28 Integrated Shadow proof"]
```

Bind scope first, then time and eligibility, then durable lifecycle state
and route-net economics. Add storage and report tests against those
contracts. Use narrow TDD in the touched modules and one integrated proof
through the normal Shadow entry point with a short artificial-clock run.
Measure processing and queue lag p50/p95/p99, drops and memory with the
optional lane enabled and disabled under the same bounded workload. Include
writer stalls and a concurrent report. Record the applicable existing
budgets or register a proposed budget before the run where none exists.
Require the current phase and boundary checks, default-off compatibility,
and the live-mode refusal. Defer new captures, signal tuning, phase
advancement and live execution to their own work orders.

### QA implementation and evidence

The runtime passes the shared applied Settings snapshot at the existing post-accept
handoff. Measurement scope includes venue, market type, pair, general revision and
fingerprint, and operation revision and fingerprint. A close/apply/open change
retires pending events and starts new direction windows. The Shadow database has
one immutable run scope. A different pair can warm up for measurement while
Shadow reports `foreign_scope`; a new Shadow run needs a matching database.
Legacy positions remain available for manual inspection.

The adapter captures native attribution before the canonical handoff can
restamp a frame. A foreign revision or retired trade generation is excluded
only from direction. Eight synthetic frames produced eight canonical accepts,
eight shared evidence updates and three eligible direction instants. Fresh
trades on the same socket remained eligible after the Settings change.
Unversioned native depth uses the applied instrument and canonical book
generation. The shared evidence snapshot retains its ordinary upstream history.

The optional merge retains the accepted event and its companion state until a
watermark, a capacity release, the local hold deadline or shutdown. Exchange
time orders observations. Receive-clock age controls book validity. Continuing
trades retain their own timestamps and never refresh the depth age. An expired
book is removed from the rolling grid. Idle checkpoints advance outstanding
paths without a price. A book reconstruction censors unresolved taker paths
and resting orders. The status file reports `observable`, `blind` or `unseen`,
the local depth age, and counts of late, duplicate and foreign inputs. The owner reads
the local clock at release, so time already spent in the adapter queue contributes
to freshness even if the subsequent handoff and merge are fast.

Focused regressions in `direction_owner_spec.rs`, `direction_flow_spec.rs` and
`history_spec.rs` cover a queued BTC event at a BTC-to-ETH session change,
fresh depth catching up after projected blind time, frozen depth with continued
trades, a duplicated or late crossing of a real pending simulated order, and
a generation break with no terminal price. The status document test checks
that an old instrument's last measurement and no-trade reason disappear. A bounded
artificial-clock run also opened a fresh BTC position through Risk, waited for its
durable acknowledgement, switched sessions to ETH and verified that the BTC slot
kept its opening identity with no close or loss created from the ETH book.

Shadow acquisition verifies scope, lease, position and limit ledger in a single
write transaction. Opening identity and slot commit together. A close commits
the trade, limit-ledger entry, close identity and slot removal together.
Heartbeats advance on durable acknowledgement. The host retains one in-flight write plus at most one follow-up close for that
position. A pending heartbeat or opening acknowledgement keeps supervising every
admitted price and prevents another opening. Holding the writer at second 31,
crossing the stop at second 32 and recovering at second 33 produced one close
and one ledger entry across 1,024 more observations, with an empty slot on restart. A failed
commit or an unconfirmed shutdown leaves Shadow fenced for review. The status
distinguishes the measurement instrument from the original Shadow scope and a
pending acknowledgement from a failed transition.

A priced candidate uses net target proceeds divided by the positive net loss
on its stop route, in the same quote currency and from the same plan. Equality
at the configured minimum passes this gate. Missing depth or an unpriced route
leaves the ratio unavailable. The independent Risk veto still applies.
The resting comparison records actual observed crossings and gross path
outcomes; its exit costs and net return are unknown. Legacy fee-only ratios
remain labeled separately.

The default derived retention window is six hours, the aggregate run allocation
is 512 MiB, and a report reads up to 8,192 rows per store. With a run budget
of B bytes, the direction main file is limited to B/4 and the Shadow main
file to B/8. Optional Shadow samples can use only B/16 so durable transitions
retain space. Rollback journals have separate allowances. Each published and
temporary status file is capped at B/64 before the write. The stores check
named diagnostics, including `run.log` and `service.log`, at startup and
before optional writes. Redirection launched by an external process needs
its own bound; the service has no control over that file descriptor. An oversized
service log at boot suspends the direction writer, emits its diagnostic, and
counts subsequent samples as dropped while canonical evidence continues.
In a 2 MiB synthetic run, exhausted optional pages returned SQLITE_FULL;
a durable close and its limit ledger survived restart.

The report CLI works read-only. It compares the two saved Settings files with
run metadata, status, and row provenance. It reads the two committed stores at
an overlapping snapshot and one observation cutoff. Resolved paths use the
time their outcomes became known. Missing or incompatible inputs suppress the
affected derived table and leave raw status and its writer counters visible.
Each table exposes the observed time range, row IDs, high-water ID and truncation.
Route comparisons count documented placements and resolved outcomes separately;
pending or unobserved outcomes and orphan terminals remain visible on a partial
page. Historical rows without a resting-placement fact are labeled unknown.
On a new dedicated run, the status writer can publish an immutable manifest
after the saved Settings and the first actual runtime scope agree. A restart
cannot retrospectively attest old logs whose manifest is missing.

#### Bounded Shadow workload

The synthetic workload admits 1,024 events at 3 ms intervals. Both processes
use the same applied Settings fingerprint, `14054658744556699288`. The
enabled case includes a protected position seeded for recovery, a frozen book,
fresh depth returning, a held SQLite write reservation and a concurrent report
CLI. Acceptance limits registered before measurement were zero ingress or
evidence drops, admission plus handoff p95 under 2 ms, ingress queue p99
under 50 ms, enqueue-to-return p99 under 250 ms and maximum under 1 s, runtime
peak RSS under 256 MiB, run files at most 64 MiB and elapsed time under 30 s.

Paired offline run after the lifecycle, report and release-clock fixes on macOS arm64, Rust 1.88, unoptimized isolated test
processes with debug information disabled. Latency triples are p50/p95/p99 in
microseconds. RSS excludes the separate report process.

| Observation | Feature off | Shadow on |
| --- | ---: | ---: |
| Admission plus handoff | 51 / 196 / 359 | 85 / 186 / 315 |
| Fixture ingress queue residence | 7 / 930 / 3,955 | 8 / 28 / 101 |
| Receive to canonical acceptance | 22 / 1,076 / 3,990 | 28 / 86 / 215 |
| Evidence handoff to completion | 15 / 675 / 3,852 | 82 / 269 / 421 |
| Enqueue to return, p99 / max | 4,072 / 12,085 | 427 / 1,455 |
| Elapsed time | 3.142 s | 3.223 s |
| Peak runtime RSS | 9.09 MiB | 17.36 MiB |
| Peak run bytes sampled | 612 | 3,415,027 |

During the 454 ms direction-writer reservation, 151 canonical calls returned. The report read
32 verified rows from each store. The direction log dropped 136 records and
wrote its 888 admitted records. The flow lane dropped 39 messages, with zero
reported write failures. Operator projection dropped 31 updates off and zero on.
Canonical publication, persistence and diagnostics reported zero drops in
both cases. The enabled run recorded 70 stale measurements, 16 censored
paths, one recovered stop close in the ledger and an empty position slot.

The Risk and book-analysis boundary checks passed. The repository-wide units
guard reports the same 101 public-scalar diagnostics as the untouched QA
baseline. The 5E global guard also requires the historical V1 filesystem
tree, absent from both the QA worktree and the baseline checkout. Full
repository guard clearance and statistical admission under 6.2.2 remain
separate from the bounded functional proof.
