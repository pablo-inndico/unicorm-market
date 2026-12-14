## Why

The signal shadow grew its own market-data intake, its own book and its own
signals beside the main runtime. Two intakes mean two versions of the market,
and the 2026-12-08 and 2026-12-10 runs showed the cost: a route that was
connected but silent kept reporting STREAMING, a worker that exhausted its
retries answered "no events" forever, and a frozen book stayed `Valid`.
Decisions made on such inputs are not reproducible and cannot be trusted.

The operator decided on 2026-12-11 (all captures and shadows stopped): ONE
data intake; signals and a slow direction layer live in the main flow; the
shadow is reduced to the local mode of the execution module (simulated
opening, closing, costs and result) with a `real` mode declared but refusing
to run.

## What Changes

- **A0 reliable intake.** Every stream has a silence bound taken from
  configuration; a worker exposes explicit health and a dead worker fails its
  poll; staleness is part of book validity; every event exposes its exchange
  event time and depth and trades can be ordered on that one clock; queue
  drops are counted per event kind.
- **A1 evidence contract.** One immutable value type for a piece of
  directional evidence and one function shape every piece implements.
- **A2-A8 (later sessions, each with its own approval).** Adapters over what
  V2 already computes, ports from V1, new pieces, horizon ladder and fusion,
  liquidity-zone map, direction scoreboard, execution port with `shadow` and
  `real` (refusing) modes.
- **Measurement integration.** The optional direction owner and Shadow chain
  run after canonical acceptance. Direction defaults to off and must be
  explicitly set to `measure`. The existing `BarrierRequest` integration and
  retirement of the standalone signal shadow remain separate gates.
- **QA audit follow-up.** Bind Shadow and its evidence to the applied instrument
  and Settings, enforce fresh and ordered observations, persist recoverable
  position transitions, reuse route-net economics for reward to risk, and
  bound the measurement logs and their reports. These changes make comparisons
  reproducible and make an interrupted run safe to inspect or resume within its
  original scope. The QA review at `f9c2611` is the baseline. The design and
  tasks state the concrete failures and the acceptance checks.

No frozen contract, contract test or protocol document changes in this
change's A0 and A1 slices. The frozen items the later slices would touch are
listed in `design.md` and need operator approval one by one.

## Capabilities

### New Capabilities

- `reliable-intake`: silence, health, staleness, one event clock and counted
  drops for the public market-data intake.
- `directional-evidence`: the immutable evidence value and the piece contract.

### Modified Capabilities

- None. `market-data-integrity` requirements stay as they are.

## Impact

- `crates/market-data-binance`: additive health, per-stream silence limits
  (disabled by default) and per-kind drop counters.
- `crates/runtime-core`: additive pure modules over immutable events and
  snapshots; no existing body changes.
- `crates/operation-settings`: one new `intake` section.
- `crates/entry-signals`: new `evidence` module.
- Follow-up changes are scoped to the optional post-accept direction and Shadow
  hosts, `entry-flow`, their storage adapters, report and operation settings.
  Reuse the existing applied Settings Arc, freshness helper, bounded event
  merge and economic plan figures. Risk retains its veto.
- Live execution stays unreachable and disabled by default.
