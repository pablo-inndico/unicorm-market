# B0/B1/C1 inference and artifact boundary

Implemented for Roadmap6.1.4. These modules reuse the accepted native feature,
Settings, estimator/result and book contracts. They do not collect data, fit a
model, enable a forecast in the service, or change the TUI. Runtime composition
and model selection remain6.3; statistical study approval6.0c remains pending.

## Responsibilities

- analysis-contracts: BaselineArtifact/ArtifactLoadRequest/ArtifactDigest and
  errors; a read-only NativeFeatureVector guard reuses accepted input validation.
- market-analysis: immutable PreparedBaseline preparation/content identity and
  BaselineEstimator implementing the SAME EstimatorPort for B0/B1/C1.
- model-artifacts: external strict JSON, byte-source port and optional asynchronous
  local-file load. Inference never imports this adapter or performs I/O.

```mermaid
flowchart LR
  File[Bounded regular file / byte source] --> Load[One optional loader worker]
  Pin[Trusted CLOSED-session pin / full Settings Arc] --> Load
  Load --> Verify[Strict JSON / SHA256 / chronology / resource gates]
  Verify --> Prepared[Immutable artifact / three cached residual offsets]
  Native[Existing admitted native vector / same Settings] --> Estimator[O 6 inference through EstimatorPort]
  Prepared --> Estimator
  Estimator --> Result[AnalysisSnapshot / original input Arc / exact model version]
```

All components retain the SAME complete SettingsSnapshot allocation. Artifact
market/horizon/feature fields are external model metadata, not a reduced runtime
configuration. A new pin requires a real CLOSED-session owner request. No mutable
private model selector, environment override, Settings field or model control key
was added. Actual6.3 composition must validate current session/model/configuration
before publishing completed work through the existing ANALYSIS1 channel.

## Exact calculations

B0 has no coefficients/intercept: center=0 and calibration offsets are empirical
terminal returns. It still requires the existing usable book/midpoint reference.
B1 uses exactly the first four frozen native predictors; C1 all six. For either,
center=intercept+sum(beta_i*x_i). Coefficient dimensions are target bps per the
corresponding input's native unit. No scaling, normalization or annualization.

For sorted earlier residuals e and n entries, offset(tau)=e[ceil(n*tau)-1],
tau=1/10,5/10,9/10. Prepare these THREE offsets once at load; inference does not
sort, retain turns, update residuals or fit. Quantiles=center+offset. Center is not
necessarily q50. Each multiply/add must remain finite; overflow rejects output.

minimum_calibration_samples is declared artifact/study metadata, positive and
<=4096. Insufficient records are Warming; ordered ties and negative residuals are
valid. Unordered/nonfinite/corrupt data is rejected, never silently sorted/truncated.
The unit fixtures use required count10, not an empirical adequacy claim.

Fit start<=fit cutoff<calibration start<=calibration cutoff<valid-from<=origin.
Model/calibration/admission chronology and artifact validity are checked against
BOTH the input origin and the execution time. A later-trained/calibrated artifact
cannot be applied retrospectively merely because execution happens later.

## Frozen artifact and content pin

BaselineArtifact contains model/feature/measurement versions, market/instrument/H,
fit/calibration cutoffs/start times, dataset/run identities, coefficients/intercept,
ordered residuals, declared minimum count, exact fitted-model identity and validity.
The fit SHA256 covers coefficient fit/scope/version/dataset lineage. Calibration
must name that SAME fit. A separately tagged, length-prefixed canonical content
SHA256 covers fit plus calibration/run/minimum count and validity. Float bit patterns
are hashed exactly. Loaded ModelIdentity.version is label@content-SHA256 (<=128
characters), so existing result provenance identifies exact parameters without
rewriting AnalysisSnapshot. JSON whitespace/key order is not semantic identity.

A trusted caller supplies expected ModelIdentity/content digest and optional
AdmissionIdentity. The file cannot self-admit: no admission field is accepted by
the JSON schema or native payload. A digest is content identity/integrity, NOT
proof of authenticity or statistical usefulness.6.3 must resolve the pin/report
from trusted configuration and the separately approved study, not trust a pin
read from the same untrusted file. Changing fit, residuals, minimum count, scope
or validity changes the model version and invalidates an older admission.

Only a matching ACCEPTED caller admission permits an estimate-bearing result.
Missing/rejected/inconclusive admission returns Unavailable/NotAdmitted without
numeric forecast. Synthetic ACCEPTED test receipts exercise the code; no real
model/report was accepted by this implementation. Available results retain the
exact original NativeFeatureVector Arc and full Settings Arc; generic result
validation is reused. Expiry is bounded by artifact validity, Settings profile
expiry and required source freshness. H and expiry are distinct.

## External format and bounds

encode_artifact/decode_artifact handle an envelope with body and content_sha256.
The body explicitly lists native field order/namespaces/definitions/units/meanings,
versions, market/H, lineage, parameters and calibration. Unknown/duplicate struct
keys, units, schemas, feature/model scopes and extra self-admission are rejected.
serde_json float_roundtrip preserves the exact finite coefficient bits used by the
content pin. Schema changes need explicit compatibility review.

Maximum encoded bytes256KiB; <=6 fields/coefficients and <=4096 residuals enforced
DURING deserialization. Native metadata lengths/capacities are checked before
cloning/start. Public direct decode also reserves peak memory BEFORE parsing.
Prepared ownership includes the complete Settings allocation, all retained parameter/
residual/String/Vec capacities, original/prepared manifests and admission identity.
An inference turn also charges its retained input and output reserve, deduplicating
the common full Settings allocation. It never gets an independent8MiB pool.

## Nonwaiting load lifecycle

start_file_artifact opens/reads only in one lazy persistent worker. start_artifact_reader
uses the SAME loader through ArtifactByteReader; backend implementors declare all
retained heap/native bytes. Only regular files; Unix open uses nonblocking/no-follow.
No socket, poller, recorder or canonical callback is added.

A process-wide atomic reservation allows ONE job/result slot. It remains held by
both worker and handle: a finished but unconsumed result still refuses another
load. One bounded channel carries the result; poll/drop use no waiting receive,
join or file call. The worker is reused, avoiding per-load native stack overlap.
Cancellation/configuration/session change/500ms dispatch deadline closes the
receiver and drops late results. Current full Settings pointer and semantic time
are rechecked at completion. Consumed handles cannot revive a result.

Reads check cancellation/deadline between chunks and Interrupted errors; source
open and hard kernel I/O cannot be forcibly cancelled portably. A stuck operation
keeps its SINGLE reservation until it returns; no replacement worker or retry loop
is spawned. This does not block ingestion/inference. Report the limitation honestly.

Active reservation=source/request retention+2MiB decode/load reserve. Idle worker
stack/control reserves320KiB. artifact_loader_reserved_bytes exposes both phases.
The caller's remaining bytes are BEFORE this adapter reservation, after other
analysis owners; the SAME overall cap is8MiB.6.3 must account for current loader,
prepared models and inputs together. These are requested ownership bounds/reserves,
not process RSS. No worker starts merely by compiling/importing the package.

## Verification and continuation

New synthetic TDD pins5.5 bps, rank1/5/9 and rank2/6/10, all three models and actual
substitution on ONE unchanged input publication, admission absence, invalid scopes/
chronology/calibration/pins, full-Arc identity, expiry and overflow. One loader proof
holds a reader while canonical processing/supervision advance500 steps; checks
busy, ready/unconsumed, timeout, cancellation, config/session change, panic, bounded
bytes and actual temporary-file success/missing. One2000-turn cohort qualifies
only new prepared inference. No prior accepted base/book/live/recorder tests run.

Next:6.1.5 descriptive thesis, then existing explanation/evaluation/integration
order. Real fitting/statistical comparisons require6.0c. These terminal ranges
are not target/stop hit probabilities, profit, confidence or trading authority.
