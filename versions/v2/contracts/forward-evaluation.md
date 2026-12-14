# Compact temporal forward evaluation — 6.5.1

This is a pure, separate research consumer above existing native admission. It
does not alter the active service, cache, TUI, inputs, formulas or Settings. It
does not collect data, fit a model, admit a predictor or activate trading. The
separately approved6.0c/6.5.2 empirical study remains a later gate.

```mermaid
flowchart LR
  A[Existing native publications / same full Settings] --> Q[Existing admission]
  Q --> O[Freeze compact origin / role / optional supplied forecast]
  T[Explicit artificial clock / later qualified references] --> E[Freeze endpoint by original H]
  O --> E
  E --> M[Mature label or explicit exclusion]
  M --> S[Research-only proper scores / borrowed stage-labelled rows]
  P[Earlier prepared artifact / original Settings] --> O
```

## Interface and owners

`analysis_contracts::ForwardEvaluationPlan` schema1 contains the SAME complete
Settings Arc, three immutable half-open windows, maximum rows and total evaluator
memory remainder. These research execution limits are not reduced runtime
Settings or new editable settings. `market_analysis::ForwardEvaluator::new`
validates ordering and budgets before reserving fixed row capacity.

| Method | Contract |
| --- | --- |
| settings / plan | Borrow original complete Settings / immutable chronology and limits |
| observe(input, current_context) | Qualify actual native context at explicit current time using existing admission; retain compact scalars/clocks only |
| advance(now_us) | Advance the established artificial clock and mature eligible rows; no sleep or wall-clock read |
| register_origin(optional_forecast) | Register latest reference actually observed at current clock, once per origin; freeze role, H deadline and supplied quantiles |
| pin_model(prepared, now_us) | Retain one already prepared artifact, after calibration and before any test registration, checking original Settings, validity and fit/calibration ranges |
| label(id, phase) | Borrow only a matured label of that exact role; no future read-clock parameter exists |
| rows / model / route / clock | Borrow audit state, original model, pinned source route and established clock; no mutable handles |
| requested_bytes | Conservative resident requested ownership including fixed capacity, full Settings, model lease and reserve; not RSS |

All time/duration values are canonical microseconds; prices remain quote/base;
returns and score magnitudes are bps. No unit conversion or base metric
recalculation is introduced. Read-only compact rows are research outputs, never
NativeFeatureVector/AnalysisSnapshot or model-admission input. Future fitting
consumers must use role-checked mature labels and preserve the frozen chronology;
this module does not validate a future fitting implementation.

## Three different times and an irreversible endpoint

Origin time is the explicit evaluator clock when a qualified reference is
registered. H comes from `settings.candidate().operation_horizon_us`, not fast or
slow lookback. Deadline is checked original origin+H. Registration requires a
reference observed at that same clock; a tick cannot freshen an old reference.
Duplicate origin replacement and reversed clock are rejected.

Each compact reference preserves native event, receive, calculation, publication
and actual evaluator-observation clocks independently. Native local receive time
is the declared endpoint sample time; the evaluator-observation clock determines
whether it was actually available to this consumer. At maturity choose the last
qualified reference observed by deadline, with receive/publication no later than
deadline. Endpoint age is deadline minus native receive time, bounded by the
existing Settings-derived decision cadence. Reobserving a duplicate publication
does not renew its receive time or age. The origin reference is a legitimate
candidate only if it still meets this endpoint-age bound; otherwise no zero
return is fabricated.

At `now > deadline`, finalize from the PREVIOUS sealed candidate before handling
new observations or errors. At `now == deadline`, a qualifying observation may
update the candidate before finalization. Calling advance at the deadline closes
it; a subsequent observation at that same clock cannot reopen the row. A sample
first observed late cannot repair a row through old embedded timestamps. Maturity
delays do not increase age, renew H or change the frozen role/forecast.

Existing admission validates schema, complete Settings, context identity, clocks,
native book/midpoint/region and source authority. Evaluation additionally requires
the EXACT current context watermark and nondecreasing native identity/clocks.
A newer context publication may retain the same book sequence and original
price/event/receive clocks while calculation/publication revision advances.
The same publication revision cannot be reused for different native content.
Observed invalidity, route change, changed generation, stale/incompatible/future
reference explicitly censor pending rows, clear the current reference and return
the reason. No invalid-reference fallback is allowed. A later valid recovery can
serve new origins; completed/excluded rows remain immutable. A rejected observe
still advances the supplied current clock and can censor active intervals; a
reversed-clock rejection changes nothing. Source route stays pinned for the plan.

These labels describe qualified observed endpoints, not a complete path or every
exchange event. Coalesced sequence jumps do not invent event continuity. This
consumer cannot detect an unreported upstream gap; it relies on existing owner
validity/generation and observed invalidation. No first-passage inference or
interpolation across known loss is made.

## Chronology, purge and frozen model

Fit, calibration and test windows are nonempty, ordered and disjoint, with gaps
allowed. Origin uniquely determines role. Require the WHOLE label interval inside
its role: origin>=start and origin+H<end. Touching/crossing the exclusive end is
recorded as BoundaryOverlap. In test, touching/overlapping a previously retained
eligible test interval is HeldOutOverlap. Purge is a conservative project rule,
not a claim that nonoverlapping returns are statistically independent.

Fit/calibration rows cannot carry test quantiles. Before any test row, pin one
existing PreparedBaseline with the SAME full Settings. Its declared fit and
calibration start/cutoff ranges must lie inside the corresponding plan windows;
calibration must have ended, and existing artifact validity checks also apply.
The artifact/manifest/content digest stay available through the original Arc.
Repinning or selecting a model after inspecting test rows is rejected. Test
quantiles require this model to be valid at their ORIGINAL origin and must be
finite/ordered. Forecasts are caller-supplied research predictions: this module
scores them but does not prove they were computed from the declared artifact or
fit data. The future study producer must establish that provenance. It neither
updates residuals nor manufactures admission to bypass the online estimator gate.

## Outcomes, absence and resource limits

The [theory](../theory/forward-evaluation.md) fixes return, pinball, central80%
coverage/width/interval-score formulas. No forecast means no score, not zero
loss. A numerical score overflow leaves a valid realized label intact with
`score_reason=NonFinite`. Invalid outcome arithmetic produces an exclusion.
No score implies economic utility, confidence, acceptance, Risk or entry.

At most4096 compact rows and16MiB TOTAL research ownership, including full
Settings, retained prepared artifact, fixed row capacity, bounded route,
64KiB reserve and transient admission/native leases. Shared model Settings may
be conservatively counted twice. Admission retains its existing caller/8MiB
limit as well; evaluation cannot relax it. All output access is borrowed and
no native input/deep book/turn history is retained. Capacity stops registration
without eviction; observations/ticks still mature existing rows. All pending-row
work is bounded by4096, with no I/O, locks, threads, queues, callback or port call.
The evaluator is not invoked on the canonical path or automatically wired to the
runtime. Existing collection/supervision/backpressure proofs remain applicable.

[Exact scope](manifests/forward-evaluation.md),
[acceptance](../audits/forward-evaluation.md).
