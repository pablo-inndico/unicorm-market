# Two-layer economic edge plan: 10-minute direction and order-book entry

Status: PLANNED, operator-directed 2026-12-08. Sections 7-9 (exits, algorithm
improvements, Risk engine) are the operator-approved direction. The earlier
fixed-rule "strategy v1" draft was withdrawn the same day: the product stays a
probabilistic decision system, not a rule bot. Planning artifact only: no code,
test, build, capture, Settings change or authority change follows from this
document. Each slice below needs its own approval, OpenSpec task and TDD scope.
The running calendar-v3 6.2.2 capture and its frozen 6.0c protocol are not
modified.

## 1. Why

The first B0/B1/C1 experiment uses six microstructure inputs (spread, depth
imbalance, fast/slow volatility, executed imbalance, latest-pair quote
liquidity change) against a 10-minute terminal return. Order-book imbalance and
OFI are documented as contemporaneous or seconds-ahead effects; at 10 minutes
their information is largely diluted. Observed run
`study-1796755191275645000` (4 h, BTCUSDT perpetual, 2,602 matured labels):

| Quantity | Value |
| --- | --- |
| 10-minute return standard deviation | about 21 bps |
| Share of windows with absolute move above 10 / 20 bps | 62 % / 30 % |
| Median represented spread | about 0.02 bps (one tick) |
| Raw correlation of each C1 input with the 10-minute return | -0.05 to +0.04 |
| Independent 10-minute windows in 4 h | about 24 (standard error of a correlation about 0.2) |

These are descriptive diagnostics of one short run, not a study verdict.
Venue fees are a percentage of notional per side (reference: maker 0.02 % =
2 bps, taker 0.05 % = 5 bps), so a round trip costs about 4 bps maker-only,
7 bps mixed and 10 bps taker-only. A pinball-loss improvement alone does not
show that a decision clears this cost.

## 2. Two layers, mapped to existing phases

No new architectural layer is created, with one measured exception approved by
the operator on 2026-12-11: a direction owner in the main flow that reads
accepted evidence after acceptance and emits a measurement
(`direction.mode = measure`). It decides nothing and grants no Risk, Entry or
order authority. Every other responsibility lands in the phase that already
owns it in `openspec/project/roadmap.md`.

| Responsibility | Owning phase | Notes |
| --- | --- | --- |
| Futures trade-stream liveness; optional raw recording for recomputation | V2-5E maintenance | Liveness repaired in commit d3afc1d (futures and Spot streams reconnect after 10 s of silence, TDD); raw recording still optional. No new collector. Other altcoins and other venues stay DEFERRED in the source ledger until an explicit decision |
| Layer A: direction over H = 10 min from positioning inputs | V2-6 new analysis modules | Liquidation bursts, OI with price and funding regimes, Spot-versus-perpetual premium and leadership, sustained executed-flow (CVD) over 1-5 min. Output: side, expected gross edge in bps, uncertainty, or NO_TRADE |
| Layer B inputs: event-exact order-book signals over 1-30 s | V2-6 new analysis modules | Microprice, L1-L5 queue imbalance, event-accumulated OFI (currently DEFERRED in Roadmap 6), best-level queue depletion, multi-level sweeps, Spot-to-perpetual lead |
| Payoff target/stop/deadline and handoff | 6.4.1 / 6.4.2 (closed) | Reused unchanged |
| Entry and position vetoes | V2-7 | Stale data, spread, loss budget, signal age; unchanged scope |
| Layer B execution: maker placement, cancel/replace, queue-position model, markout at 1/5/30 s, separate fees | V2-8 fill model, Shadow only | Simulation is the only execution adapter; no live order path |
| Recomputing signals from recorded events | V2-9 | Uses the planned replay |
| Final acceptance in net bps per trade | V2-11 | New preregistered protocol; 6.0c is not changed |

## 3. Operator decisions recorded 2026-12-08

1. Economic acceptance: Layer A/B candidates are additionally judged by net bps
   per trade after fees and adverse selection, on data not used for fitting.
   This is a new preregistered protocol; it does not alter or replace the frozen
   6.0c / calendar-v3 criteria of the running capture.
2. Parallel V2-8 Shadow fill model: the roadmap allows parallel work once its
   input contract is frozen and earlier authority is unchanged. The canonical
   L1000 book and futures trades are frozen (tag v1.0.0), so the V2-8 maker
   fill/markout simulator may be planned in parallel with 6.2.2. It grants no
   Risk, Entry or order authority.

## 4. Acceptance thresholds

Each slice in sections 7-9 states its own exit. Economic acceptance is net bps
per trade after fees and adverse selection, on later data, with thresholds
frozen in the slice's preregistration before any outcome is seen (rule 13).

## 5. Order and exit gates

0. V2-5E maintenance: DONE in source. Commit d3afc1d bounds silence on the
   futures and Spot streams (reconnect after 10 s without data), with TDD; it
   addresses the `no futures aggressor trades` gap seen in run
   study-1796755191275645000. Remaining: confirm it live in a capture built from
   d3afc1d or later (no separate task). Optional raw event recording with a disk
   cap stays a separate decision.
1. Then the Pareto delivery order in section 10, starting with the Risk
   engine safety/economics separation. Small real capital remains out of scope
   until V2-11 accepts; live trading stays disabled by default.

## 6. Explicitly out of scope

Pure market making in BTCUSDT (one-tick spread, co-located competition),
millisecond queue racing (measured source age about 338 ms via VPN), live
orders, changes to the running 6.2.2 capture, and post-hoc threshold changes.

## 7. Exit management (V2-7 Position Risk + V2-8 execution)

### 7.1 Evidence from V1

The V1 reference (`versions/v1/crates/risk/src/position_monitor.rs`) entered
with the right or neutral direction but lost on exits:

- All four BTCUSDT Shadow exits listed in
  `docs/reports/runtime-rollout-readiness-2026-08-23.md` are `risk_exit` with
  `safety_category=observability_failure`, 6 s to 5.6 min after entry. Gross
  results were +0.21, -0.09, 0.00 and +0.36 quote; each paid about 1.40 quote
  of explicit cost (about 10 bps taker round trip), so every trade lost.
- `classify_safety` exits immediately on lost connection and after 20 s of an
  invalid book (recovery ladder), regardless of thesis or price.
- The reversal forecast is a hand-weighted blend (0.08 + 0.40 thesis + 0.22
  multi-horizon + 0.15 hazard + 0.10 shock + ...), fixed regime values (0.9
  Reversal, 0.65 Stress) and `calibration_status: Advisory`.
- Hazard mixes elapsed time, short-horizon adverse flow, cost deterioration and
  local regime with fixed weights, so seconds-scale noise can end a
  minutes-scale thesis.
- Exits are taker.

### 7.2 Design

E1. Safety separated from economics. At fill, a venue-resident reduce-only
protective stop is placed (Shadow: simulated as resting). Loss of local
observability then means HOLD under venue protection, not a market exit. A
safety exit is reserved for: protective order not confirmed, liquidation
distance below the configured floor, or venue connectivity lost with no
confirmed protection.

E2. In-trade re-forecast. On every material update while open, the admitted
horizon estimator is re-evaluated for the REMAINING horizon (H minus elapsed)
from the current mid, producing conditional quantiles of the remaining return.
Expected remaining net value = E[remaining return] - exit cost - uncertainty
penalty. Hold while it is materially positive; reduce or exit when it is not.
This replaces the hand-weighted reversal blend with the same calibrated model
that justified the entry. V1's `optimize_posterior` structure (hold / reduce /
partial / exit with a materiality floor) is reused as the decision shape.

E3. Partial exits. Take a fraction when price reaches the upper conditional
quantile of the remaining distribution; protect the rest by moving the venue
stop to break-even plus costs. Fractions respect venue minimum quantity and
notional (as V1 `round_fraction`).

E4. Exit timing from the book. Once E2/E3 decide to exit, a short-horizon
(1-30 s) book estimator (microprice, event-exact OFI, queue depletion) chooses
between exiting now as taker or resting a maker order for up to N seconds.
Short-horizon signals never decide that the thesis is broken.

E5. Measurement per trade: MFE, MAE, exit reason, exit path (maker/taker),
realized net bps, and the counterfactual net bps of holding to H. Acceptance:
the new exit policy beats hold-to-H and the V1-style policy in net bps on the
same later trades.

## 8. Algorithm improvements (V2-6)

G1. Event-exact order-book estimator: microprice, L1-L5 queue imbalance, OFI
accumulated per book event over 1/5/30 s, queue depletion and sweeps. Feeds E4
and entry timing. (Currently DEFERRED in Roadmap 6; becomes a planned slice.)

G2. Horizon-appropriate input families for the 10-minute estimator, each tested
sequentially against frozen C1 under its own preregistration: forced
liquidation intensity, OI change with price and funding, Spot-versus-perpetual
premium and leadership, sustained executed-flow imbalance over 1-5 min. The
model learns their weight; no hand-coded trigger rules.

G3. Multi-horizon structure: one thesis estimator at H (operator-selected,
e.g. 5/10/15 min) and one execution estimator at 1-30 s. They are separate
models with separate admissions.

G4. Model capacity: after linear families, a non-linear quantile model
(gradient-boosted quantiles) is a candidate only if it beats the admitted
linear model on later data; the adaptive lifecycle already provides rolling
refit and frozen comparison.

G5. Calibration by side and regime: quantile coverage and direction accuracy
are monitored separately for LONG and SHORT (V1 Phase 3 produced 42,191 LONG
versus 30 SHORT decisions, a bias to detect, not to trade on).

## 9. Risk engine (V2-7)

### 9.1 What exists

V1 (frozen reference, about 10.7k lines in `versions/v1/crates/risk/src`):
independent rules aggregated with hard vetoes (liquidity/spread, data quality,
connectivity, volatility, market state, model confidence and uncertainty,
signal age, execution cost, reward/risk, per-trade risk, position sizing, daily
loss and target, session, account margin and liquidation, emergency veto, risk
memory); dynamic barriers with `advisory-first-passage-v2`; an economic
optimizer (hold/reduce/partial/exit, 0.5 bps materiality); the position
monitor and recovery ladder; calibration reports (Brier, log loss, ECE,
quantile coverage).

V2: the V2-7 phase is specified in the roadmap but not implemented. 6.4.1
payoff authority and 6.4.2 Economics/Risk handoff already deliver one checked
immutable input to Risk.

### 9.2 Weaknesses, with evidence

| Id | Weakness | Evidence |
| --- | --- | --- |
| W1 | Observability failure forces exits | 4 of 4 reported Shadow exits (section 7.1) |
| W2 | Fixed reward/risk minimum overrides probabilities | Phase 3 campaign: 34,553 of 42,481 decisions (81 %) blocked by `reward_risk_below_minimum`, 7,668 by non-positive utility; zero trades opened |
| W3 | Hand-weighted, uncalibrated scores drive actions | Reversal, hazard and shock weights are constants; first-passage is a sqrt-time heuristic marked advisory |
| W4 | Costs assume taker on both legs and stack conservative deductions | `execution/src/runtime.rs:42` uses `CostAssumptions::published_venue_taker()` (5 + 5 bps fees + 1 + 1 bps slippage, `domain/src/economic.rs:97-104`, "used conservatively for both sides"); `execution/src/eligibility.rs:228-236` then subtracts price distance, spread, depth-scaled slippage, footprint, fees, funding, management (exit slippage again) and risk penalty. Units are correct (bps of notional, `realtime-runtime/src/runtime/support.rs:637`); the maker reality of about 4 bps round trip was modelled as 12 bps or more before spread and penalties |
| W5 | Sizing uses stop distance only | Forecast uncertainty and recent calibration do not change size |
| W6 | One-sided decision flow not flagged | 42,191 LONG versus 30 SHORT in Phase 3 |

### 9.3 Improvements, Pareto order

R1. Safety/economics separation with venue-resident protection (solves W1).
Smallest change, largest effect on realized losses.

R2. One economic criterion: enter only when expected net utility from the
calibrated distribution exceeds a materiality margin plus an uncertainty
penalty. Reward/risk becomes a reported diagnostic, not a veto (solves W2).

R3. Calibrated first-passage probabilities: estimate P(target first),
P(stop first), P(timeout) empirically from forward-evaluation paths of the
admitted model, with reliability checks reusing V1 calibration metrics
(Brier, ECE) as acceptance gates (solves W3).

R4. Cost model by execution path (solves W4). Fees are a percentage of
NOTIONAL per leg (notional = margin x leverage), expressed in bps only as a
unit: maker 0.02 % = 2 bps, taker 0.05 % = 5 bps (operator fee profile in
Settings, including any VIP/BNB discount). Default path is maker on both legs
(4 bps round trip). A maker leg pays no spread and no slippage; its risk is
non-fill and adverse selection, measured by the V2-8 markout, not charged as a
fixed fee. Taker legs (protective stop, forced exit) pay taker fee plus spread
and depth-based slippage. Each deduction appears once; V2 Settings currently
hold one entry and one exit fee (`runtime-core/src/horizon.rs:78-79`) and
gain an explicit maker/taker split per leg.
The current saved V2 Settings carry the V1 defaults: capital 10,000, entry and
exit fee 5 bps each and 10 bps spread uncertainty (20 bps known conservative
cost). Operator report: V1 showed about 12 USD of fees on a 200 USD entry while
Binance charged about 0.50 USD (ADA). 12 USD is exactly 12 bps (5 + 5 fees +
1 + 1 slippage) of 10,000 USD notional, so the estimate was taken on a notional
far above the operator's real order. R4 therefore also requires: notional from
the actual margin x leverage of the order, fee profile from the account's
commission rates, and a displayed per-trade cost reconciled against the venue
fill.

R5. Uncertainty-aware sizing: base risk 2.5 % of margin per trade, scaled down
by interval width relative to its median and by risk-memory drawdown state,
capped at a quarter-Kelly fraction (solves W5).

R6. Governance monitors: veto share per rule (review when one rule blocks more
than 50 % of decisions), side balance and per-side calibration (solves W6).

Hard limits (operator input 2026-12-08), unchanged by any model output:

| Parameter | Value | Rationale |
| --- | --- | --- |
| Margin per trade | 100-500 USDT | Operator input; small enough not to move the book |
| Leverage cap | x10 | A stop of about 16 bps plus 7 bps fees costs about 2.3 % of margin; liquidation stays near 1,000 bps away |
| Notional | 1,000-5,000 USDT | Margin x leverage, far below BTCUSDT best-level depth |
| Risk per trade | at most 2.5 % of margin | Upper bound for R5 |
| Daily stop | 3 stopped trades or -7 % of margin | Limits a bad regime day |
| Weekly stop | -15 % of margin; pause until review | Limits drift |
| Liquidation distance | at least 5 x protective stop distance | Venue liquidation never precedes the stop |

At x50 a single stop would cost about 11-12 % of margin, so higher leverage is
rejected.

### 9.4 Atomic candidate cost plan (design only, not implemented)

Operator direction 2026-12-08: every entry or candidate entry computes its
costs atomically, like Settings, and that immutable result propagates to the
Risk engine. Implementation waits for the V2-7/V2-8 phase (section 10).

- One immutable `CandidateCostPlan` per candidate, created once and shared by
  Arc. It retains the SAME complete Settings Arc and the SAME barrier intent
  (6.4.1) and is rejected on reuse with foreign Settings, a different intent or
  an expired origin, exactly like existing analysis contracts.
- Sizing from Settings: margin = starting capital x max exposure fraction;
  notional = min(margin x leverage, max notional); quantity = notional / origin
  mid. No hidden default capital: the operator's real capital is required.
- Fee schedule: maker and taker rates as Settings fields (percentage of
  notional, carried in bps), set from the account's commission rates. Each leg
  (entry, target exit, stop exit, timeout exit) declares Maker or Taker.
- Each cost once: fee on each leg's own notional; half-spread only on taker
  legs (reference is the midpoint); depth impact only from the separate
  footprint owner; no fixed slippage, management or penalty add-ons.
- Outputs: per-path cost and net result in quote and bps (target, stop,
  timeout), worst-case loss in quote, and the loss budget
  (capital x per-trade loss fraction) so Risk can veto without recomputing.
- Propagation: the handoff to Risk (6.4.2) carries the cost plan; the payoff
  gate `MissingExecutionCosts` clears only when a valid plan is attached.

Current V2 defect to fix in that phase: `SettingsCandidate::operation_profile`
(`runtime-core/src/settings.rs:356-361`) passes `max_spread_bps`, a spread VETO
limit, as `spread_uncertainty_bps`, so the context reports 5 + 5 + 10 = 20 bps
"conservative" cost. A Settings schema change (maker/taker fields) changes the
Settings identity pinned by the 6.2.2 protocol and therefore needs an explicit
operator decision when this phase starts.

## 10. Delivery order (Pareto)

0. Stable foundations first. No upper layer starts until the data base stops
   closing on network faults. Gate: one bounded live capture built from
   d3afc1d or later runs at least 24 h with zero terminal stops caused by
   network or source failures; every outage reconnects and stays within the
   censored-outage budget. Recent repairs (TLS handshake bound, stream
   silence bound, outage budget, endpoint grace) are confirmed live there.
   Then the V2-6 analysis and metrics (6.2.2 and the items below) precede
   V2-7 Risk, which precedes V2-8 execution, as the roadmap requires.
1. R1 + E1: safety/economics separation and venue protection (V2-7).
2. R2 + R3 + R4: single utility criterion with calibrated first-passage and
   the atomic candidate cost plan of section 9.4 (V2-7, uses 6.4.1/6.4.2).
3. E2 + E3: in-trade re-forecast and partial exits (V2-7).
4. G1 + E4 + R4: event-exact book estimator for exit/entry timing and cost
   path (V2-6 + V2-8 Shadow fill model).
5. G2 + G5: positioning input families and per-side calibration (V2-6).
6. R5 + R6: uncertainty-aware sizing and governance monitors (V2-7).
7. V2-11: combined Shadow acceptance in net bps; live capital only after it
   accepts, within the hard limits above.

Each item needs its own approval, OpenSpec task, TDD scope and acceptance
report. V1 is ported by behavior and contract, never edited.
