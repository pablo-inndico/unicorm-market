# Metric interfaces between the data foundation and analysis

Date: 2026-12-03. Current status: native-interface inventory, book contracts/five
calculators, baseline contracts/selection, descriptive service/TUI composition and
bounded evaluation/comparison are implemented through6.5.3. Predictive6.2.2 is
still unadmitted; the real6.5.2 attempt is INCONCLUSIVE. The
[phase review](../audits/roadmap-6-review.md) distinguishes installed descriptions,
pure research/consumer contracts and missing empirical evidence. Observation IDs
and native evidence formulas are unchanged; Settings book policy is schema10.
Existing single owners remain authoritative. This is not one service per metric:
consumers reuse the current immutable publications through a well-defined boundary.

## 1. Identity, meaning and access

A stable metric interface includes its namespace, native ID/name, formula version,
unit, input population/instrument/region, clock/window, owner, validity and missing
behavior. Matching field names alone are not compatibility.

| Existing publication | Native interface to preserve |
| --- | --- |
| Observation | MetricIdentity(metric,formula,unit,positive window_us), MetricSnapshot(identity,optional value,observed_at_us,availability,limitations), parent Settings-versioned ObservationSnapshot and actual selected-input/source-specific qualification |
| Six-family evidence | EvidenceSnapshot schema/measurement/evidence-set/revision/clocks/Settings, family definition/quality/authority, EvidenceMetric(name,optional value,unit) |
| Fast/slow context | ContextFeatures window/readiness/book validity/coverage/cadence and optional measured fields within the full ContextSnapshot identity |
| Book/provider facts | Existing typed normal/RPI and observation sections; these are facts, not automatically derived metrics or predictions |

Names in this document identify native fields; no new machine/wire codes are
allocated. Keep namespaces distinct: obs/4 is a Ratio, while the legacy evidence
open_interest_change_bps is bps. Related concepts are not interchangeable values.
A shared FormulaId does not merge global accounts, top accounts and top positions.

The planned consumer interface selects a declared metric from an already
published immutable snapshot/lease at an explicit as_of. It returns its native
reading plus supplied identity/quality or an explicit absent/unsupported reason.
It performs no I/O, blocking, book reconstruction or formula recalculation and
does not parse TUI wire. It does not mutate source owners or wait for future data.
Executable book/native-baseline and model-estimator contracts are in
analysis-contracts. The initial native provider supplies the actual selected
owner bindings; a universal observation/evidence selection API remains deferred.

## 2. Required contract for EVERY reading

| Property | Required promise / origin |
| --- | --- |
| Identity/version | Namespace, native metric ID/name, formula/definition, schema and measurement versions. Unknown or incompatible combinations are rejected |
| Value/unit/domain | Optional finite scalar and closed canonical unit, sign/range and denominator behavior. No inferred units, ad-hoc strings or local conversion to fit a consumer |
| Scope | Actual instrument/pair, provider/family, side/population and ranks/region. Preserve the real source identity; unsupported scope does not become another source |
| Window/clock | Distinguish point, selected sample pair, provider period, latest book-pair difference and rolling window; include actual represented interval and declared time basis |
| Causal identity | Actual selected source generations/sequences, event/sample and receive clocks, publication and assessment times. No selected value arrived after as_of; independent source sequences/generation counters need not match |
| Settings | Parent revision/fingerprint matches the same complete applied Settings Arc retained by every settings-aware internal participant. Identity is not a reduced replacement configuration |
| Quality | Native readiness/availability, coverage, freshness, continuity, loss, selected-input authority and limitations. A numeric Some does not establish authority or predictive admission |
| Capability | Distinguish applicable/supported, optional/disabled, unsupported and transient source/access failure using supplied metadata. Future non-applicability metadata needs compatible explicit evolution; no enum is claimed added now |
| Numerics | Existing accumulation, rounding, overflow, zero and legacy-version semantics. Changing those is a versioned change, not a harmless rename/refactor |

These properties form a logical view across current native publications, not a
claim that every scalar already contains all metadata directly. 6.0 must map
each required field to its actual published location. If lineage/granularity is
missing, keep that input CONDITIONAL and propose only a narrow compatible port;
do not fabricate provenance or expand all base types for uniformity.

Consumers declare required versus optional inputs, accepted versions/units,
population and alignment. Missing required input suppresses only its dependent
output. Optional absence is named and cannot silently change a fitted model's
feature schema. No None-to-zero, missing-to-neutral, authority upgrade or fallback
source substitution. A measured zero is valid only under the formula's actual-input
rules. Partial public observations remain partial even with perfect local sequence.
Neither source readiness, research admission nor filter uncertainty is a trading
probability. No metric authorizes orders or bypasses Risk.

## 3. All 11 observation metric interfaces

Native IDs/formulas are fixed by the [formula catalog](../theory/observation-formula-catalog.md).
All rows inherit the common contract; the selected source/window references are
part of each interface, not optional documentation.

| ID / output | Inputs and one owner | Formula/unit | Failure/limitation and minimal oracle |
| --- | --- | --- | --- |
| 1 RpiExecutedShare / ShareV2 | Same valid q/nq aggregate contributions and receive window; RPI executed reducer | Rounded retained represented RPI sum / rounded represented total sum; Ratio fraction | q=10/nq=8 -> 0.2. Missing nq is unknown, not zero. Total 0 gives no share. Affected loss/order/capacity eviction suppresses qualification; old V1 remains readable |
| 2 SpotPerpetualBasis / BasisV1 | Causal positive fresh Spot/perpetual selected prices within identity/skew; reference reducer | (perpetual−spot)/spot ×10000; bps | 101/100 -> 100 bps. Zero/stale/missing/skewed or future-selected inputs invalidate; no cross-venue consensus |
| 3 MarkIndexPremium / PremiumV1 | Positive mark/index from SAME accepted envelope; reference reducer | (mark−index)/index ×10000; bps | 101/100 -> 100 bps. Missing index cannot be replaced by another envelope |
| 4 OpenInterestChange / ChangeV1 | Two comparable consecutive CURRENT OI samples; OI reducer | (new−old)/old; signed Ratio≥−1 | 100→110 -> 0.1, not 1000. Zero predecessor/gap/generation mismatch/overflow invalidates. History is not a predecessor; relative change makes no absolute-unit claim |
| 5 LiquidationIntensity / IntensityV1, side-qualified | Received cumulative z×average ap separately BUY/SELL; liquidation reducer | Observed side notional / positive shared retained receive-span seconds across BOTH sides; quote/s | Side 200 over 2 s -> 100/s. No side observations/zero span gives no side value. Repeated snapshots are not unique/total volume or a lower bound |
| 6 GlobalAccountRatioChange / RatioChangeV1 | Consecutive comparable GLOBAL account periods/revisions; global series | (new reported ratio−old)/old; signed Ratio≥−1 | Ratio 2→3 -> 0.5. Zero predecessor/gap invalidates; same-period confirmation is not a new zero-change observation |
| 7 TopTraderAccountRatioChange / RatioChangeV1 | Consecutive comparable TOP ACCOUNT periods and qualified access; top-account series | Same expression; signed Ratio≥−1 | Separate population despite shared formula. Missing/rejected access affects only this series; global data cannot substitute |
| 8 TopTraderPositionRatioChange / RatioChangeV1 | Consecutive comparable TOP POSITION periods and qualified access; top-position series | Same expression; signed Ratio≥−1 | Position fractions are not account counts. Same timestamps cannot merge 6/7/8; source/access and revisions remain explicit |
| 9 RpiExecutedQuantity / QuantityV2 | Same valid q/nq receive window as 1; RPI executed reducer | Exact represented nonnegative(q−nq) accumulation, rounded once; base | q=10/nq=8 -> 2. Valid zero contributions differ from missing nq, invalid identity or affected loss |
| 10 ProviderBasisReconciliation / ReconciliationV1 | Closed provider 5m period + frozen matching causal V2 checkpoint; reference period owner | Boundary V2 basis_bps−provider basis_rate×10000; bps | V2=15/provider=.001 -> 5 bps. Wrong/unclosed period, missing checkpoint/skew or outside retention gives unavailable, not equality; only three closed checkpoints retained |
| 11 OpenInterestMarkedQuoteAmount / MarkedV1 | Current OI + compatible causal positive mark; OI reducer | OI×mark; quote compatibility value | OI 2/mark 100 -> 200 numerically. Keep ProviderUnitNotExplicit: this is not established true monetary exposure. Missing/stale/incompatible mark invalidates; not historical reported value |

RPI current formula codes 10/11 preserve fixed represented-value accumulation and
rounding/division order, not exact decimal/rational arithmetic. The window is
(t−W,t] under its declared receive clock. No universal O(1) expiry-work claim.
Changes 6–8 may exceed 1 or equal −1 with valid current 0; they are not probabilities.
Provider basis remains a separate provider fact, never silently obs/2 or obs/10.

## 4. All 30 six-family evidence scalars

Identity is the actual family/name, definition version and unit. Family quality
and publication identity always accompany the selection. Preserve current numeric
meaning even when a raw value exists in a Warming/Partial publication.
The [existing public field inventory](market-evidence-inventory.md) remains the
native envelope/field reference; this document defines its analytical-use boundary.

### 4.1 Executed flow — six

Owner: ExecutedFlowCalculator, executed-flow-v1. Accepted ordered price/quantity/
aggressor aggregates; retained event-time window. No trades means unavailable;
staleness suppresses values. Rate denominator is first-to-last retained event
span, floored to 1 us by the existing compatibility formula. A high one-event rate
is not qualified activity without warm-up/coverage. This differs from obs/1 and obs/9's
receive-time window; do not silently substitute either clock.

| Name | Formula/meaning | Unit/domain | Small oracle |
| --- | --- | --- | --- |
| `signed_quote_notional` | Σbuy(price×qty)−Σsell(price×qty) | signed quote | Buy 80/sell 50 -> +30 |
| `buy_sell_imbalance` | (buy−sell)/total; observed total 0 retains existing 0 | Ratio[-1,1] | 80/50 -> 30/130; no observations is not zero |
| `event_intensity` | Retained aggregate count / declared floored event span | events/s≥0 | Four aggregates/2 s -> 2/s, not individual-fill count |
| `volume_intensity` | Total quote / same span | quote/s≥0 | 130/2 s -> 65/s |
| `size_concentration` | Largest aggregate quote / total; observed total 0 -> existing 0 | Ratio[0,1] | 40/100 -> 0.4 |
| `side_persistence` | (buy aggregate count−sell aggregate count)/count | Ratio[-1,1] | Three buys/one sell -> 0.5; not volume imbalance |

### 4.2 Liquidity dynamics — eight

Owner: LiquidityDynamicsCalculator and exact side-change helper. Inputs are two
consecutive exact normal-book states, declared grid/region and owner quality.
Amounts are the LATEST accepted pair difference, NOT a rolling fast-window sum.
The separate observation window qualifies coverage/warm-up. No two states, invalid
sequence, insufficient region or affected loss cannot become measured zero.

| Name | Formula/meaning | Unit/domain | Small oracle |
| --- | --- | --- | --- |
| `bid_depth_change_quote` | Price-weighted bid quantity difference in selected region | signed quote | Bid addition 30 -> +30 |
| `ask_depth_change_quote` | Equivalent ask difference | signed quote | Ask addition 10 -> +10 |
| `multi_level_ofi_quote` | Bid change−ask change | signed quote | +30−(+10)=+20; not event-exact OFI or vector MLOFI |
| `depth_addition_quote` | Positive bid+ask additions in this pair | quote≥0 | 30+10=40 |
| `depth_reduction_quote` | Absolute bid+ask reductions in this pair | quote≥0 | 20+5=25 |
| `depletion_quote` | Existing best-rank reduction definition, both sides | quote≥0 | Best reductions 4+3=7 |
| `replenishment_quote` | Existing best-rank additions, both sides | quote≥0 | Best additions 4+3=7 |
| `cause_uncertainty` | 1 if reductions exist, otherwise 0 | Ratio indicator | A reduction gives 1, not cancellation/execution identity or probability |

Preserve the exact helper's region/price-level matching, not a consumer's new rank
interpretation. Exact event OFI and price-band analysis need their own input and
versioned formula; coalesced snapshots cannot supply missing transitions.

### 4.3 Derivatives context — five

Owner: existing derivatives evidence calculator; retain its selected inputs and
quality. Newer observation metrics never silently overwrite this namespace.

| Name | Formula/meaning | Unit | Required condition/oracle |
| --- | --- | --- | --- |
| `mark_index_divergence_bps` | (mark−index)/index ×10000 on its own selected inputs | bps | Positive fresh inputs;101/100 -> 100. Not an invented alias to obs/3 |
| `funding_rate_bps` | Reported funding ratio×10000 | bps | .001 -> 10; not funding cap, cashflow or forecast |
| `open_interest_base` | Latest current provider OI compatibility scalar | base compatibility label | Preserve provider-unit limitation, freshness/rate state; do not assert true base/quote exposure |
| `open_interest_change_bps` | (new−old)/old ×10000 | bps | Comparable samples/positive predecessor;100→110 ->1000bps, NOT obs/4's0.1 Ratio |
| `open_interest_observed_cadence_us` | Actual accepted OI sample interval | us | Two measured sample times; not configured cadence or full event coverage |

### 4.4 Forced flow — three

Owner: existing forced-flow window of received public snapshots. Preserve its
clock/quantity selection and partiality. These are amounts/counts, not obs/5's rate.

| Name | Formula/meaning | Unit | Required condition/oracle |
| --- | --- | --- | --- |
| `observed_buy_liquidation_quote` | Sum accepted observed buy price×filled quantity | quote | Products 20+30 -> 50 observed quote; not unique/total/minimum market volume |
| `observed_sell_liquidation_quote` | Equivalent observed sell sum | quote | Side remains distinct; absent source cannot be measured sell zero |
| `observed_snapshot_count` | Retained received snapshots | snapshots | Counts observations, not unique orders, fills or a complete liquidation tape |

### 4.5 Spot/perpetual confirmation — four

Owner: existing cross-market evidence calculator. Require fresh, causally available
sources and declared skew. Single-venue scope remains; timestamp lead is not a
proved price-discovery lead.

| Name | Formula/meaning | Unit | Oracle |
| --- | --- | --- | --- |
| `divergence_bps` | (perpetual−spot)/spot ×10000 | bps | 101/100 -> 100; missing/zero denominator invalidates |
| `join_skew_us` | abs(perpetual_event_us−spot_event_us) | us | 200/150 -> 50; compare supplied skew policy |
| `latest_common_time_us` | min(selected event times) | Unix us | 200/150 -> 150; does not prove both had arrived by 150 |
| `lead_lag_us` | perpetual_event_us−spot_event_us | signed us | 150−200 -> −50; no saturating to zero or causal-price claim |

Local receive-time causality remains required in addition to the common event time.

### 4.6 Volatility/activity — four

Owner: existing context/evidence publication; never recalculate for analysis/TUI.

| Name | Meaning | Unit | Oracle/limit |
| --- | --- | --- | --- |
| `fast_realized_volatility_bps` | sqrt(Σretained midpoint return_bps²) | bps≥0 | Returns 3,4 -> 5; no annualization/directional forecast |
| `fast_depth_imbalance` | Published fast context depth imbalance | Ratio[-1,1] | Preserve last selected context point, not a new window average |
| `fast_observations` | Accepted fast cadence points | events/count | Not expected capacity or WebSocket messages |
| `slow_observations` | Accepted slow cadence points | events/count | Distinct context, not another trading strategy |

## 5. Context, provider facts and technical metrics

For BOTH fast and slow context, preserve its own window/policy, readiness,
coverage and source identity with every selected field:

| Context field | Meaning/unit | Missing/limited behavior |
| --- | --- | --- |
| `mid_price` | With usable sides: (bid+ask)/2; quote/base | Existing owner may retain a supplied reference fallback; that is not proof of a usable two-sided book. No consumer substitution |
| `microprice` | (ask×bid_qty+bid×ask_qty)/(bid_qty+ask_qty); quote/base | Existing zero-quantity/missing-side fallback is midpoint/reference. Preserve book validity; not a fitted future-price estimator |
| `spread_bps` | (ask−bid)/mid ×10000; bps | Existing missing-side fallback can be 0. Do not promote it into an observed zero spread; admission requires usable sides |
| `depth_imbalance` | (bid quote depth−ask quote depth)/total in declared region; Ratio | Native nonpositive-total fallback is 0, not proof of a balanced usable book. Preserve quality/region; L20 display does not define analytical depth |
| `realized_volatility_bps` | sqrt(Σreturn_bps²), return_bps=(mid−previous_mid)/previous_mid×10000; bps | Native absent/invalid predecessor contributes 0. Preserve coverage/readiness; no extrapolation or claim that missing history was flat |

Raw book levels/trades, mark/index/funding, basis/ratios and funding policy are
provider facts under the [data dictionary](observation-data-dictionary.md).
funding_interval_hours is a named provider-hours fact, not an internal Settings
duration. Historical OI is dataset-only. Normal/RPI have separate sequences;
RPI-inclusive is not an RPI-only overlay.

| Quality/technical interface | Fixed meaning; never market alpha |
| --- | --- |
| Context coverage | Actual/expected/missing counts, span, temporal/sample/rank coverage, latest age, valid_book and ready; counts alone are not time coverage |
| Latency distributions | Separate source/canonical/evidence/recorder/new-analysis stages; current/count/capacity/p50/p95/p99/max/readiness. NO_SAMPLES/WARMING are not measured zero |
| Queue pressure | Capacity/depth/high-water/drops/coalescing and exact local loss; saturation is not market pressure |
| Access/capability | Enabled/supported/applicable/access/source failure as actually supplied; absence of metadata is not proof of health |
| Capture/replay | Live readiness, recording loss and historical completeness stay separate. Recording OFF is not market-data loss; a partial tail is not a full session |

Use correct clocks and explicit skew/invalid ordering. Consumers cannot recompute
percentiles, market features or quality authority to render an output.

## 6. Five planned book-analysis families

These are additions in the replaceable analysis layer, not aliases to any of
the 11 observation IDs or 30 existing evidence scalars. Native collectors and
owners remain unchanged. The [book module plan](order-book-analysis-plan.md)
defines full formulas, Settings/coverage, clock/region identity, oracles and TDD.

| Family / proposed owner | Proposed readings and canonical units | Essential validity distinction |
| --- | --- | --- |
| 6.B1 profile | Marginal/cumulative side depth; quote, bps edges and price reference | Supported empty region is measured 0; uncovered distance is not |
| 6.B2 imbalance | Marginal/cumulative band imbalance; Ratio [-1,1] | Both sides complete, positive total; empty/empty is unavailable |
| 6.B3 structure | Largest level price/quote/share, interior gap bps/endpoints/tick count | Aggregate visible level, not individual order; no gap inferred beyond coverage |
| 6.B4 persistence | Same-absolute-price sampled occupancy proxy Ratio, qualifying sample span and temporal coverage | Distinct source/generation/price identity; sample gaps are unknown, not continuity or actual continuous occupancy |
| 6.B5 recovery | Matched-price additions/reductions/net quote, recovery Ratio and time bracket/status | Fixed absolute region and frozen episode baseline; sampled net activity is not cause/execution identity |

Each reading retains single semantic owner, complete shared Settings identity,
formula/schema/measurement version, region/anchor identity, as-of/input references
and availability/limitations. The initial book types/calculators are implemented; this table alone does not
claim their runtime/TUI attachment or a predictive schema is implemented.
TUI and later predictors select already computed fields from the same optional
immutable publication. Model inputs require their own accepted named schema;
adding these descriptive families does not change B0/B1/C1 or authorize prediction.

## 7. Conformance and replacement gate

6.0 maps every required definition/property to an actual native publication and
records gaps; 6.1.1 freezes only the needed consumer contract. This inventory is
not proof of an implemented universal runtime API or new predictive admission.

For each definition, require a bounded case set under the
[finite TDD plan](roadmap-6-analysis-plan.md): known value/unit, measured zero versus
absence/zero denominator, clock/window/warm-up boundaries, stale/generation/loss,
selected-input provenance, legacy/new version, numerical overflow and isolated
dependency failure. Reuse valid source-bound proofs. No build/network/repeated
suite is authorized by this document.

A future adapter producing equivalent supported normalized facts must produce
equivalent applicable readings under the same formula/policy, preserving actual
provider provenance. A missing capability suppresses only dependent assessments;
incompatible units/meaning need explicit normalization or version migration.
Keep the current adapter for rollback. No silent population merge, formula/unit/
clock reinterpretation or upper-algorithm rewrite can hide incompatibility.
Predictive validity is still market/instrument/horizon-specific.

Velocity/acceleration/third derivatives and exact event OFI remain deferred;
the five book families above are now planned Roadmap6 slices. New model
features still require registration before code: distinct definition/unit,
input scope, clock/sampling/order, causal window, numerical/readiness/noise/lag
behavior, owner and validation. No ad-hoc unit string or metric ID is allocated.
