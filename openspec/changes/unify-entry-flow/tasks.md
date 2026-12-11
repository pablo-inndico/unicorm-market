## 1. A0 — Reliable intake

- [x] 1.1 Explicit worker health; a worker that ended on its own fails `poll` with its reason
- [x] 1.2 Per-stream silence limits from configuration, disabled by default
- [x] 1.3 Staleness as part of book validity, over the immutable snapshot
- [x] 1.4 Exchange event time accessor and bounded event-time ordering of depth and trades
- [x] 1.5 Queue drops counted per event kind and exposed
- [x] 1.6 `intake` section in the operation settings
- [x] 1.6b Spot adapter: the same explicit worker health and per-kind drop counts as the futures adapter
- [ ] 1.7 Bind the intake section to the adapter configuration, the book reader and the merge at the composition root (integration)

## 2. A1 — Evidence contract

- [x] 2.1 Immutable `Evidence` value with validated strength, horizon role, family and freshness
- [x] 2.2 `EvidencePiece` function shape over one frozen input snapshot

## 3. A2 — Pieces over what V2 already measures

- [x] 3.1 One vote rule for every piece (`pieces::engine`) and per-piece `piece_<name>` settings with bounds
- [x] 3.2 Shared invariant check: sign symmetry, bounded strength, determinism, expiry, stale and insufficient-data abstention, settings identity
- [x] 3.3 Fourteen pieces: ofi, queue_depletion, best_imbalance, sweep, trend, vwap_deviation, trade_imbalance, trade_count_imbalance, multi_level_ofi, depth_imbalance, spot_perp_basis, liquidation_imbalance, top_position_change, top_account_change
- [ ] 3.4 Host mapping from the runtime-core and market-observation snapshots to the frozen inputs of the pieces (integration; `entry-signals` may not depend on `runtime-core`)

## 4. A3 — Ports from V1

- [x] 4.1 Ten pieces, V1 formulas kept and every V1 constant a bounded key: absorption, flow_persistence, flow_efficiency, liquidity_persistence, depth_delta_pressure, shock, oi_delta_regime, forced_flow, kalman_trend, composite_v1
- [x] 4.2 Four unsigned gauges (no side, never vote): liquidity_resiliency, book_fragility, derivatives_stress, hawkes_proxy
- [ ] 4.3 Not ported: V1 transition pressure (continuation, exhaustion, failed move), state classifier and liquidity sensitivity; they read other V1 composites and wait for the ladder
- [ ] 4.4 Rolling state that feeds the ported pieces (windows of samples, depth maxima) at the host

## 5. A4 — New pieces

- [x] 5.1 cvd (one to five completed minutes) and hurst (dyadic-lag scaling exponent on one-minute closes), both experimental
- [ ] 5.2 Fitted Hawkes (experimental): not started; needs an estimator of the kernel from event times and its own validation plan

## 6. Later slices (not started; each needs its own approval)

- [ ] 6.1 A5 horizon ladder and transparent fusion
- [ ] 6.2 A6 liquidity-zone map
- [ ] 6.3 A7 direction scoreboard against the clock control
- [ ] 6.4 A8 execution port: `shadow` wraps the simulation, `real` refuses to run
- [ ] 6.5 Integration at the post-accept evidence seam, `direction.mode = measure`
