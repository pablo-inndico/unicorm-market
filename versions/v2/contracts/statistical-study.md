# Frozen B0/B1/C1 statistical study — 6.0c / 6.5.2

The operator authorized6.5.2 on2026-12-03. One available-cohort attempt is bounded
by the [exact protocol](manifests/statistical-study.md). An INCONCLUSIVE attempt
is a final result, not a failed test requiring capture/retries until acceptance.
No predictive admission, live strategy or broad Roadmap6 completion follows.

```mermaid
flowchart LR
  N[Existing native publications / SAME full Settings] --> Q[Existing admission and required-source selection]
  Q --> C[Compact origin features / reasons / scopes / provenance]
  N --> T[ONE existing ForwardEvaluator outcome timeline]
  C --> F[128 earlier fit / 128 later calibration]
  T --> F
  F --> B[Seal B0 B1 C1 plus four diagnostic models before any test origin]
  B --> P[Freeze seven predictions at each held-out origin]
  P --> M[Same eligible 166 / 167 / 167 mature outcomes]
  M --> R[Proper scores / paired uncertainty / explicit research disposition]
```

## Frozen ownership and interface

`analysis_contracts::FrozenStudyProtocol::v1(settings,start_us,available_bytes)`
constructs a privately immutable Arc. Its complete Settings Arc is shared by
StatisticalStudy, its ONE ForwardEvaluator timeline, every research model and
the final report. H and decision cadence are read directly from that object.
The protocol derives exact checked boundaries from stride=H+cadence:
128fit strides,128calibration strides, then166/167/167 test strides. Resource
limits are bounded research execution policy, not reduced internal Settings.

| API | Meaning |
| --- | --- |
| StatisticalStudy::new(protocol) | Reserve fixed compact row capacity under the shared whole16MiB peak budget |
| capture_origin(native_input,current_context) | Qualify current data, freeze origin features/reasons/scopes/source provenance, record one origin, and compute test predictions from the already sealed bundle |
| observe / advance | Reuse original temporal maturity, endpoint-age and immutable exclusion rules without fitting or waiting |
| seal_models(at) | Exactly one attempt after calibration/before any test origin; fit/calibrate only their eligible mature prefixes |
| records / models / timeline / protocol / settings | Borrow immutable audit state and original complete authority; no mutable or reduced Settings |
| requested_bytes | Conservative whole ownership plus2MiB scratch/report reserve; not RSS |
| finish(at) | Consume the bounded attempt only at/after fixed test end; return report with disposition, counts, metrics or explicit absence |

Native input admission is reused, followed by each model's exact field/freshness/
watermark/skew checks. A usable midpoint alone is insufficient for six predictors.
Native fields, definitions, units, windows and regions are not recalculated.
Compact records preserve each field's value/reason/scope, separate model-wide
eligibility reasons, three source route hashes/generation/sequence/revision/all
clocks, origin-time context stratum and all seven frozen predictions. They retain
no native/deep-book Arc. Later source recovery never fills missing origin fields.
Independent B1 eligibility remains visible when C1 fails; comparisons still use
the SAME common eligible primary origins for every model and ablation.

Rejected oversized/foreign observations preserve the existing timeline's current
clock/finalize-before-loss/censor semantics through the narrow internal
`ForwardEvaluator::reject_observation` seam. It admits no input/lease and makes
at most two bounded4096-row passes. Reversed clocks change nothing; completed
rows remain immutable. Registration capacity is different: it stops new origins
without blocking observations or maturation of already recorded rows.

## Models and prevention of leakage

The [theory](../theory/statistical-study.md) specifies objective, conditioning,
solver, native coefficients, residual rank quantiles and uncertainty exactly.
Fit uses the first128 common eligible mature Fit origins. Calibration uses the
first128 in its later role, with the fixed fitted model. Every label interval
must fit strictly within its role; held-out intervals must additionally fit
strictly within their original test block. The timeline purges overlap/touch.

Seal once, after calibration, before ANY test origin is recorded. A failed seal
is final for that attempt; it cannot be repaired after seeing test outcomes.
The seven-model bundle is B0zero/B1four/C1six and four C1 diagnostic refits removing
book,volatility,executed-flow or liquidity. Removed columns have zero coefficients,
not invented zero observations. All diagnostics still require the same original
six-input cohort and never become selectable challengers. No hyperparameter or
feature selection uses held-out observations. Any future selected reduced variant
requires new registration and fresh later test observations.

ResearchStudyModel retains the same full Settings/protocol and a versioned
BaselineArtifact. Existing fit/content hashing is reused; fit dataset identity
contains ONLY fit rows and calibration identity ONLY calibration rows. All seven
predictions are computed/frozen at each held-out origin before its outcome.
No retrospective prediction reconstruction, changing residuals or model repin.
These objects do NOT implement EstimatorPort or emit AnalysisSnapshot/admission.
Their artifact manifest always has admission=None. Research acceptance cannot
populate AdmissionIdentity or bypass the online gate.

Compact cohort digest v2 binds Settings revision/fingerprint, protocol version,
explicit value/source/endpoint presence, origin and endpoint identity/value/all
clocks, phase, label/exclusion state, feature scopes/reasons/eligibility and source
positions. Equal returns from different endpoint publications do not identify the
same dataset. Fit/calibration digests use that same representation over ONLY
their earlier selected rows; later outcomes cannot change their content pins.

## Matched reporting and dependence

Use first166/167/167 eligible mature held-out origins in the frozen three blocks,
with all seven finite predictions/scores. Missing sources, labels, predictions
or numerical scores do not become zero. Report recorded/rejected origins, missing
inputs, independent B1/C1 eligibility, excluded/pending labels, used fit/calibration,
matched per-block counts, missing predictions and score failures. Borrowed records
and the original timeline preserve named reasons, scopes and exact exclusions.

Every model's count, mean pinball, observed nominal80% coverage, mean width and
interval score use identical origins. Block summaries and two preregistered
native context strata(fast volatility<=slow / fast>slow) retain explicit empty
counts with absent means. They are descriptive conditioning bins, not a new
structural regime/strategy classifier. Ablation deltas are diagnostic loss
differences to full C1; they do not influence selection or acceptance.

Dependence estimation is paired and stratified by original test block and exact
contiguous stride/route/generation run. If ANY matched run has fewer than10
origins, uncertainty is UnsupportedDependence and the attempt is INCONCLUSIVE.
No unsupported origin is silently omitted. Each1000 fixed-seed replicate retains
each run's exact count, samples uniform circular starts of length10 within that
run and truncates its final block. This gives all origins equal marginal support,
preserves run/block weights and never crosses gaps/epochs/test blocks. Only1000
improvement and coverage scalars are retained, not a replicate-by-origin matrix.
Circular end correction is a declared research assumption; no statistical
independence/stationarity guarantee or universal block-length validity is claimed.

Report paired B1-minus-C1 loss interval and C1 coverage interval using fixed
95% percentile ranks25/975. Sufficient evidence ACCEPTED_FOR_RESEARCH requires
>=1% lower C1 mean pinball, strictly positive paired lower bound, improvement in
>=2/3 blocks and observed coverage75–85%. Sufficient evidence failing those gates
is REJECTED. Missing samples/model, unsupported dependence or numerical failure
is INCONCLUSIVE. Zero B1 loss is REJECTED with relative gain/CI absent, not a
division by zero. No outcome enables trading or proves positive net economics.

## Bounds and actual attempt

4096 fixed compact records and ONE outcome timeline share16MiB including complete
Settings, models, predictions, provenance, vector capacity, transient native
leases and2MiB scratch/report reserve. Caller8MiB native admission still applies.
Refuse excessive retention; no truncation, eviction, raw recorder, alternate
source, queue, worker, I/O, lock, wait or canonical callback. Model fitting/seal
and final bootstrap are research batch work outside the runtime; their latency
is not an online inference SLA. Existing acquisition/service/TUI stay unchanged.

The actual available-cohort attempt found no default runtime endpoint/applied Settings
or qualified compact cohort. Its metadata inventory stopped at64 entries; raw
archives were not read and the inventory is NOT exhaustive. The attempt is
INCONCLUSIVE with zero eligible rows supplied, absent Settings/scores/CI and no
numerical comparison or model fitting executed. Synthetic TDD is separate.
The remaining empirical requirement is authentic chronological128fit/128calibration/
500held-out observations followed by this frozen comparison. No automatic repeat.

[Actual attempt](../research/study-b0-b1-c1-2026-12-03.json),
[acceptance and evidence](../audits/statistical-study.md).
