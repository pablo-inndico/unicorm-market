## 1. A0 — Reliable intake

- [x] 1.1 Explicit worker health; a worker that ended on its own fails `poll` with its reason
- [x] 1.2 Per-stream silence limits from configuration, disabled by default
- [x] 1.3 Staleness as part of book validity, over the immutable snapshot
- [x] 1.4 Exchange event time accessor and bounded event-time ordering of depth and trades
- [x] 1.5 Queue drops counted per event kind and exposed
- [x] 1.6 `intake` section in the operation settings
- [x] 1.6b Spot adapter: the same explicit worker health and per-kind drop counts as the futures adapter
- [ ] 1.7 Bind the intake section at the composition root. Done: the stream silence limits of the futures adapters and of the spot adapter (`runtime-service::operation_binding`, only when `V2_OPERATION_SETTINGS_PATH` names a file; without it the limits stay disabled); `book_stale_after_us` is read by `direction-host::input` and its duplicate `direction.book_stale_after_us` was removed. Open: the merge keys have no consumer in `runtime-service` yet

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
- [ ] 7.6 Offline replay of a recorded capture through `direction-host`: not built. The only study on disk (`study-1796941489468369000`) was taken with `raw_recording: false` and holds one midpoint and six derived features every five seconds, not the accepted depth, trade, mark-price, liquidation and open-interest events the rolling state needs
- [x] 7.7 Limit ledger of the simulated session kept and restored: every close writes a sealed ledger row (`execution-store::flow_ledger`), the closes of the last eight days are replayed at start (`entry-flow::ledger`), and a ledger of another settings fingerprint or a corrupt one leaves both breakers blocking with its reason
- [x] 7.8 Heartbeat save of the open position every `execution.heartbeat_us` of exchange time, and a `resumed` record with the length of the blind gap on the first event after a restart
- [x] 7.9 One source for the holding horizon and the protection deadline: `risk-simulation::HoldPolicy` on the session, from `barriers.horizon_secs` and `execution.protection_confirmation_us`; `HoldPolicy::REFERENCE` keeps the old literals
- [x] 7.10 Read-only status file (`V2_FLOW_STATUS_PATH`, `runtime-service::flow_status`), one JSON document replaced atomically every `execution.status_period_us`, off the decision path; per-stream silence restarts and route health through `market-data-binance::AdapterMonitor`
- [x] 7.11 Proposed operation settings of a measurement run as an example file in this folder (`measurement-run.operation.settings`), loaded and fingerprinted by a spec; nothing launched
