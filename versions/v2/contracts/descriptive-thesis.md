# Descriptive thesis contract — 6.1.5

This pure analytical consumer describes current supplied facts. It does not
collect data, change a source, fit a model, estimate a probability, or issue an
action. Its maximum authority is `AnalysisState::Advisory`. With no usable
reading it returns `Unavailable`. Joint agreement has its own independent state.

## Public interface and ownership

`market_analysis::describe_thesis(Arc<AnalysisInputView>, &AnalysisReadContext)`
returns `Result<DescriptiveThesis, InputReason>`. It reuses the accepted native
`admit_analysis_inputs` guard once, qualifies exact current owner watermarks and
retains the exact original request Arc. Construction and reuse share this same
qualification: superseded slots have `OutOfOrder`, no value/sign and retained
native provenance; independently current slots remain usable. A fresh partial
result therefore validates against the same context that constructed it.
All consumers retain the SAME complete `SharedSettingsSnapshot`; no reduced
configuration, conversion, new setting or private mutable state is introduced.

`analysis_contracts` owns the versioned `DescriptiveThesis`, `ThesisSign`,
`ThesisAgreement`, `ThesisEvidence`, `ThesisRelation` and `ThesisInvalidation`
types. Schema 1 and policy `descriptive-sign-v1` fix the mapping below. The
operation horizon comes directly from the complete Settings. It scopes the
assessment; it is not a prediction horizon claim for the descriptive signs.

```mermaid
flowchart LR
  Input[Existing native input / complete Settings Arc] --> Admit[Existing six-slot causal admission]
  Admit --> Signs[Book and executed-flow signs only]
  Admit --> Context[Native spread / liquidity pair / fast and slow volatility]
  Signs --> Thesis[Versioned ADVISORY tuple / support and conflict]
  Context --> Thesis
  Thesis --> Guard[Original request / time / current-source invalidation]
  Guard -. later 6.3 .-> Cache[Existing analysis worker / cache / ANALYSIS1 / TUI]
```

## Closed sign mapping

Let `b` be native latest represented quote-depth imbalance, and `f` native
retained executed buy/sell quote imbalance. Use sign(x) = positive for x > 0,
negative for x < 0, zero otherwise, ONLY after successful finite native admission.
Measured zero includes negative zero. Missing or rejected readings have no sign.

| Book sign | Flow sign | Joint description | Relation of the two readings |
| --- | --- | --- | --- |
| Positive | Positive | `BidHeavyWithBuys` | `Supporting` |
| Negative | Negative | `AskHeavyWithSells` | `Supporting` |
| Positive/negative | Opposite nonzero sign | `Conflict` | `Conflicting` |
| Either measured zero | Both usable | `NoJointDirection` | `NonDirectional` |
| Either absent/rejected | Any | `Unavailable` | Usable member `Independent`; rejected member `Unavailable` |

Support refers to agreement between these two observations, not support for an
order or a forecast. Both conflicting inputs remain visible; neither is removed
or assigned an invented confidence penalty. There is no weighted score or count
converted into a probability. One latest book point contributes only once.

Each of the six fixed `evidence` entries names its `BaselineMetric`, relation,
native `InputReason` and optional expiry. Its exact value, native contract/unit,
definition, source stamp, represented region/window and quality coverage remain
in `selection.metrics[metric as usize]`. The original native snapshots remain
reachable through `selection.input`. No presentation calculation is required.

Spread, latest-pair signed quote-liquidity change and fast/slow volatility are
`Context` when usable. Liquidity is not another directional vote, an event-exact
OFI claim or a cancellation/execution classifier. Slow volatility remains wider
context, never a structural directional trend. Fast deterioration changes only
the newly observed tuple; old snapshots and slow context are never mutated.
No hysteresis, regime classifier or alternate horizon is introduced.

Missing optional context cannot erase an independently usable joint sign.
Missing one joint member cannot be interpreted as zero or be silently replaced
with another source. Existing quality/clock/generation/coverage failures retain
their native reason. Missing legacy owner lineage remains `MissingProvenance`.

## Expiry and explicit invalidation

For each admitted reading, expiry is the minimum of assessment time plus the
Settings profile-expiry duration and source receive time plus the native owner
freshness allowance. Context uses `stale_after_us`; executed/liquidity use
`futures_freshness_us`. Rejected readings have no expiry. Common snapshot expiry
is the earliest usable-reading expiry, bounded by profile expiry. Exact equality
at expiry follows existing age semantics and remains valid; later is stale.

`market_analysis::validate_descriptive_thesis(&result, &original_input, &context)`
returns `Result<(), ThesisInvalidation>`. Call it before publishing/reusing a
cached result, supplying ACTUAL current owner watermarks. It checks:

- The original request Arc and complete applied Settings Arc, schema/policy and
  operation horizon. Equal values in another allocation are insufficient.
- Assessment/expiry, current native input admission and per-reading reasons.
- Required usable source validity, generation and exact current watermark.
  Superseded source sequence returns `OutOfOrder`; generation and lost validity
  retain `GenerationChanged` / `WrongSource` with the affected metric.
- Exact metric contract, value, source pointer, region/window and quality scope;
  exact signs, relations, state, expiry and ownership accounting. A forged
  `Available` state, additional vote or changed native scope is rejected.

Invalidation names the metric when applicable and an existing `InputReason`.
It does not mutate the old snapshot, clear independent context, change Settings,
restart a connection, select a model or trigger execution. The outer lane may
build a fresh snapshot, retaining independently valid sections and exposing the
new missing/conflicting reason. A schema/policy change requires explicit review.

The reuse guard reads the same bounded immutable publications against current
authority; it does not rerun any upstream market calculator. Rendering reads the
already constructed result. No downstream polling of sources is added.

## Resource and integration boundary

The implementation is stateless: six selected readings, two sign comparisons,
one fixed evidence array. Existing native admission bounds each family to 64
metrics and owner watermarks to three. No I/O, lock, thread, channel, sleep,
timer, archive, sorting, training or expanding history exists in this module.

`requested_bytes` adds the result's fixed storage/control allowance to the
existing admission ownership estimate, which already charges retained full
Settings/native input and 32 KiB selection/scratch reserve. Shared references
that extend retention count. Temporary reuse validation stays in that bounded
scratch reserve. Refuse work above the caller's remaining budget, capped by the
SAME total 8 MiB analysis allowance; this is not another pool or process RSS.

6.1.5 adds no dependency, service worker or operator wire section. Later 6.3 must
extend the existing worker/cache/ANALYSIS1 channel and supply real owner bindings,
current-source validation and measured cancellation/deadline behavior. Existing
market, Settings, session and Ctrl+P controls remain owned by their existing ports.
No trained artifact or empirical model admission follows from this delivery.

Definition/provenance: [theory](../theory/descriptive-thesis.md),
[closed initial scope](roadmap-6-analysis-plan.md#2a-closed-baseline-predictive-experiment-operator-clarification-2026-12-03),
[native metric interfaces](analysis-metric-interfaces.md).
Next: 6.2.1 opportunity contract and explicit unavailable path; separate study
gate 6.0c remains pending.
