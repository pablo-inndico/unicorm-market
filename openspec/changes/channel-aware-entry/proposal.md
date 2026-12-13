## Why

On 2026-12-13 the operator observed that BTCUSDT oscillates inside short local
channels and asked the system to use them. The goal is small repeated net gains,
such as 6 bps, about 2 USD on a 3,300 USDT position.

The operator rejected a first draft that measured the channel as a separate
cohort. The channel has to complement what exists: the same fusion and the same
Risk decide on what they see. The entry can be maker as well as taker, and
pressure at the edges must shape the target.

Today the pieces exist but are not joined:

- Fusion votes only from flow, derivatives and structure pieces. It has no
  reading of a local channel, so in a range it returns `NoThesis`. In run
  `run-20261213T114118Z` (71 min, `qa` 03c5bb4), the 10 min range was 17 to
  31 bps and price swung between its outer thirds 1 to 3 times per window.
- The zone map places the target and stop but never informs the side.
- Economics already prices a maker entry (`PlanTerms.legs.entry`), but the
  Shadow port always opens taker. The resting entry in `entry-flow::passive` is
  measured only.

## What Changes

One pipeline, three additions:

1. **Channel evidence** (`entry-signals`). This is a pure channel reading over
   the 10 min thesis window. It produces a Structure family Thesis piece,
   `channel_edge`, that votes toward the opposite edge when the mid sits at an
   intact edge. It goes through `fuse` with every other piece, with no weight.
   Flow pieces that press out of the channel vote against it. So the same rule
   either confirms the rebound, refuses on a split, or sides with the breakout.
2. **Channel-aware barriers** (`entry-flow::structure`). The channel edges join
   the zone map as levels. The target of a rebound sits before the far edge
   when that edge holds. It may extend to the volatility target when the fused
   strength toward the trade shows the far edge giving way. The stop sits
   outside the near edge.
3. **Maker entry in the decision** (`entry-flow::chain` and `execution-port`).
   The chain chooses the entry leg by one rule: rest a limit at the touch when
   the plan is a rebound from the edge the mid sits on, otherwise take. Risk
   sees the plan with that leg's costs and keeps its veto. Shadow simulates the
   resting order with the conservative fill rule of `entry-flow::passive`, and
   cancels it after its rest time.

## Out of scope

- No change to the fusion rule, Risk rules or the frozen contracts.
- No change to the general Settings schema or live execution.
