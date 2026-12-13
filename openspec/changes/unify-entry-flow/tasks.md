## 1. A0 — Reliable intake

- [x] 1.1 Explicit worker health; a worker that ended on its own fails `poll` with its reason
- [x] 1.2 Per-stream silence limits from configuration, disabled by default
- [x] 1.3 Staleness as part of book validity, over the immutable snapshot
- [x] 1.4 Exchange event time accessor and bounded event-time ordering of depth and trades
- [x] 1.5 Queue drops counted per event kind and exposed
- [x] 1.6 `intake` section in the operation settings
- [x] 1.6b Spot adapter: the same explicit worker health and per-kind drop counts as the futures adapter
- [x] 1.7 Bind the intake section at the composition root. Done: the stream silence limits of the futures adapters and of the spot adapter (`runtime-service::operation_binding`, only when `V2_OPERATION_SETTINGS_PATH` names a file; without it the limits stay disabled); `book_stale_after_us` is read by `direction-host::input` and its duplicate `direction.book_stale_after_us` was removed. the post-accept direction owner uses the configured event-time merge, flushes at its local deadline and bounds retained contexts to 16–4,096

## 2. A1 — Evidence contract

- [x] 2.1 Immutable `Evidence` value with validated strength, horizon role, family and freshness
- [x] 2.2 `EvidencePiece` function shape over one frozen input snapshot

## 3. A2 — Pieces over what V2 already measures

- [x] 3.1 One vote rule for every piece (`pieces::engine`) and per-piece `piece_<name>` settings with bounds
- [x] 3.2 Shared invariant check: sign symmetry, bounded strength, determinism, expiry, stale and insufficient-data abstention, settings identity
- [x] 3.3 Fourteen pieces: ofi, queue_depletion, best_imbalance, sweep, trend, vwap_deviation, trade_imbalance, trade_count_imbalance, multi_level_ofi, depth_imbalance, spot_perp_basis, liquidation_imbalance, top_position_change, top_account_change
- [x] 3.4 Host mapping: five pieces are fed from the accepted snapshots (`direction-host::edge`) and twenty from the rolling state (`direction-host::pieces`); trend, cvd, hurst, kalman trend, flow persistence and the open-interest regime are also built once per slow rung, so Thesis and Context receive several families. Left out: top account and top position (their readings do not reach the evidence seam), composite_v1 and the unsigned gauges

## 4. A3 — Ports from V1

- [x] 4.1 Ten pieces, V1 formulas kept and every V1 constant a bounded key: absorption, flow_persistence, flow_efficiency, liquidity_persistence, depth_delta_pressure, shock, oi_delta_regime, forced_flow, kalman_trend, composite_v1
- [x] 4.2 Four unsigned gauges (no side, never vote): liquidity_resiliency, book_fragility, derivatives_stress, hawkes_proxy
- [x] 4.3 Ported with V1 formulas and bounded keys: transition pressure and market state (gauges), liquidity sensitivity (piece); V1 defaults are not validated
- [x] 4.4 Rolling state that feeds the ported pieces at the host (`direction-host::{grid,state,readings,windows,events,filters,bands}`), fed event by event at the post-accept seam on exchange time and read frozen by each decision

## 5. A4 — New pieces

- [x] 5.1 cvd (one to five completed minutes) and hurst (dyadic-lag scaling exponent on one-minute closes), both experimental
- [x] 5.2 Fitted Hawkes (experimental): EM fit of an exponential kernel per aggressor side (`pieces::hawkes_fit`), piece `hawkes` votes with the side whose excitation dominates; stated tolerances in the tests, no market validation yet

## 6. A5 to A8 — Ladder, fusion, zones, scoreboard, execution port

- [x] 6.1 Horizon ladder in the operation settings (`ladder`), proposed values pending operator approval
- [x] 6.2 Fusion (`entry-signals::fusion`): side and strength or NO_TRADE with its reason; settings `fusion`
- [x] 6.3 Rolling state with frozen snapshots (`entry-signals::pieces::rolling`)
- [x] 6.4 Zone map (`entry-signals::zones`); settings `zones`
- [x] 6.5 Direction scoreboard against the clock control (`entry-signals::scoreboard`); settings `scoreboard`
- [x] 6.6 Crate `execution-port`: `ShadowExecution` wraps `risk-simulation`, `RealExecution` refuses every call
- [x] 6.7 Storage adapter behind `PositionStore`: crate `execution-store` (SQLite, one checksummed text record)
- [x] 6.8 Host: `direction-host::bands` fills `PriceBand` with displayed depth, persistence between checkpoints and traded and liquidated notional by band; decisions are recorded for the scoreboard in memory (`DecisionLog`) and persisted off the decision path (`direction-store`, writer thread, scoreboard over the log)

## 7. Integration (measurement only)

- [x] 7.1 Operator decisions of 2026-12-11: two-layer plan, phase gate and kernel manifest entry approved; context windows and the guard not approved and untouched
- [x] 7.2 Direction owner at the post-accept evidence seam (`runtime-service::direction_owner`, feature `direction-measure`), absent unless `direction.mode = measure`; nothing consumes its records yet and the signal shadow is not stripped
- [x] 7.3 Role and window audit: a piece is Thesis only over a window of at least `ladder.thesis_us` and Context only over at least the shortest context rung (`entry-signals::evidence_window`, `direction-host::pieces`); the fusion asks for the thesis plus `fusion.min_context_rungs` agreeing rungs; a slow piece speaks only for a move spread over its window (`direction-host::persistence`, keys `ladder.persistence_*`, hypotheses); ladder order and grid coverage are checked at load
- [x] 7.4 Decision constants as immutable values: section `execution` of the operation settings, `risk-simulation::EntryPolicy`, plan terms built once per decision (`entry-flow::terms`)
- [x] 7.5 Simulation chain in the main flow, measurement only: crate `entry-flow`, hosted by `runtime-service::entry_flow_host` behind `direction-measure`, only with `direction.mode = measure` and `execution.mode = shadow`; `real` is refused at start; records and the open position kept by `execution-store` off the decision path
- [x] 7.6 DISCARDED by the operator on 2026-12-11: no offline replay and no raw recording, ever. The scoreboard reads the direction log, one row per measurement; nothing in this change records the raw market
- [x] 7.7 Limit ledger of the simulated session kept and restored: every close writes a sealed ledger row (`execution-store::flow_ledger`), the closes of the last eight days are replayed at start (`entry-flow::ledger`), and a ledger of another settings fingerprint or a corrupt one leaves both breakers blocking with its reason
- [x] 7.8 Heartbeat save of the open position every `execution.heartbeat_us` of exchange time, and a `resumed` record with the length of the blind gap on the first event after a restart
- [x] 7.9 One source for the holding horizon and the protection deadline: `risk-simulation::HoldPolicy` on the session, from `barriers.horizon_secs` and `execution.protection_confirmation_us`; `HoldPolicy::REFERENCE` keeps the old literals
- [x] 7.10 Read-only status file (`V2_FLOW_STATUS_PATH`, `runtime-service::flow_status`), one JSON document replaced atomically every `execution.status_period_us`, off the decision path; per-stream silence restarts and route health through `market-data-binance::AdapterMonitor`
- [x] 7.11 Proposed operation settings of a measurement run as an example file in this folder (`measurement-run.operation.settings`), loaded and fingerprinted by a spec; nothing launched
- [x] 7.12 Live picture of every measurement, statistics of the day and no trained model: long and short share, conflict and context pressure of the fusion with `fusion.min_side_share`; state of the move as a label with an optional veto (`move_state.*`, off); volume of the thesis window against the level of the day as a no-trade filter (`volume.*`); all of it in the direction log (`direction-record-v3`) and in the status file
- [x] 7.13 Zones of the trading day: band memory of `zones.memory_us` (24 h, twelve slots, 384 bytes a band, at most `direction.band_capacity` bands), visits that held or broke a band (`zones.min_hold_quote`), strength multiplied by the hold share `(held + 1) / (held + broken + 2)`, statistics and approach recorded for the nearest ceiling and floor
- [x] 7.14 Piece audit: removed `kalman_trend`, `hurst`, `vwap_deviation`, `flow_efficiency`, `liquidity_sensitivity` (side is the sign of the price change), `trade_count_imbalance` (duplicate), `composite_v1`, the six unsigned gauges, `top_account_change` and `top_position_change` (unwired), and the un-runged slow duplicates; `oi_delta_regime` sits in the price-trend family and the fitted `hawkes` in the aggressor-flow family; a slow rung holds two independent families; the order book only times or vetoes, proved by a spec
- [x] 7.15 Stop and target from structure (`entry-flow::structure`, keys `structure.*`) with the verdicts `ZoneTooClose` and `RewardRiskTooLow`; the resting entry measured next to the taker entry for every candidate (`entry-flow::passive`, keys `passive.*`), measurement only
- [x] 7.16 Scoreboard tables by share band, by state of the move and by family against the clock control (`direction-host::tables`, `direction-store::SqliteDirectionLog::tables`): a check after the fact that nothing reads back
- [x] 7.17 Measuring apart from opening: every placed candidate is recorded with its reward to risk and followed, taker and resting, whatever the ratio; a simulated position opens only from `structure.min_reward_risk_to_open` (1.5, floor 1, a hypothesis), below it the verdict is `RewardRiskTooLow`. The single gate `structure.min_reward_risk` is removed.
- [x] 7.18 Liquidations and spot against the perpetual over the range: `liquidation_pressure` (signed liquidated notional of the rung against its aggressor volume, continuation convention) and `spot_lead` (minus the change of the divergence over the rung; a move spot led holds), one of each on every slow rung, families `ForcedFlow` and `Derivatives`. Both sign conventions are hypotheses the family scoreboard judges. Forty pieces a record.
- [x] 7.19 Resolved candidates count only within `history.memory_us` of exchange time (one day, never more); they feed the risk veto alone.
- [x] 7.20 `v2-flow-report <run folder>` (crate `flow-report`): read-only printing of the live picture, scoreboard tables, verdicts by vetoing rule, reward-to-risk bands, taker against resting entry and closed trades. Both stores gained a read-only open that reads in short steps.
- [x] 7.21 Disk: under `active-window-v1` the dataset recorder must be off (`dataset_policy.enabled = 0` in the general snapshot, as in the pilot snapshot), so nothing is written under `V2_DATASET_PATH`; a run writes its two SQLite logs, the status file and its own log.

### QA audit follow-up for measurement and Shadow

Audit baseline `qa` at `f9c2611`. The design entries below specify the source
evidence, impact, implementation boundary and proof. The checkboxes track evidence on QA. The exit evidence in the design distinguishes
verified behavior from repository-wide prerequisites and statistical validation.

- [x] 7.22 Add the instrument and Settings scope at the existing post-accept handoff. Fence mixed state on a pair change and require a matching scope for recovery. Prove switch, queued old events, no-op apply and mismatched or legacy restart. See [design 7.22](design.md#722-bind-the-lifecycle-to-the-applied-instrument-and-settings).
- [x] 7.23 Reuse canonical book freshness and bind the event admission outcome to Shadow. Advance blindness from the existing health or timer path when the book is stale or sources stop. Finish the optional-host ordering seam of 1.7 as needed. Prove frozen depth, total silence, fresh recovery and duplicate or late fills. Depends on 7.22. See [design 7.23](design.md#723-share-observation-authority-between-measurement-and-shadow).
- [x] 7.24 Make opening and closing durable scoped transitions through the existing writer. Make close, slot and limit ledger atomic and idempotent. Track durable acknowledgement for recovery and heartbeats. Prove queue full, write failure, interruption and retry without stalling intake. Depends on 7.22 and 7.23. See [design 7.24](design.md#724-make-shadow-transitions-recoverable-off-the-processing-path).
- [x] 7.25 Use the route-net plan for the opening ratio and audit display. Reuse canonical depth for impact independently of display depth, preserve Risk's veto, and retain measurable rejected candidates. Prove asymmetric fees, spread, impact, exact threshold and insufficient depth. Depends on 7.22 and 7.23. See [design 7.25](design.md#725-use-the-economic-plan-for-reward-to-risk).
- [x] 7.26 Bound derived log time, disk bytes and report read work using the existing writer and scoped store. Keep the recoverable position and required ledger horizon. Prove bounded rotation or suspension, concurrent reads and explicit coverage. Depends on 7.24. See [design 7.26](design.md#726-bound-disk-usage-and-read-work).
- [x] 7.27 Verify saved settings against the run and its records before recomputing statistics. Exercise missing and foreign files and one stable report cutoff. Depends on 7.22, 7.25 and 7.26. See [design 7.27](design.md#727-verify-report-provenance-before-computing-statistics).
- [ ] 7.28 Verify the complete Shadow path under artificial clocks and a bounded workload. Record p50/p95/p99 processing and queue lag, drops and memory with the optional lane on and off. Include a slow writer and concurrent report, the existing boundary guards, default-off compatibility and real-mode refusal. Depends on 7.22–7.27. See [design 7.28](design.md#728-integration-exit).
- [x] 7.29 Spot book quotes carry no venue time: the adapter stamps the local receive clock, about 250 ms ahead of futures venue time on the live feed. In the post-accept direction lane they entered and led the exchange-time merge and the observation clock, so about 70 % of futures depth, futures trades and mark prices and every spot trade were counted `late` and dropped (run `run-20261212T210938Z`: 249,951 in 2 h 20 min). Spot quotes now only set the spot mid, outside the merge and without moving the venue clock or the book age. Proof: `runtime-service::direction_spot_clock_spec`.
- [x] 7.30 A trade keeps its own venue time. After 7.29 about 10 inputs a second were still `late`: prints 50 to 100 ms older than the depth frame already in their paired book, and trades the cross-stream merge released behind other events. A trade is now refused only by a closed grid step, its own stream's sequence or a duplicate. A trade behind the observation clock updates the rolling state while its step is open and can fill a resting order placed before it; it never moves the observation clock, the book age or the measurement cadence. Proof: `runtime-service::direction_trade_clock_spec`.
- [x] 7.31 The spot best quote comes from `depth5@100ms`, not `bookTicker`. A spot socket that carried `bookTicker` delivered its trades 0.4 to 15 s behind the venue (p95 1.6 s in a 90 s probe), while trades alone or with the 10 Hz partial book stayed within about 0.7 s; its quotes were equally late yet stamped fresh on arrival. Still one spot socket. Proof: `market-data-binance::spot_parsing_spec`.

7.28 local Shadow and load proofs passed. The global units guard and historical
V1 prerequisite remain outstanding as documented in the design. Statistical
6.2.2 and live execution have separate admission criteria.
