# Roadmap 6: replaceable analysis layer and bounded TDD plan

Date: 2026-12-02; implementation authorized 2026-12-03. Current status2026-12-04:
book slice24/24 and technical implementation through6.5.3 are closed. Service/TUI
descriptions are attached;6.6 independent review is closed after narrow fixes.
Predictive6.2.2 remains OPEN because the actual bounded6.5.2 study is INCONCLUSIVE,
with no real fit or
comparison. Whole Phase6 is not complete.
Research: [evidence and candidate report](../research/roadmap-6-analysis-research.md).
Metric-by-metric contract: [analysis input interfaces](analysis-metric-interfaces.md).
Frozen product baseline: tag `v1.0.0` / commit `44fa177a`.
The operator authorized the code/TDD slices and the frozen6.0c/6.5.2 bounded
available-cohort attempt. That attempt is closed; it does not authorize another
capture/fitting campaign. Neither this plan nor technical acceptance admits a
predictor or completes Roadmap6.

## Implementation update (2026-12-03)

Book contracts/Settings, five calculators and their runtime/TUI/predictor port
are complete (24/24).6.1.1–6.1.3 now provide versioned native input/model/result
contracts, causal native admission and exact six-slot B0/B1/C1 selection. Reuse
all accepted formula owners and the SAME complete Settings Arc. No source,
collector, base, worker or operator rewrite occurred. Exact contract/metadata
limits: baseline-input-selection.md. 6.1.4 baselines/artifact boundary are now implemented (baseline-estimators.md).
6.1.5 descriptive thesis is complete (descriptive-thesis.md). 6.2.1 horizon
opportunity contract/unavailable path is complete (horizon-opportunity.md).
6.3.1 deterministic explanation,6.3.2 existing-lane composition and6.3.3 TUI
attachment are complete.6.4 defines payoff and future Economics/Risk handoff
contracts, not active consumer engines.6.5.1/6.5.2 implement pure bounded forward
evaluation/comparison; the real attempt supplied0eligible rows and no numerical
results.6.5.3 qualifies the actual new joins with source-bound reuse.
Current production remains descriptive, with a numeric-free NOT_ADMITTED range.
The [6.6 review](../audits/roadmap-6-review.md) records the current review matrix,
limitations, sealed deferrals and next empirical gate. This current status
supersedes older planning-only/approval/next-slice statements below; formula,
scope and admission requirements remain unchanged.

## 1. Corrected 6.0 and ownership rule

6.0 is a read-only extension-seam audit against the completed foundation. It is
not a task to replace locks, migrate owners, move modules or redesign queues.
Reuse the already accepted nonblocking behavior and proofs. Record an actual
missing input or seam with its exact effect and a narrow compatible proposal.
If replacing the kernel is genuinely necessary, stop that slice and open a
separate replacement decision; do not conceal it within analysis work.

Future source organization (names proposed; no directories/crates created now):

| Location | Owns | Must not own |
| --- | --- | --- |
| `versions/v2/crates/analysis-contracts/` | Versioned input/output, model/admission identity, reason vocabulary and read-only ports | Adapters, model implementation, I/O or runtime state mutation |
| `versions/v2/crates/market-analysis/` | Small pure analysis modules implementing those ports | Binance connections, book reconstruction, Settings persistence, shared runtime mutation, TUI or order submission |
| `versions/v2/crates/runtime-service/src/analysis_pipeline/` | Optional bounded scheduling, selection of existing snapshots, cancellation and publication | Reimplementation of a source, formula already owned upstream or another canonical state |
| Existing console | Rendering a versioned optional analytical publication and its reasons | Calculation, calibration, feature generation, target or confidence inference |

Base crates never import `market-analysis` or its concrete implementation.
Contracts can refer to existing canonical base types; dependency direction is
analysis -> contracts/base, not base -> analysis. Only the outer runtime service
composition selects an implementation behind the port. Replacing it preserves
the publication contract. Disable/unplug leaves base behavior unchanged.
Future compile capability `roadmap-6-analysis` is default OFF and requires the
existing observation capability. Feature wiring is not authorization to activate
a predictor. Dependencies and workspace edits are future scoped tasks.

```mermaid
flowchart LR
  subgraph BASE[Existing v1.0.0 data foundation - preserved]
    B[Binance acquisition and canonical L1000]
    C[Existing context / evidence / observation owners]
    B --> C
  end
  C --> P[Immutable typed publications and complete Settings Arc]
  P --> A[Optional analysis input admission]
  subgraph ANALYSIS[Replaceable analysis layer]
    A --> F[Select existing features]
    F --> T[Descriptive thesis]
    F --> O[Validated opportunity estimator or unavailable]
    T --> S[Versioned AnalysisSnapshot]
    O --> S
  end
  S --> U[Existing TUI - observer only]
  S -. future .-> R[Roadmap7 Risk / Roadmap8 economics and Shadow]
```

The arrow into analysis is a bounded optional handoff. No base actor waits for
analysis, storage, fitting, diagnostics, GUI or a model reply. No upstream callback
lets a model alter evidence, authority or Settings.

## 2. Exact reuse and missing-input audit

| Existing boundary / documentation | Reused information | Audit obligation before implementation |
| --- | --- | --- |
| `runtime-core::EvidenceSnapshot`; [field inventory](market-evidence-inventory.md) | Six already calculated evidence families with quality/clocks/versions | Preserve the actual formula. Existing quote-depth change is not event-exact MLOFI. No same-feature recomputation for analysis or display |
| `runtime-core::ContextSnapshot` and `MarketStateSnapshot`; [context theory](../theory/context-windows.md) | Fast/slow context, operation policy, spread/imbalance/volatility/coverage | Select analytical fields only. Legacy candidate counters, fallback economics and weighted-mid labels are not validated predictive authority |
| `market-observation::ObservationSnapshot`; [publication contract](observation-publication-and-recording.md) | Provider facts, selected point-input quality, derived results and source-specific limits | Respect each section's availability, provenance and sampling. An operator appendix/wire string is not the analytical input API |
| Independent RPI runtime book publication | Separate book generation, coverage and continuity | Determine which typed immutable read port is actually accessible; private implementation state is not a promised external port |
| Full `SharedSettingsSnapshot` | Same complete applied Arc, canonical units, operation horizon and existing context/freshness policy | All internal settings-aware modules retain that same Arc; no reduced analysis Settings DTO or internal seconds conversion |
| Existing coordinator, bounded handoffs and cached projections | Acquisition/supervision priority, lag, detach/reattach and failure isolation | Reuse closed proofs when their source/meaning is unchanged; qualify only the new handoff and new work |

Analytical L1000 storage does not imply every public snapshot contains L1000.
The six-input baseline needs no new full-depth export. The five planned book
modules in section 2B do require a certified deep immutable view; 6.0 must audit
that seam and propose only a narrow bounded addition if absent. Event-exact OFI
still needs event continuity; a latest-only mailbox cannot recreate lost deltas.
A missing seam is CONDITIONAL, never permission for another book or collector.

An input bundle selects a declared `as_of_us`, retains component revisions,
source-route generations, event/receive/publish clocks, Settings identity and
formula versions. Every selected value was locally available by as_of and meets
its own quality/skew policy. Do not equate independent normal/RPI sequence IDs,
demand identical generation counters across distinct sources, or assume that
separate caches form an atomic snapshot. Missing required alignment means
unavailable; optional context may remain absent with an explicit reason.

## 2A. Closed baseline predictive experiment (operator clarification, 2026-12-03)

This section fixes the proposed first slice, not every mathematically possible
feature. It refines the existing B0/B1/C1 research proposal. Implementation and
the finite statistical study still need the operator decision in 6.0b/6.0c.
Only four groups and six scalar predictors enter the first experiment:

| Slot | Exact reused reading | Native meaning/unit | Model use |
| --- | --- | --- | --- |
| x1 | Fast `ContextFeatures.spread_bps` | Latest usable book spread; bps | B1 and C1 |
| x2 | Fast `ContextFeatures.depth_imbalance` | Latest represented quote-depth imbalance; Ratio | B1 and C1 |
| x3 | Fast `ContextFeatures.realized_volatility_bps` | Retained fast-window return square-sum proxy; bps | B1 and C1 |
| x4 | Slow `ContextFeatures.realized_volatility_bps` | Same native proxy over its distinct slow lookback; bps | B1 and C1 |
| x5 | Executed-flow `buy_sell_imbalance` | Retained buy/sell quote imbalance; Ratio | C1 only |
| x6 | Liquidity `multi_level_ofi_quote` | Latest accepted book-pair bid quote change minus ask quote change; signed quote | C1 only |

These are selections, not six new calculators. Preserve their existing owners,
units, represented regions, windows and distinct clocks. Do not annualize or
rescale x3/x4 to H, average x2 into a new window statistic, integrate x6 into a
rolling total, call it event-exact OFI, or convert units inside consumers. Model
coefficients carry the dimensions required by these native inputs. Predictor
definitions and any future model preprocessing require explicit artifact/schema
versioning; none is silently introduced here.

All predictors declared by each model are required for that model; missing x5
or x6 makes C1 unavailable. B1 can still be evaluated independently if its own
inputs qualify. Production model choice is pinned in advance; this is not an
automatic fallback or permission to choose the best model on each test outcome.
Midpoint, identity, clocks and quality are additional reference/qualification
inputs, not hidden seventh predictors. Shared Settings and a genuinely usable
book are mandatory. Both volatility lookbacks must qualify; long-context warm-up
is explicit rather than replaced with zero or fast-window data.

### New outputs owned by analysis

| Calculation | Exact proposed result | Meaning and authority |
| --- | --- | --- |
| Input admission | Per-input usable/missing/stale/incompatible reason plus actual source/Settings/clock references | Applies declared contract rules; no market-health percentage or source-quality upgrade |
| Descriptive thesis | A tuple of book-side sign, executed-flow sign, their agreement/conflict, native liquidity change and fast/slow volatility with quality | Describes current supplied evidence; ADVISORY, not LONG/SHORT instruction or calibrated confidence |
| Conditional center | B1: c=beta0+sum(beta_i*x_i), i=1..4. C1: the same form with i=1..6. Coefficients come from an earlier regularized fit outside the online lane | Return center in bps for exactly H; fit is not an online operation and the center is not automatically the median |
| Predictive quantiles | q_tau=c+Q_tau(e) for tau=0.10,0.50,0.90; e=y_H-c on a separate earlier calibration slice using the fixed fitted model | Median and central nominal 80% terminal-return interval; publish predictively only after horizon-specific admission |
| Explanation/invalidation | Exact contributing readings/model versions, missing/conflicting reasons and expiry | Invalidated by required-input failure, wrong Settings/model/horizon, stale result or lost source validity; no arbitrary confidence deduction |
| Evaluation | Pinball loss, interval coverage/width/score, matched-origin improvement and dependence-aware uncertainty | Measures predictive performance on later matured outcomes; separate from implementation correctness |

Descriptive agreement has an explicit finite definition. With valid x2/x5:
both positive means bid-heavy book with net buy flow; both negative means
ask-heavy book with net sell flow; opposite signs mean conflicting evidence;
either measured zero means no joint directional sign. Missing either produces
unavailable joint agreement, while independent valid sections remain visible.
This is a sign comparison, not a weighted score, probability or latent market
state. x6 stays a separate observation, not a second independent book vote.
Its sign alone cannot identify cancellation versus execution. Fast/slow book
imbalance can refer to the same latest point and must not count as two votes.
Slow volatility supplies wider context, not a structural directional thesis.
No new trend/regime classifier or hysteresis is included in this baseline.
Separate sampled price-level persistence is planned in section 2B.

B0 is the reference with c=0 and empirical calibration-return quantiles; no
predictor coefficients and no assumed 50% up probability. For all three models,
Q_tau is the ordered calibration residual at rank ceil(n*tau), with rank at
least 1. Empty/insufficient calibration makes quantiles unavailable, not zero.
Use one immutable artifact/schema per model/horizon with fit/calibration cutoffs;
no residual updates using the current evaluation cohort. Freeze fit sizes,
regularization strength and numerical implementation in 6.0c before data study.

### Exact outcome and scoring

The outcome is y_H(t)=10000*(M_H/M_t-1), in bps. H is the configured operation
horizon, not the fast/slow lookback. M_t is the qualified midpoint available at
the origin. For the endpoint use the latest qualified causal midpoint no later
than t+H, with age at most one already-defined context decision cadence. Record
the actual endpoint time/age. No future/late-arriving observation can be inserted
retroactively, and a missing, gapped, incompatible or over-age endpoint has no
label. 6.0 maps these clocks to actual publications; absent endpoint identity is
a conditional seam gap, not permission to synthesize a price. Labels mature
after H and never enter their own model input, fit or calibration.

For each frozen quantile, u=y-q_tau and pinball=u*(tau-1[u<0]). Average over
the declared three quantiles and matched eligible later origins. Coverage is
the observed fraction with q10<=y<=q90; width=q90-q10. The central-80% interval
score is width+10*(q10-y) when below, width+10*(y-q90) when above, otherwise
width. Report exclusions, abstentions, sample counts and block uncertainty with
these scores; no score alone establishes useful trading economics. Existing
proposed admission thresholds below remain unchanged and unproven.

An interval describes where the endpoint return may finish. It does not answer
how far price travels first, whether a target precedes a stop, the probability
of profit after fees, a funding cashflow or whether an order should be sent.
Those quantities are not calculated or fabricated by this first slice.

Bounded TDD oracles for this scope (planned, not executed): positive/positive,
negative/negative, opposite, measured-zero and missing sign cases; beta0=0,
beta1=2, beta2=3, x1=2, x2=0.5 and all other coefficients zero yielding a
5.5 bps center; ordered residuals 1..10 yielding q10/q50/
q90 offsets 1/5/9; a qualified midpoint 10000->10010 yielding approximately
10 bps; endpoint age exactly at/above tolerance; and interval [-5,5] with outcome
8 giving width 10 and interval score 40 bps. Pair these with stale, schema,
clock and generation failure cases under the existing per-module finite budgets.
Numerical comparisons use declared floating-point tolerances. These are formula
and contract proofs, never empirical evidence of forecast quality.

### Explicitly outside this first slice

Funding/OI/basis/account ratios/liquidations/RPI remain available under existing
contracts for observation, but none is an input to B0/B1/C1 or a directional
vote here. The five book modules below are descriptive additions to Roadmap6,
not extra predictors in B0/B1/C1. Slope models beyond those five, exact event
OFI/MLOFI, velocity/acceleration/third derivatives, stochastic microprice,
Hawkes/deep models and new feeds remain deferred. A later predictor inclusion
needs its own registered hypothesis and bounded incremental validation.

## 2B. Five book modules, delivered sequentially before prediction

Operator clarification 2026-12-03 brings all five into the Roadmap6 plan:

| Order | Module | Output | Prerequisite |
| --- | --- | --- | --- |
| 6.B0 | Full Settings/input/definition contract | Same complete Arc, canonical fields, certified deep view and finite manifest | 6.0 and independent contracts/admission |
| 6.B1 | `book/profile` | Marginal/cumulative quote depth by side and bps distance | 6.B0 |
| 6.B2 | `book/imbalance` | Marginal/cumulative imbalance per supported band | 6.B1 |
| 6.B3 | `book/structure` | Largest visible concentration and interior gaps | 6.B1/B2 accepted |
| 6.B4 | `book/persistence` | Sampled same-price occupancy/run span with temporal coverage | 6.B3 |
| 6.B5 | `book/recovery` | Matched-price additions/reductions and frozen-region recovery episodes | 6.B4 accepted; 6.B1 input/region contract |
| 6.B6 | Optional publication/operator view | One cached versioned result, aligned fields/reasons and failure isolation | All five calculators |
| 6.B7 | Predictor-facing feature selection | Versioned causal field/quality contract, separate future family trials | 6.B6; statistical work still needs 6.0c |

[Book module contracts and finite TDD](order-book-analysis-plan.md) define exact
formulas, units, completeness, numeric oracles, source limits, same-Arc proposed
Settings, resource caps, TUI and prospective integration. These modules are new
analysis-owned calculations, not duplication of existing evidence calculators.
Their five feature families are descriptive first. An extension to prediction
is a separate sequential registered study, never an automatic seventh input or
an expansion of the fixed B0/B1/C1 trial set. No production code is authorized
by this planning update.

## 3. Small modules and delivery sequence

### Future source replacement: preserve the contract, defer the adapter

Operator clarification 2026-12-03: equities, other instruments and alternative
providers are DEFERRED. First validate the current Binance base and the approved
analysis/decision-facing boundary. No provider selection, generic connector
framework, new feed, market migration or source-contract implementation is
authorized now. This future item is not an exit requirement for6.

The stable boundary is a versioned semantic contract, not just a matching type
name. It covers instrument identity, quote/base or contract units, grid/multiplier,
source-scoped sequence/generation, clocks, continuity, coverage, capabilities,
availability, Settings identity and failure behavior. The future lower layer
must implement that contract; analysis and later decision consumers must not
depend on a Binance payload, private collector state or provider-specific formula.

Changing a provider behind the contract must not require editing upper-layer
algorithms or moving them into ingestion. Normalize native units once at the
external adapter. Preserve actual provider identity. If a new market cannot
represent the existing semantics, refuse it or propose an explicit compatible
contract version/adapter; never silently relabel contracts as base quantity,
reinterpret clocks, or change field meanings while keeping their names.

Capability metadata distinguishes non-applicable facts from disabled, unsupported
or temporarily missing inputs. Funding/RPI must not become mandatory for a common
book/flow model; absent required input means unavailable, never fabricated zero.
Optional absence leaves independent supported analysis usable. A future calendar
or market-session condition is not a crypto24/7 assumption or an implicit outage.
These are future contract requirements, not newly implemented enums or Settings.

Future acceptance requires the same bounded conformance fixtures across adapters:
normalization/units, causal clocks, source gaps/recovery, quality/failure isolation,
applicable output equivalence, existing reader compatibility, full Settings and
upstream progress. Compare outputs on semantically equivalent inputs, preserving
the necessarily different provider provenance. Keep the current adapter as a
rollback path. A breaking schema requires an explicit version/migration decision.

Engineering compatibility does not transfer a fitted model's predictive validity.
Artifacts retain market/instrument/horizon/feature provenance and must be admitted
again for a different market before forecasts become active. Upper software stays
replaceable; signals and opportunities may correctly change or become unavailable.

```mermaid
flowchart LR
  B[Current Binance adapter] --> C[Stable normalized input contract]
  F[Future alternative adapter - deferred] -. later .-> C
  C --> A[Replaceable analysis layer]
  A --> D[Later Risk / decision consumers]
```

The dependency is on the contract. Adapting the lower layer must preserve its
meaning and observable behavior; the diagram does not authorize another adapter.

### Approved-slice implementation remains pending

No module is an indicator catalogue or a strategy registry. Production files
should remain below300 lines. New fields/readers are optional/versioned rather
than repeated edits across all foundational structures.

| Slice / module | Responsibility and output | Acceptance and first TDD proof |
| --- | --- | --- |
| A `analysis-contracts` | `AnalysisInputView`, `AnalysisSnapshot`, input references, horizon and model/feature IDs; states DISABLED/WARMING/ADVISORY/AVAILABLE/STALE/UNAVAILABLE | Tests reject unknown schema, nonfinite ranges, reversed quantiles, missing unit/provenance and an active output without admission identity. Old consumers remain valid with the entire appendix absent |
| B `input_admission` | Decide which supplied facts are causally usable; produce explicit per-input reason codes | Future receive time, mismatched Settings, stale generation or failed continuity must be rejected. Missing optional context does not erase an independent valid input. No market calculation is duplicated |
| C `feature_selection` | Read the four reused first-experiment groups; preserve formulas/units and feature-set version | A deliberately stale metric remains absent even if its number is finite; wrong units/version cannot enter. Upstream snapshots remain byte/value equivalent. New calculations require a distinct registered feature hypothesis |
| D `baseline` | B0/B1 and the sole C1 research estimates behind a replaceable estimator port; bounded model artifact and causal residual calibration | Section 2A's known synthetic center/quantiles are reproduced; absent/expired/incompatible artifact gives unavailable. No inline training, made-up confidence, or one-bps target |
| E `thesis` | Section 2A's descriptive book/flow sign tuple, supporting/conflicting facts, volatility context and named invalidation conditions | Measured zero, conflict and absence remain distinct. Slow volatility is not a structural directional forecast; identical latest book points are not two votes. Output remains ADVISORY without numeric confidence |
| F `opportunity` | Horizon-specific return quantiles/ranges and expiry, only from an admitted estimator | Same next-tick model applied to H=10min is rejected; quantiles remain ordered; stale output or unavailable payoff never becomes active. No terminal-range-to-first-passage shortcut |
| G `explanation` | Stable reasons and references to exact supporting/conflicting inputs | Contradiction and unavailable reasons survive publication/round trip; agreement count is not probability. TUI receives precomputed domain fields |
| H `forward_evaluation` | Separate compact delayed-label/scoring harness with fixed chronology and bounded state | A label cannot enter input or fitting before maturity; overlap purge and fit/cal/test separation are checked using artificial clocks. Candidate rejection/inconclusive are legitimate outcomes |
| I `analysis_pipeline` | Optional latest-complete input selection, bounded job ownership, cancellation, model selection and output cache | Block/panic/timeout estimator and stop TUI/storage: upstream acquisition/maintenance still progresses; output becomes unavailable rather than blocking. Wrong-generation completed work is discarded |
| J operator view | TUI thesis, range, horizon, age, evidence and dominant reason; no price chart requirement | Snapshot fixtures for narrow/wide terminals, missing appendix, stale/conflict and disabled mode; one bounded manual usability review |

Dependency order after approval: A/B -> 6.B0 through 6.B7 sequentially, with
thin I/J composition for book publication -> C/D/E -> H -> admitted F/G/I/J.
The new book modules have their own pure semantic owners and a default-disabled
bounded lane; production prediction still waits for H admission. B0/B1/C1 stays
the first frozen benchmark; later book-family trials need separate preregistration.
No parallel framework or migration of working owners is required.

Module A must bind every selected metric to the per-metric interface registry:
native namespace/ID, formula/version/unit/domain, required sources, window/clock,
quality/limitations and failure behavior. The registry inventories all11 current
observation metrics,30 six-family evidence scalars, context fields and separate
quality interfaces. Required/optional model inputs are explicit. No type/name-only
equivalence, Ratio/bps alias, latest-pair/window-total substitution or universal
actor per metric is allowed. Missing metadata remains a recorded6.0 gap until
the narrow compatible read contract is approved; no base rewrite is inferred.

Model parameters are an immutable versioned artifact with input schema,
horizon, fitting cutoff, calibration cutoff, feature-set ID and admission report.
Selection is pinned at the closed-session boundary, with the full Settings Arc.
If the current Settings contract lacks a selector, a small compatible optional
addition requires its own approved manifest; a private mutable model selector is
not an acceptable substitute. No Settings field is added by this document.

## 4. Acceptance gates, separated by what they prove

1. **Planning gate:** research, input inventory, proposed module boundaries,
   explicit deferred calculations and this bounded plan are complete. The user
   explicitly chooses whether to implement and which slices. This gate is now
   prepared, not an approval inferred from silence.
2. **Technical gate:** pure semantic/TDD, compatibility and new-owner failure,
   lag/memory tests pass. This proves implementation behavior, not forecasting skill.
3. **Predictive gate:** the preregistered horizon-specific comparison in the
   research report passes on later observations. Until then, keep descriptive
   observations usable but forecasts unavailable/advisory as appropriate.
4. **Operational gate:** Risk7 and economics/execution8 later own eligibility,
   cost and actions. Analysis cannot create an order or calculate missing costs
   to make itself eligible. Positive direction with missing/poor net value remains
   WATCH/NO_TRADE in its future consumer.

The report proposes B0/B1/C1 only, at most six experiment inputs,500 nonoverlapping
held-out origins in three later blocks, >=1% pinball improvement over B1 with a
positive95% dependence-aware improvement interval, and75–85% coverage for an80%
interval plus width/interval score. These are reviewable initial project numbers,
not proof already obtained or universal thresholds from funds. Refusal or
inconclusive closes a finite evaluation without enabling the candidate.
Preregister ablations as diagnostics, not additional selectable challengers.
Selecting a reduced feature set from their results requires fresh later holdout
and a new registered experiment; its original test observations cannot validate
the selected variant. This preserves the B0/B1/C1-only initial trial limit.

Payoff authority is explicit: a forecast distribution at H does not give a target,
stop, time-to-hit, or joint TP/SL/timeout probability. Those need separately
justified path observations and a later economic contract. 6.4 documents the
boundary; it does not reimplement phase8 fees/slippage/impact or phase7 vetoes.

## 5. Proposed engineering budgets and finite TDD

Budgets below apply only after implementation approval and are measured, not
claimed as existing performance. Existing upstream budgets are not relaxed.

| Boundary | Initial ceiling / failure policy |
| --- | --- |
| Scheduling | One pending latest-complete bundle, one running job, one published result; explicit replacement/coalescing counts. No queue shared with canonical ingestion or consumption of its mandatory event lane |
| Input identity | Same complete Settings Arc for internal participants; source/revision/clock tuple attached to each result. Never upgrade source authority or mutate an upstream snapshot |
| Work | <=16 selected inference scalars (six in B0/B1/C1), one selected inference model per turn. Book descriptive output obeys its separate <=512 reading-slot cap inside the same total resource budget. Total analysis p95<5000us, p99<10000us, deadline20000us after dispatch. Overrun makes that output unavailable; scheduling age measured separately |
| Memory | New online ownership <=8MiB including held input leases, derived state, in-flight/result slots and worker stack. Shared references still count when they extend retention. If a selected publication does not fit, refuse the capability rather than truncate L1000 or change base budgets |
| Research rows | <=4096 compact records, <=16MiB total evaluator memory, zero raw market archive by default. Stop on capacity; no silent eviction of an active held-out cohort or infinite campaign |
| Disk / build | One owned target, <=1GiB, <=600s offline build. Logs/artifacts <=2MiB per slice, except a separately approved small research result export. Clean owned target/captures after sealing evidence |

TDD execution order per slice is RED -> minimal GREEN -> one affected contract
ring. Run only previously absent or invalidated tests. Reuse approved upstream
proofs by source identity. Formatting/OpenSpec checks are not test-suite passes.

| Proof class | Fixed scope and stop rule |
| --- | --- |
| Formula / admission / clock | <=32 explicit cases per module, <=5s native group. Local fixtures, artificial time, no Binance and no sleeps for operation horizons. A known future/corrupt/stale input is a meaningful RED before the fix |
| Estimator substitution | Two deterministic test estimators behind the same port. Replace/fail one without base mutation; no module can import Binance/TUI or order APIs |
| New handoff / failure isolation | <=3s observation, <=10s parent. Full/panicked/late estimator, blocked observer/storage and model swap rejection; assert base progress and exact local loss/replacement accounting |
| New analytical performance | <=20000 deterministic assessment inputs, <=20s parent. Measure p50/p95/p99/max, dispatch age, memory and replacements. Reference5E qualification is not rerun; compare only the exact new attachment's effect when necessary |
| Deterministic explanation / TUI | One fixed small snapshot set; one manual usability check <=10min. No full-screen simulator or long socket campaign just to test formatting |
| External source question | Existing real-source receipts are reused. A fresh live check requires a named missing question, <=25s observation/<=35s parent, at most one execution. DNS/TLS/HTTP/rate failure is source availability, not an internal-calculator test failure |
| Statistical evaluation | Separate preregistered duration/origin/memory budget approved before starting. No automatic campaign in CI. One fixed comparison and disposition; insufficient samples end INCONCLUSIVE rather than restarting capture or tuning until PASS |

On first failure: classify source access, test fixture, algorithm/contract or
resource defect; preserve a compact receipt and stop the affected execution.
Repetition needs changed source or a new diagnostic question. No unchanged
workspace loops, multi-day tests hidden as unit tests or renewed mandatory archive.

## 6. Scope manifest and deferrals

Every future slice must list exact new/existing paths, semantic owner, input/output
contracts, the new feature hypothesis if any, Settings/units handling, queue/memory/
latency budgets, replay implications, rollback and accepted proofs reused. This
document is a boundary proposal, not an unlimited path-change authorization.

The base source under tag1.0.0 is not moved into new crates. Normal/RPI reconstruction,
reconnection, existing evidence formulas, Settings/session authority, recording,
cache protocols and existing telemetry stay owned where they work. A confirmed
base defect gets a separate narrow corrective slice, not cleanup inside6.

Deferred: exact event OFI/MLOFI until its input gate; full stochastic microprice,
deep nets and event-intensity models; primary alpha from funding/OI/ratios or
partial liquidations; extra venues/options/news; training/model selection on the
hot path; new Risk/execution; full historical capture/old-session restoration.

The next action after this planning delivery is the operator's implementation
decision, not `openspec apply` or model fitting. Neither a checked research task
nor a planning-complete CLI status authorizes code automatically.

## 7. Planning validation record

2026-12-02: strict OpenSpec validation and local document-link checks pass.
Read-only independent review accepted the report/layer plan for operator review;
its ablation-selection finding was corrected with the fresh-holdout requirement.
The reviewer did not independently recheck linked publications. Base source and
HEAD remain byte-equivalent to tagv1.0.0. No production test, build, fitting or
live source execution was performed. 6.0 audit and6.0b operator decision remain
open; this record is not implementation or predictive acceptance.
