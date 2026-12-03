# Roadmap 6: five order-book analysis modules

Date: 2026-12-03. Status: 6.B0..6.B7 IMPLEMENTED,24/24 book tasks. Five kernels,
Settings V10, optional service/TUI attachment and predictor selection exist.
Implementation authorization does not authorize fitting, a capture campaign or orders.
Canonical order: [roadmap](../../../openspec/project/roadmap.md).
Baseline prediction: [layer plan, section 2A](roadmap-6-analysis-plan.md).
Common identity/quality: [metric interfaces](analysis-metric-interfaces.md).

## Implementation frontier (2026-12-03)

Operator authorized implementation. 6.0/6.0b and 6.B0..6.B5 are implemented:
Settings schema10, immutable input admission, five isolated calculators and a
pure cached BookAnalyzer/BookAnalysisSnapshot. Existing native observation/evidence
and market-data owners are unchanged. New production files remain below300 lines.
The Settings policy's Rust path is `candidate.book_analysis`; it is part of the
same complete shared object, not another configuration DTO.

6.B6/6.B7 are CLOSED: one optional worker/cache, one ANALYSIS1 envelope on the
existing socket, panel6/SettingsF10, bounded lag/memory/failure evidence, and one
same-Arc predictor selection contract. All five outputs remain descriptive.
Broader baseline/model tasks and statistical6.0c remain OPEN/unapproved.
Attachment: analysis-channel.md, book-predictor-extension.md and
../audits/roadmap-6-book-attachment.md. Initial kernel evidence is preserved in
../audits/roadmap-6-book-kernel.md; unchanged proofs were reused without rerun.

## 1. Delivery order and protected foundation

Execute one slice at a time:
6.0 input audit -> 6.1.1/6.1.2 contracts/admission -> 6.B0 Settings and input
contract -> 6.B1 profile -> 6.B2 imbalance -> 6.B3 concentrations/gaps ->
6.B4 persistence -> 6.B5 depletion/recovery -> 6.B6 publication/TUI ->
6.B7 predictive interface -> baseline/evaluation work under 6.0b/6.0c.
Finish a slice's RED/GREEN, one affected compatibility ring and compact evidence
before starting the next. A missing deep-data seam is resolved only through its
narrow manifest; independent contract/formula work can continue without waiting
for Binance. Do not repeat accepted base tests or remove gates to advance.

These modules belong in the proposed replaceable `market-analysis` layer:
`book/profile`, `book/imbalance`, `book/structure`, `book/persistence` and
`book/recovery`; contracts remain in `analysis-contracts`. Files are small,
independently testable and versioned. No base crate imports this implementation.
They consume existing immutable normal-book publications, never rebuild a book,
subscribe to a second feed or mutate Market/Context/Evidence owners. RPI remains
a separate source and is not subtracted or merged here.

The read-only input must carry complete actual represented levels, price/quantity
grid, midpoint reference, source identity/generation/sequence, receive/publication
clocks, validity, per-side supported price range and truncation/coverage limits.
Use deepest source-backed coverage, currently bounded by L1000 per side; display
L5/L20 does not define this input. L1000 is not an entire exchange order book or
a guarantee of coverage out to any chosen bps distance. 6.0 must locate an actual
bounded immutable view or document the exact missing port. Private mutable state
and the TUI ladder are not analytical APIs.

At each scheduled turn use one admitted frame and one shared profile, with
read-only access to the previous admitted frame only where necessary. Compute
derived values once and publish a cached versioned `BookAnalysisSnapshot` for
analysis/TUI consumers. Prediction selects fields from this result; it does not
recalculate them. No canonical thread waits for calculation or rendering.

## 2. Complete shared Settings and time/resource policy

Every settings-aware module retains the SAME `SharedSettingsSnapshot` Arc.
Cloning an Arc handle is allowed; copying/reducing its settings is not. Nested
policy fields are read directly from that full object. A result carries the
same revision/fingerprint plus its formula/policy/input identities. Tests assert
`Arc::ptr_eq`, not only equal field values. Settings remain editable only CLOSED;
Apply pins the new complete snapshot for all modules before new-session work.
Identical candidates reuse the existing saved revision; late old jobs are discarded.

6.B0 implements these additive fields at candidate.book_analysis in the existing
complete Settings object;
names/defaults are reviewable project proposals, not literature constants:

| Proposed `analysis.book` field | Canonical value/default | Validation |
| --- | --- | --- |
| `enabled` | false | Existing source capture/settings remain unaffected |
| `band_edges_bps` | [5,10,25,50,100] | 1..8 finite positive strictly increasing edges; no duplicates |
| `sample_cadence_us` | 100000 | Positive; checked ceiling(fast_window_us/cadence)+1 <=4096; no unit conversion accessor |
| `concentration_min_share` | 0.25 Ratio | Finite in (0,1]; a descriptive threshold, not spoof/support authority |
| `persistence_min_coverage_bps` | 9000 | Within [1,10000]; full configured fast window required for Ready |
| `depletion_trigger_fraction` | 0.20 Ratio | Finite in (0,1]; previous comparable depth must be positive |
| `recovery_fraction` | 0.90 Ratio | Finite in (0,1]; fraction of the frozen observed depletion restored |

Lookback is the existing derived fast window, not another operation horizon.
Maximum accepted sample separation is checked 2*sample_cadence_us; it uses
canonical microseconds. Cadence omission/coalescing and source sequence loss
are different facts. Sampling cannot prove unobserved changes did not happen.
Never replay a duplicated input revision as a new sample or extrapolate beyond
freshness. Unknown intervals reset affected continuous runs/episodes and remain
unknown in temporal coverage until aged out. Model input completeness is separate.

Fixed safety ceilings: 8 bands, 16 price anchors, 4096 compact temporal records,
two deep input leases and 512 scalar reading slots including metadata-only
unavailable slots. Retained leases/stacks/all five modules count inside the
existing proposed 8MiB TOTAL analysis ownership, not 8MiB each. Compact temporal
records store aggregates/bitsets, not thousands of historical L1000 books.
An incompatible requested policy is rejected before Apply; a runtime budget
failure degrades this analytical section without truncating the canonical book.

One optional pending job, one running job and one result cache remain the whole
analysis lane. The pending book slot stores a revision/wakeup marker, not a
third deep lease; dispatch acquires and validates the actual latest input.
Results retain compact values/lineage, not another historical book. Previous
and current deep leases share the stated two-lease cap, including during
replacement/cancellation. Bounded level traversal is O(N+B), N<=2000 represented levels,
B<=8; profile/structure share the traversal. Matched-price temporal comparison
may perform one additional bounded merge of the two leased frames. No claim of
constant work or zero allocation is made. Whole analysis p95<5000us,
p99<10000us/deadline20000us remains a proposed measured gate. Do not relax it
or shrink source depth to make tests pass. Inference still selects <=16 scalars;
the richer bounded descriptive publication is not 512 model predictors.

Settings migration needs a narrow manifest: legacy decode/default OFF, compatible
version/hash/persistence, unchanged no-op Apply, old-reader behavior, CLOSED/OPEN
commands and pointer identity. Never rewrite existing rows or silently migrate
saved snapshots to enable this policy. Schema10 now implements these fields; the legacy records remain unchanged.

## 3. Five module contracts and bounded TDD

All definitions inherit scope, actual source clocks/lineage, quality and missing
rules. Every new metric needs a reviewed formula/measurement version; do not
allocate existing observation IDs or relabel legacy quote OFI. Proposed field
names below are conceptual contract names, not executable/wire IDs.

### 6.B1 `profile`: depth by distance

For a positive qualified midpoint M and same-frame levels (p,q), distance is
d_bid=10000*(M-p)/M and d_ask=10000*(p-M)/M, in bps. Marginal band k is
(b[k-1],b[k]], with b[0]=0. Sum p*q once per side/band to obtain
`band_depth_quote`; prefix sums give `cumulative_depth_quote`. Reject invalid
or crossed input rather than force negative distances into a band. Use existing
grid-aware represented arithmetic/checked accumulation, publishing canonical
quote once; no intermediate consumer conversions or copied rounding algorithm.

Per-band completeness is explicit on each side. A supported interval with no
levels is measured depth 0. An interval extending beyond certified support is
unavailable/partial, not 0; a supported near band can survive missing far coverage.
Output includes M, edges, per-side region/coverage, values and exact formula ID.

Hypothesis: distance-resolved liquidity may describe conditions hidden by one
whole-book total. Acceptance/TDD: M=10000, bids (9995,2)/(9990,3) produce
first-band 19990 quote, second-band 29970 and cumulative 49960 with edges 5/10;
exact edge assigned once, empty versus uncovered, asymmetric coverage, invalid
grid/nonfinite/overflow, visual L5 versus L20 equivalence and no source mutation.

### 6.B2 `imbalance`: compare sides within each band

Reuse 6.B1; do not rescan levels. `band_imbalance`=(D_bid-D_ask)/(D_bid+D_ask)
and the separate `cumulative_imbalance` uses cumulative depths, Ratio [-1,1].
Both sides must fully cover the requested region and total must be positive.
Two measured empty sides give EMPTY_REGION/None, not neutral 0. One genuinely
empty side with positive opposite depth can produce -1/+1. Bands stay separate;
their agreement is not a probability or independent-vote count.

Hypothesis: nearby and farther liquidity can disagree. Acceptance/TDD: 300/100
gives +0.5, 100/300 gives -0.5, 0/100 gives -1, 0/0 gives None; missing far
side cannot contaminate valid near output; marginal/cumulative values cannot
substitute for each other or legacy context imbalance.

### 6.B3 `structure`: concentrations and interior gaps

Within each complete side/band report the largest represented price-level quote
amount and price, and `largest_level_share`=max(p*q)/band_depth_quote. Positive
total is required. Equal maxima select the nearest-to-mid price deterministically.
No concentration exists in a measured empty band; its share/price are absent.
This is concentration of visible aggregate quantity, not an individual order.

From adjacent occupied price levels strictly inside a certified band, report the
largest `interior_gap_bps`=10000*abs(p2-p1)/M, its endpoint prices and missing
tick count=abs(price_tick2-price_tick1)-1. Use deterministic nearest-to-mid ties.
Spacing includes the minimum tick; a positive spacing alone is not an empty
hole unless missing tick count is positive. Fewer than two levels gives
None/NO_INTERIOR_PAIR, not measured gap 0. No gap is
inferred beyond represented support or across an unavailable band boundary.

Hypothesis: a uniform total can conceal isolated concentrations or sparse regions.
Acceptance/TDD: quote amounts 80/20 give share 0.8; equal maxima use the declared
tie rule; prices 9998/9996 at tick 1 and M=10000 give gap 2 bps/one empty tick;
one level, truncation, band edge and invalid tick arithmetic remain distinct.
No field is named guaranteed support/resistance, hidden liquidity or spoofing.

### 6.B4 `persistence`: sampled price-level persistence

Track at most 16 candidate anchors selected by 6.B3 (one largest level per
side/band) whose share meets the configured threshold. Anchor identity is
instrument/source/generation/side/ABSOLUTE price tick, never moving rank.
On later frames evaluate quantity at that SAME price using a complete containing
band; absence at a certified price is observed absence. Moving the midpoint,
changing band membership or replacing the largest level cannot transfer age.
Missing coverage makes the anchor unknown, not disappeared. Capacity limits
must be named; do not silently replace an active anchor and retain its age.

For adjacent admitted samples separated by <=max separation, count an interval
as endpoint-supported occupied time only if the same candidate meets the
threshold at BOTH endpoints. `sampled_occupancy_proxy` is that interval total /
qualified observed interval time over the fast lookback; publish temporal
coverage separately. This is a sampling proxy, NOT measured continuous-time
occupancy or a lower bound on it. `sampled_run_span_us` is the span of consecutive
qualifying samples, reset on observed absence or unknown interval. It does not
establish continuous order survival between samples or participant/order identity.

Hypothesis: repeated visible concentrations differ from a single snapshot.
Acceptance/TDD: states true,true,true,false on equally spaced samples give
occupancy 2/3 and a qualifying run span of two intervals; sparse warm-up stays
WARMING; changing rank at same price preserves eligible identity, a new price
does not; missed cadence, loss, settings/generation change and expiry never
manufacture persistence. Omitted intervals cannot improve coverage.

### 6.B5 `recovery`: observed depletion and replenishment

Anchor absolute price bands to the first qualified frame of a source/policy
epoch and retain that anchor while coverage qualifies; never re-center them
silently each sample. For consecutive frames compare the UNION of price ticks
within each SAME fixed region. An absent price means quantity 0 only where
both frames certify complete coverage. Let delta_q=q_new-q_old:
`observed_addition_quote`=sum(p*max(delta_q,0));
`observed_reduction_quote`=sum(p*max(-delta_q,0)); net=addition-reduction.
Positive sample elapsed_us, two input identities and interval are supplied.
These are sampled net changes per price, not all intrainterval order activity.
No new per-second unit/rate is needed initially. They are distinct from legacy
latest-pair rank-region liquidity metrics and from a moving-band depth change.

With positive comparable regional depth D_before, start at most one episode per
region when (D_before-D_drop)/D_before reaches the configured depletion trigger.
Freeze D_before, D_drop, trigger time and absolute region. Subsequent progress
is (D_now-D_drop)/(D_before-D_drop), Ratio, without clamping or changing the
denominator after deeper depletion. Mark recovered at the first qualified sample
reaching recovery_fraction, recording the bracket from previous sample to this
sample. This is the sampling bracket of first OBSERVED recovery, not an exact
event time or bound on true first-passage time. End an unresolved episode after the
fast lookback as CENSORED, not proof it will never recover. Invalid source,
coverage loss, reanchor or settings change terminates the episode as unknown.

Hypothesis: observed depth withdrawal/rebuilding adds temporal liquidity context.
Acceptance/TDD: matched-price +30/-10 quote yields additions 30/reductions 10/
net +20; unchanged absolute levels with a shifted midpoint produce no artificial
flow; D_before=100,D_drop=60,D_now=80 gives progress 0.5 and D_now=96 reaches
0.9. Zero predecessor, further drop, over-recovery, missing frame, region shift,
timeout and loss have explicit outcomes. Recovery can result from cancellations,
new orders and execution together; cause/absorption is not identified here.

## 4. Publication, prediction and final exits

6.B6 publishes one optional versioned section: source/Settings/policy identity,
as-of/age, regions and completeness, five module statuses/reasons, calculated
fields and sampling limitations. TUI renders aligned bid/ask band columns,
imbalance bars where values exist, concentration price/share, persistence span/
coverage and recovery status/progress. Unknown is labeled, never a zero-length
healthy bar. Narrow/wide layouts and missing section preserve existing readers,
Settings/session/Ctrl+P. The TUI never computes a sum, ratio, percentile or label.

6.B7 defines a predictor-facing immutable feature selection port from this same
publication: formula/feature-set version, named fields/units, regions/window,
required/optional inputs, quality, as-of and Settings/model identity. B0/B1/C1's
six-input experiment is unchanged; these descriptive metrics are not silently
added to it. Each later experiment may add ONE preregistered book family to a
frozen comparator, selecting <=2 new scalars and <=16 total inference scalars.
Profiles/imbalance precede concentration, persistence and recovery hypotheses;
study families sequentially with a fixed total trial/time/memory budget first.

Before each comparison freeze horizon, input population/bands, transformations,
fit/calibration/test chronology, sample/exclusion counts, regularization and
pinball/coverage/width gates. Report matched-origin ablation as diagnostics.
Any candidate chosen after viewing outcomes needs fresh later holdout; reuse of
the same test data to validate sequential winners is forbidden. Do not sum five
positive indicators into confidence, select the best band on the holdout, or
impute absent book data. Reject/INCONCLUSIVE leaves descriptive outputs usable
and the predictor's accepted schema unchanged. Offline fitting and bounded
compact evaluation only; raw recording stays OFF by default.

Each slice requires RED -> minimal GREEN -> one affected contract ring. Planned
formula/clock cases <=32/module and <=5s native group; fixtures/artificial clocks,
no network/horizon sleeps. Use one final new-lane failure/lag/memory proof under
the layer plan's finite budgets, not a full base campaign for each module.
Use unchanged accepted base evidence; classify first failures before retries.
Seal compact results and remove owned build/test artifacts after acceptance.
Predictive study is a separate bounded approval, never part of repeated unit TDD.

Exit: all five semantic calculators, full-Arc Settings consistency, immutable
cached publication/reader compatibility, bounded resource/failure isolation,
TUI visibility and predictive interface proof. Forecast skill is a separate exit;
no order, Risk, position sizing or TP/SL authority is created by this change.

## 5. Theory provenance and limits

- Xu, Gould, Howison, [Multi-Level Order-Flow Imbalance](https://arxiv.org/abs/1907.06230):
  six Nasdaq stocks, contemporaneous relationships at multiple ranks. Motivation
  for testing depth structure; not the formula for our static distance bands or
  evidence that our sampled net changes predict ten-minute BTC returns.
- Gould, Bonart, [Queue Imbalance as a One-Tick-Ahead Price Predictor](https://arxiv.org/abs/1512.03492):
  next mid-price movement in ten Nasdaq stocks. Motivation for imbalance studies;
  no transferred horizon, threshold, probability or profitability claim.
- Large, [Measuring the Resiliency of an Electronic Limit Order Book](https://users.iems.northwestern.edu/~armbruster/2007msande444/large-06.pdf):
  LSE event-intensity replenishment model. Motivation for a temporal liquidity
  question; our descriptive sampled episode is NOT that Hawkes model or its result.
- Xu et al., [Limit-order book resiliency after effective market orders](https://arxiv.org/abs/1602.00731):
  spread/depth/intensity response in Chinese stocks. Motivation for measuring
  recovery; its empirical event timing does not set our thresholds or cadences.

Concentration share, interior-gap summary and sampled occupancy above are explicit
PROJECT DEFINITIONS of observable geometry/persistence. No cited paper or fund is
claimed to validate these exact formulas as alpha. Their usefulness is a hypothesis
requiring later incremental testing; no private institutional strategy is asserted.

## 6. Historical planning validation record (before implementation)

2026-12-03: strict OpenSpec validation passes. Static reconciliation verifies
26 local links across the touched planning documents, unique/nonempty
requirements, all 24 ordered 6.B implementation tasks unchecked, five completed
documentation tasks, six unchanged baseline predictors and pending 6.0b/6.0c.
Production/base/V1 source remains unchanged against tag v1.0.0. No product test,
build, live capture, fitting or predictive study was run; planned TDD cases are
not claimed as executed or passed. No independent review is claimed for this update.
