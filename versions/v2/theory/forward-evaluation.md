# Endpoint labels and proper scores

Definition/version: forward-evaluation schema1. Owner: the separate pure
market-analysis forward evaluator. Hypothesis: a causally frozen terminal-return
forecast can be evaluated against later qualified outcomes without leaking those
outcomes into its origin, fitting or calibration. Technical correctness does not
establish predictive skill. This implements the project outcome/scoring definitions
in [Roadmap6 plan section2A](../contracts/roadmap-6-analysis-plan.md).

Let t be the registered evaluator origin, H the unchanged configured operation
horizon, M0 the qualified native origin midpoint, and MH the latest qualifying
endpoint actually observed by t+H. Prices are positive quote/base. The endpoint's
receive age at t+H must not exceed the existing context decision cadence.

`y_H = 10000 * (MH / M0 - 1)` in bps.

An absent, invalid, late, gapped, incompatible or over-age endpoint has no outcome.
There is no interpolation or zero imputation. Event/receive/publication/consumer
observation times and role/deadline are retained separately. Actual maturity is
required even when the endpoint candidate is already known before H.

For supplied frozen q10<=q50<=q90 and tau in {0.1,0.5,0.9}:

`u_tau = y_H - q_tau`

`pinball_tau = u_tau * (tau - 1[u_tau < 0])`

Report each loss and their arithmetic mean, in bps. For the nominal central80%
interval, single-observation coverage is `q10 <= y_H <= q90` and width is
`q90-q10`. Interval score (alpha=0.2) is:

`width + 10*(q10-y_H)` below q10;

`width + 10*(y_H-q90)` above q90;

`width` inside, including either endpoint.

This is the quantile/interval scoring methodology motivated by S6, Gneiting and
Raftery2007, in the existing [primary-source research inventory](../research/roadmap-6-analysis-research.md).
Our receive-time endpoint convention, touching-boundary purge,4096-row/16MiB
limits and chronology are PROJECT policies, not empirical results from that paper.
No probability of profit, cost adjustment, target-before-stop or timeout payoff
is computed. No fitted parameters, confidence interval or admission is estimated.

Example: y=20bps and q=(-10,0,10) yield losses(3,10,9), mean22/3bps,
coverage=false, width20bps and interval score120bps. At y=0, coverage=true,
width20bps and interval score20bps. Missing forecast is no score; finite-input
overflow is explicit and does not erase an otherwise valid market outcome.

The new artificial-clock tests cover maturity, endpoint equality/age, late data,
chronological role separation and purge, frozen model/prediction, explicit missing
states, score oracles/overflow, same Settings and bounded ownership. Later6.5.2
owns matched-origin B0/B1/C1 comparisons, aggregate/dependence-aware uncertainty,
coverage, exclusions and statistical disposition under its separately approved
finite budget. No study or predictive acceptance is delivered here.
