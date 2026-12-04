# Native baseline input and estimator contracts

Implemented2026-12-03 for6.1.1–6.1.3. This is an additive PURE consumer boundary
above the accepted foundation. No collection, existing formula, Settings schema,
source lifecycle, service worker, TUI or socket changes. No estimator algorithm,
fit, calibration, study or live forecast is implemented by this slice.

## One input view, exact Settings and native values

AnalysisInputView contains optional immutable native ContextSnapshot,
EvidenceSnapshot and existing BookAnalysisSnapshot publications. Each internal
publication retains the SAME complete applied Settings Arc; equality of settings
values or revision/hash alone does not establish internal authority.

ContextPublication/EvidencePublication supply the owner-issued identity that
legacy native snapshots do not fully contain. SourceStamp binds instrument,
route, source-specific generation/sequence, publication revision and distinct
event/receive/calculation/publication clocks. AnalysisReadContext supplies current
source-local watermarks, actual read time and the outer lane's remaining bytes.

Legacy missing generation/previous-pair provenance is MissingProvenance, never
the current socket epoch copied onto retained history. window_generation is an
owner-certified statement about the retained window; None means unknown/mixed.
Current generation alone cannot certify an old rolling window. Actual6.3 outer
binding remains future work; these pure types do not expose a new live feed.

The six slots and their ONLY supported namespace/formula meanings are fixed:

| Slot | Native read | Unit | Measurement scope |
|---|---|---|---|
| x1 | fast.spread_bps | bps | Latest valid represented two-sided book |
| x2 | fast.depth_imbalance | Ratio[-1,1] | Latest represented quote-depth region |
| x3 | fast.realized_volatility_bps | bps | Native fast return-square-sum proxy |
| x4 | slow.realized_volatility_bps | bps | Distinct native slow proxy |
| x5 | executed_flow/buy_sell_imbalance,executed-flow-v1 | Ratio[-1,1] | Retained event-time window |
| x6 | liquidity/multi_level_ofi_quote,liquidity-dynamics-v1 | signed quote | LATEST accepted book pair, not event-exact OFI or a rolling sum |

Context field definitions are bound to the native context-policy-v1 contract,
not a newly calculated indicator. The schema accepts only these exact field
orders, namespaces, definitions, units and meanings. It rejects a different
observation metric, version, unit, population or clock scope without conversion.
The closed schema IDs are baseline-b0-v1/baseline-b1-v1/baseline-c1-v1.

NativeMetricScope.window_us is the measurement window: ZERO for point and
latest-pair readings. quality_window_us separately preserves their native coverage
lookback. BookRegion describes actual retained side counts/endpoints; it is not
a display depth setting. The latest pair retains its predecessor sequence and
full parent lineage. No rolling integration, rescaling, annualization or new
window is performed. Existing book-family selection is reused separately; these
families never become extra B0/B1/C1 scalars automatically.

## Admission and required inputs

admit_analysis_inputs returns six independent slots with a native value or a
specific reason. It retains the SAME input Arc, source stamp Arcs and native
publication Arcs. Invalid optional context must not suppress valid independent
flow; missing C1-only input does not erase valid B1 inputs. Measured zero remains
Some(0); missing/warming/stale/source-limited/lost data stays None with its reason.

Validate actual versions, whole Settings identity, clocks, watermark ordering,
generations, actual region, source quality, warm-up/coverage and declared window.
A previous liquidity stamp must also have nonzero identity and causal clocks;
its historical receive time is NOT forced into the current source freshness TTL.
A rejected context is not a valid skew reference. Native source quality is never
upgraded or replaced by a consumer-generated health percentage.

select_baseline_features consumes that report and a current AnalysisReadContext.
It rechecks exact Settings, source watermarks and age before returning a frozen
vector. B1 requires x1–x4; C1 requires x1–x6. B0 consumes no scalar predictor but
still requires a valid book/midpoint reference. No automatic per-origin model
fallback/selection is performed. The combined earliest-to-latest receive span
of ALL required sources must fit max_cross_source_skew_us; two pairwise-valid
joins are not sufficient. Missing slots are never imputed or dropped silently.

## Model and result identity

ModelManifest defines model/feature versions, instrument/venue/market type,
operation horizon, earlier fit/calibration cutoffs and optional study disposition.
It contains no parameters, preprocessing, training implementation or selectable
model setting. Those belong to6.1.4 and the separate6.0c study gate.

EstimatorPort implementations retain the full Settings Arc and consume an
Arc<NativeFeatureVector>. AnalysisSnapshot.inputs retains the EXACT consumed
vector/reference for later explanation and reproducibility. Output validation
takes the ORIGINAL estimator request Arc and compares its identity with the
attached input Arc before validating schema, Settings, fields/values, native
source references and causal
clocks; changing a consumed field or losing input authority rejects the result.
The outer worker must still compare completed jobs against its latest source
watermarks before publication; pure validation does not make old work current.

Available output needs a matching ACCEPTED admission and finite, ordered
q10<=q50<=q90 at exactly H. ANY estimate-bearing state, including Advisory,
requires that admission; renaming a forecast Advisory cannot bypass the gate.
Advisory without a terminal estimate can describe NotAdmitted evidence.
Disabled/warming/stale/unavailable outputs contain no numerical forecast.
The center need not equal q50. Terminal quantiles are not path extrema,
target-before-stop probabilities, fee-adjusted profit or an order instruction.

## Boundedness, testing and continuation

No I/O, locks, threads, timers, queues or archive are introduced. Only six scalar
slots, three current source roles and <=64 metric entries per native family are
traversed. Requested retention counts ALL native families (even unselected),
String/Vec capacities, full unique Settings allocations, source/book leases and
32KiB selection/scratch reserve. Refuse a bundle above the caller's remaining
bytes, capped by the existing TOTAL8MiB analysis budget. This is not another
8MiB pool per module or a claim about process RSS. Consumers retain one bounded
active lease and release it after use.

New contract/admission proofs use artificial time; a native-owner conformance
fixture supplies certified one-epoch history and actual two-level region with
existing ContextAggregator/ExecutedFlowCalculator/LiquidityDynamicsCalculator.
It validates selection semantics, not Binance connectivity or statistical skill.
Existing base/book tests remain source-bound evidence and are not rerun.
The subsequent 6.1.4 replaceable B0/B1/C1 implementations are now complete;
see [estimator and artifact contract](baseline-estimators.md). Next is 6.1.5
descriptive thesis. Later runtime/TUI sections extend the existing lane/cache/
ANALYSIS1 channel. Statistical 6.0c remains unapproved.
