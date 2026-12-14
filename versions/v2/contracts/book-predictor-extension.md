# Book predictor boundary and prospective extensions

Status 2026-12-03: selection implemented; NO statistical study or model admission.
Dependencies: accepted five book calculators -> one runtime cache -> this read
contract. Analysis is replaceable above the data foundation. No base source,
canonical book, existing observation metric, Risk or execution is replaced.

## Implemented interface

`AnalysisPublicationPort::book(BookReadContext)` returns the SAME cached
`Arc<BookAnalysisSnapshot>`. The runtime LaneCache implements it. TUI projection
and future predictors use this authority; neither recalculates a book metric.
The complete applied Settings Arc must match by pointer, not merely by hash.
Each child preserves source route/instrument/generation/sequence, checksum,
publication and event/receive/assessment clocks. Future clocks, changed source,
invalid book, stale input or mixed child identity reject the publication.

`select_book_features` validates schema/formula1, an explicit feature-set version,
operation horizon, declared maximum age, closed canonical units and one family
with 1–2 distinct fields. A selection retains its publication Arc and exact field,
side, region, window, unit and missing reason. Imbalance requires the explicit
Both side; one-sided features reject Both. Distance bands use CURRENT midpoint;
persistence uses absolute tick price and sampled fast-window coverage; recovery
uses its FROZEN anchor midpoint/sequence and episode trigger. The fixed reference
is exported from the existing calculator, not reconstructed from current prices.
Concentration is aggregate price-level share, never an individual-order identity.

Required absent/unready/censored readings reject selection. Optional slots keep
`None` plus a reason; they never become zero or gain readiness. `NO_EPISODE` differs
from a sampled zero recovery. Persistence is a sampling proxy, not continuous
order lifetime. A completed late result cannot publish or revive as a duplicate;
known causal samples can remain for the next on-time source revision. A source
loss/cadence gap still invalidates its dependent temporal state.

Consumers retain at most one active lease and release it after bounded inference.
Do not accumulate these Arcs in a recorder/model queue. The 8MiB lane budget
includes the complete Settings allocation once, cached/working results, canonical
array leases, temporal capacity and explicit stack/wire/scratch reserves. Output
budget failure releases the owner before considering an elapsed-time failure.
This is accounting of requested owned storage, not process RSS or allocator proof.

## Frozen extension order — no automatic input expansion

Comparator B0/B1/C1 keeps its SIX existing inputs: spread, latest depth imbalance,
fast/slow realized-volatility proxies, executed buy/sell imbalance and latest-pair
quote-liquidity change. These are not silently swapped for book-band fields.
Freeze the selected comparator artifact/manifest BEFORE an extension trial.
Side-pairs below count as TWO scalars; no additional preprocessing-selected inputs.

| Order / feature-set version | Prospective hypothesis | Exact additional fields | Missing policy |
|---|---|---|---|
| 1 / book-profile-v1 | Near-touch available liquidity changes conditional return dispersion beyond the comparator | Bid and Ask marginal quote depth in (0,5]bps, current midpoint | Both required; unsupported region rejects origin |
| 2 / book-imbalance-v1 | Pressure differs between near-touch and farther occupied bands | Imbalance in (0,5] and (5,10]bps; side-independent reading | Both required; zero denominator rejects origin |
| 3 / book-structure-v1 | Same-side concentration adds information beyond aggregate imbalance | Bid and Ask largest aggregate level share in (0,5]bps | Both required; empty/unsupported rejects origin |
| 4 / book-persistence-v1 | Sustained sampled liquidity differs from brief displayed liquidity | Bid and Ask occupancy at the largest occupied price in (0,5]bps selected causally at each origin; fast window | Both required and ready; absolute price/coverage retained |
| 5 / book-recovery-v1 | Liquidity replenishment after observed depletion adds information beyond static depth | Bid and Ask recovery progress in fixed (0,5]bps anchor regions; sampled episode | Both optional; no episode/censored remains missing, not zero |

These are falsifiable hypotheses, not demonstrated institutional alpha. Existing
formula/source documentation remains order-book-analysis-plan.md. Interior gaps
remain descriptive in this first structure trial; the selector supports GapBps
for a separately approved future trial. No derivative/extra feature fishing.

Each family is tested ONE AT A TIME against the SAME frozen comparator, never
against a chain of outcome-selected winners. First trials use 6+2=8 scalars.
A later separately approved combination must freeze all fields and enforce <=16
TOTAL scalars (including baseline inputs and missingness indicators) in its model
manifest before fitting. No model assembler exists yet; selection alone cannot
enforce the total across multiple future requests. This constraint belongs to
that later model-manifest acceptance gate, not a claim of implemented inference.

## Separate finite study gate (6.0c remains unchecked)

Before ANY capture, fitting or outcome-based selection, obtain explicit approval
of one named family and freeze: symbol/route/Settings hash; exact band/anchor rules;
H and future-return endpoint; feature/model versions; training/calibration/holdout
chronology; purge/embargo >=H; actual start/end UTC; maximum origins; maximum wall
time; memory/owned disk limits; at most ONE comparator-vs-family trial; maximum
fits and hyperparameter list; random seeds; acceptable missing/coverage thresholds;
primary paired pinball-loss effect and interval calibration/coverage tolerances;
and a minimum economically relevant effect after fees. No numeric budget is an
implicit authorization: the values must be set and approved for the actual study.

Freeze comparator and extension manifests before revealing holdout outcomes.
Diagnostics compare BOTH on exactly the same eligible origins; also report all
rejected/missing origins and endpoint availability so selection cannot conceal
coverage loss. Recovery's optional missing values require an explicit model missing
policy; they do not authorize zero imputation or dropping unhelpful outcomes.
No manual proxy labels or TUI-selected examples count as holdout evidence.

ACCEPTED: preregistered data coverage, paired effect and calibration gates pass
within the frozen budget. REJECTED: sufficient eligible evidence fails a primary
gate or violates causality/manifest invariants. INCONCLUSIVE: insufficient coverage,
external-source interruption or budget exhaustion prevents the declared decision.
No automatic retry/extension, new seed, relaxed threshold or enlarged time window.
An outcome-selected candidate must use a FRESH LATER untouched holdout for its
next admission study; the old holdout is no longer unseen. Retain compact manifests,
aggregate scores and rejection counts; raw archival/session restoration is not a
prerequisite. Statistical acceptance never bypasses later Risk/Shadow gates.
