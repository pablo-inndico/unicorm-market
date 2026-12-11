## 1. A0 — Reliable intake

- [x] 1.1 Explicit worker health; a worker that ended on its own fails `poll` with its reason
- [x] 1.2 Per-stream silence limits from configuration, disabled by default
- [x] 1.3 Staleness as part of book validity, over the immutable snapshot
- [x] 1.4 Exchange event time accessor and bounded event-time ordering of depth and trades
- [x] 1.5 Queue drops counted per event kind and exposed
- [x] 1.6 `intake` section in the operation settings
- [ ] 1.7 Bind the intake section to the adapter configuration, the book reader and the merge at the composition root (integration)

## 2. A1 — Evidence contract

- [x] 2.1 Immutable `Evidence` value with validated strength, horizon role, family and freshness
- [x] 2.2 `EvidencePiece` function shape over one frozen input snapshot

## 3. Later slices (not started; each needs its own approval)

- [ ] 3.1 A2 adapters over existing V2 metrics
- [ ] 3.2 A3 ports from V1 with their tests
- [ ] 3.3 A4 new pieces (CVD, Hurst, fitted Hawkes experimental)
- [ ] 3.4 A5 horizon ladder and transparent fusion
- [ ] 3.5 A6 liquidity-zone map
- [ ] 3.6 A7 direction scoreboard against the clock control
- [ ] 3.7 A8 execution port: `shadow` wraps the simulation, `real` refuses to run
- [ ] 3.8 Integration at the post-accept evidence seam, `direction.mode = measure`
