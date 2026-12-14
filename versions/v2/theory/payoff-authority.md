# Endpoint distributions, first passage and executable payoff

## Definition and sources

This specification belongs to Roadmap6 task6.4.1. It introduces checked intent
and missing-authority contracts, not a new predictive feature or statistical
model. Original midpoint, units, source identities and values are borrowed.

Let X(u) denote the signed relative movement from the declared origin reference,
in bps: positive means favorable to the explicitly supplied Long/Short side.
Let a>0 be target distance and b>0 stop distance. At a fixed elapsed horizon H,
the idealized first-touch events depend on the ENTIRE path up to H:

- tau_target = inf { u in (0,H] : X(u) >= a };
- tau_stop = inf { u in (0,H] : X(u) <= -b };
- an empty first-touch set has time infinity.

A first-hitting time uses prior/current path information. Endpoint values and
path maxima are different random variables, as illustrated by MIT's treatment
of stopping times and the reflection principle. That example assumes Brownian
motion; its formula and assumptions are NOT adopted by this system.
[MIT 6.265/15.070J, Lecture7](https://ocw.mit.edu/courses/15-070j-advanced-stochastic-processes-fall-2013/aca1518a09539a09ddd37428ab0d0268_MIT15_070JF13_Lec7.pdf).

The following partition and choices are PROJECT definitions for a future
compatible path model, not a literature claim that such a model already works:

| Outcome | Event under complete ordered observation |
| --- | --- |
| Target first | tau_target <= H AND tau_target < tau_stop |
| Stop first | tau_stop <= H AND tau_stop < tau_target |
| Timeout | tau_target > H AND tau_stop > H |

A fully ordered touch AT H wins over timeout. Distinct positive barriers cannot
be reached simultaneously by one scalar point; aggregated bars containing both
levels without their order are ambiguous, not evidence of either outcome. With
complete scope and a specified monitoring rule these events exhaust outcomes.
Missing/gapped/censored observations add UNKNOWN; they cannot be reassigned to
timeout or normalized away to make probabilities sum to one.

## Counterexample: the same endpoint tells different stories

For a=20bps, b=10bps, each path below starts at0 and ends at+2bps:

| Ordered observed movements, bps | First observed outcome |
| --- | --- |
| 0 -> +20 -> -10 -> +2 | Target first |
| 0 -> -10 -> +20 -> +2 | Stop first |
| 0 -> +1 -> -1 -> +2 | Timeout under this declared observed path |

The first two ALSO share their maximum and minimum. Neither their endpoint,
endpoint distribution/quantiles, nor their unordered extrema establish which
barrier was first. All three can belong to identical terminal distributions while
having different first-exit outcomes. A finite witness test accompanies this
example; it is a mathematical information-loss counterexample, not a production
path labeler, a fitted probability or empirical evidence of market edge.

The unconditional terminal mean/median is also not the conditional timeout
return. A future timeout-payoff model needs the distribution of the return GIVEN
neither barrier occurred, under the same origin, side, H and monitoring scope.
Zero gross timeout, minus-fees timeout, and q50-as-timeout are all unsupported
fallbacks. Existing q10/q50/q90 remain the unchanged endpoint estimates only.

## Monitoring, reference and execution are distinct

The current contract borrows the qualified midpoint as an ORIGIN VALUATION.
It does not choose an exchange trigger reference (trade, mark, bid or ask), a
continuous interpolation between snapshots, an executable entry price or fills.
A future path model must specify reference, source ordering/resolution, equality
at barriers/deadline, gaps, censoring, coverage and conditional calibration before
its results can supply predictive first-passage authority. An ordered historical
path describes a realization; it does not establish a calibrated future chance.
Observed-snapshot monitoring only establishes FIRST OBSERVED touch, not every
intrainterval crossing. A full L1000 book is not a time-complete price trajectory.

A triggered stop and an actual execution price can differ; limit orders may also
remain unfilled. The SEC's equity-market bulletin illustrates this generic
trigger/fill distinction. It is not used as a Binance-specific execution rule.
Actual venue/fill behavior belongs to the future execution adapter and model.
[SEC Investor Bulletin: Understanding Order Types](https://www.investor.gov/introduction-investing/general-resources/news-alerts/alerts-bulletins/investor-bulletins-14).

Jumps, spread, queue competition, partial fills, funding and slippage therefore
prevent treating target distance as guaranteed cash gain or stop distance as a
maximum realized loss. Gross conditional outcome payoff and complete, scenario-
consistent execution costs need separate authority. Neither is implemented here.
Future net expectation would require a joint compatible set of first-exit outcome
weights and conditional realized payoffs/costs; no such sum or utility is computed
by6.4.1, and favorable descriptive direction never supplies those missing inputs.

## Implemented contract and validation scope

BarrierRequest supplies explicit distances in native bps, side, valuation reference,
version, exact original input and H. The immutable intent validates source and
Settings pointer identity, native reference, finite positive distances, causal
clocks and checked original-origin+H arithmetic. Long stops and Short targets
must be below10000bps to avoid nonpositive implied valuation prices. This is a
price-domain condition, not a chosen Risk budget or price conversion. Other
finite positive distances remain proposals, not executable commitments.

Deadline describes the intended outcome window; expiry bounds CURRENT USE of
that reference. Reusing or assembling later cannot renew either. Loss of source
validity, changed generation/watermark/Settings, clock reversal or expired lease
rejects the intent without pretending a timeout outcome was observed.

The payoff report exposes only independently named missing path, executable-
payoff and complete-cost gates. An accepted endpoint range remains TerminalRangeOnly;
unadmitted range status stays diagnostic. No public Ready state, probability,
conditional timeout value, net utility, path-model scaffold or order conversion
exists. Constructor inputs exclude terminal values from barrier construction,
but cannot prove that an external caller did not choose its supplied distances
from quantiles. That external selection needs separate policy/provenance review.

Technical TDD uses actual accepted synthetic input/estimator fixture APIs read-only,
exact identity/source/time/capacity regressions and the finite witness above.
A bounded new-contract-only cohort measures ownership and cost, not forecasting
performance. Future path/payoff model and economic validation remain separate
from this technical acceptance, empirical6.5 admission and7/8 execution/Risk.

[Public contract](../contracts/payoff-authority.md),
[implementation scope](../contracts/manifests/payoff-authority.md).
