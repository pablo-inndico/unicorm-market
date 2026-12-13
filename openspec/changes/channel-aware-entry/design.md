## Hypothesis

H-CH: inside an intact local channel, a rebound from an edge pays after costs
when the order flow at that edge does not press outward. A resting entry at
the touch pays more than a taker entry, because it saves the taker fee and half
the spread. That saving holds only while the adverse-selection loss of the
fills that then stop is smaller than it.

Source and rationale: range-bound mean reversion from inventory-driven
liquidity provision, which the zone map already counts as `held` against
`broken` visits. In the run of 2026-12-13 the floor held 36 times and broke 12.
For the fill rule and adverse selection of limit orders, see Harris (2003),
ch. 4, already cited by `entry-flow::passive`. For targets clustering at
levels, see Osler (2003), already cited by `entry-flow::structure`.

## How the three parts meet the existing flow

```
mids (1 s) ─► channel reading ─► channel_edge piece ─┐
flow, derivatives, liquidity pieces ─────────────────┼─► fuse ─► side
                                                     │
zone map + channel edges ─► structure barriers ──────┼─► plan (entry leg chosen)
                                                     ▼
                         Risk (same rules, maker or taker costs) ─► Shadow port
```

Nothing decides outside `fuse` and Risk. The clock control stays the baseline.

## 1. Channel reading and evidence (`entry-signals::channel`)

Units: prices in quote per base, distances in bps of the window low, and times
in exchange-clock microseconds.

- Window `W = direction.ladder.thesis_us` (600 s), over 1 s reference mids.
- `H = max(mid)` and `L = min(mid)`. Width `R = (H − L) / L · 10^4`.
- Edge band `ε = max(channel.edge_fraction · R, channel.min_edge_bps)`.
  Defaults are 0.15 and 1 bp.
- Touch: a mid within `ε` of an edge after a crossing of the midline.
- Intact when all of these hold:
  - `R ≥ channel.min_width_bps`, default 12;
  - both edges have at least `channel.min_touches` touches, default 2;
  - no mid lies beyond an edge by more than `ε`.

Piece `channel_edge`: role Thesis, family Structure, window `W`.

- **Vote:** Up when the mid is within `ε` of `L`, Down within `ε` of `H`, and
  abstain otherwise or when the channel is not intact.
- **Strength:** the edge's touches that held, divided by touches plus breaks
  inside the window. It is in `[0, 1]`, and abstains below 2 touches.
- **Validity:** one grid step. It passes the shared invariant check of the
  pieces (sign symmetry, bounds, determinism, expiry, stale abstention).

Fusion still needs `min_families` (2) families on the side. So a rebound trades
only when another family, such as absorption or flow at the edge, agrees.
Outward pressure from OFI, sweeps or CVD votes the other way and blocks it,
through the existing `min_side_share` rule.

### Squeeze, break and the larger channel (operator, 2026-12-13)

A channel that loses strength and narrows too much tends to break, and after
the break price trades in a larger channel.

- **Squeezed:** the width over the last `W` is at most `channel.squeeze_ratio`
  (default 0.5) of the width over the `W` before it. A squeezed channel is
  not faded, so `channel_edge` abstains: it is not taken as a rebound.
- **Broken:** the channel of the `W` that ended `channel.break_lookback_us`
  ago (default 60 s) was intact, and the mid now lies beyond one of its edges
  by more than `ε`. The reading then names the break side. It also reports
  the outer channel: the high and low over `channel.outer_windows · W`
  (default 4, so 40 min).
- **After a break,** the reading does not fade the new range until it forms its
  own touches. That takes at least one `W`, because the broken window still
  contains the old edges. If fusion sides with the break through the flow
  pieces, the target is the far edge of the outer channel, capped by the
  volatility target. If fusion has no side, nothing is placed, which is the
  "raise the bar, do not take part" choice. Both outcomes are recorded, so the
  report shows which one would have paid.

### Hot moments: opens, closes and volatility bursts (operator, 2026-12-13)

At the market open and close, price depends on news and volatility jumps. A
channel read before such a moment says little about the next minutes.

- **Scheduled hot windows**, in UTC minutes of the day, cover both
  daylight-saving offsets of the US cash session:
  - open: `channel.hot_open_start_min` 800 (13:20) to `hot_open_end_min` 890
    (14:50);
  - close: `channel.hot_close_start_min` 1190 (19:50) to `hot_close_end_min`
    1280 (21:20).
- **Burst:** the realized volatility of 1 s mid returns over the last 60 s is
  at least `channel.burst_ratio` (default 2.0) times that over the outer
  window.
- **Effect** of a hot window or a burst:
  - `channel_edge` abstains;
  - the entry-leg rule never chooses maker, because a resting order is the one
    adverse selection picks off;
  - barriers come from the volatility forecast, which already widens with the
    burst.

  Fusion may still name a side from the flow pieces. Each hot instant is
  tagged in the record, so the report can split the results.

## 2. Barriers (`entry-flow::structure`)

The channel edges are added to `Around` as levels ahead of and behind the
candidate. The existing rule then applies: the target is the minimum of the
volatility target and the level ahead, and the stop sits just beyond the level
behind.

One new term covers edge pressure on the target. The far edge is passed only
when the fused strength toward the trade is at least
`channel.breakout_strength` (default 0.6). The breakout pressure is then the
system's own vote at the decision instant. Otherwise the target stays at
`far edge − ε`.

`ZoneTooClose` and `min_reward_risk_to_open` are unchanged.

## 3. Entry leg (`entry-flow` and `execution-port`)

- **Rule:** maker when the plan is a rebound from the near edge (the mid
  within `ε` of the edge behind the side); taker otherwise.
- **Maker:** a limit at the touch (bid for a long, ask for a short). It fills
  when a trade prints through it by `passive.tick_quote` within
  `channel.rest_us` (default 120 s), and cancels otherwise. Barriers are taken
  from the fill price.
- **Risk:** Risk evaluates the plan once, at placement, with `legs.entry =
  Maker`, which economics already prices. A vetoed plan places nothing. While
  the order rests, the port is busy.
- **Shadow:** the port gains a resting state. The opening path and the report
  are unchanged, and an unfilled cancel is recorded with zero cost.

## Validation

- `flow-report` splits fusion results by entry leg and by whether the
  candidate was a channel rebound, against the clock control over the same
  instants. It reports net per trade, fill rate, and the share of fills that
  then stop.
- Defaults are fixed before the run (rule 13). A changed default is a new
  Settings fingerprint and a new sample.
- Gate to keep maker on rebounds: at least 200 resolved rebound trades, net per
  trade above 0 with a 95 % interval excluding 0, and above the taker variant.
  The taker variant comes from the resting-order measurement that already runs.

## Placement (module first)

| Part | Crate | Why there |
|---|---|---|
| Channel reading and `channel_edge` | `entry-signals` | Pure piece beside `zones` and `volatility`, under the shared piece invariants |
| Channel levels in barriers, breakout term | `entry-flow::structure` | Where the zone map already places target and stop |
| Entry-leg rule | `entry-flow::chain` | Where the plan is prepared for Risk |
| Resting state | `execution-port` (Shadow) | Owner of the simulated opening |
| `channel` section | `operation-settings` | Immutable, shared, read once |
| Report split | `flow-report` | Read-only scoreboard |

The fusion rule, the Risk rules, the frozen contracts, the general Settings
schema and live execution are untouched.
