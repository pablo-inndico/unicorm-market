# Baseline estimators and artifact loading — 6.1.4

Status: APPROVED by the operator's2026-12-03 instruction to finish6.1.4 with TDD,
full shared Settings and no canonical blocking. Statistical6.0c remains pending.

## Exact scope

Add native artifact/load contracts to analysis-contracts; additive read-only
NativeFeatureVector validation delegates to the accepted result/input validator.
Add bounded preparation/hash/quantile and B0/B1/C1 inference modules to market-analysis.
Add one model-artifacts adapter package for bounded strict JSON and optional local
file loading. Update workspace/lock only for that package and existing cached
sha2/serde/serde_json/libc dependencies; update the affected book-proof
Cargo.lock for the new pure hash dependency (compile only). New tests/fixtures/docs only.

No changes to runtime-core, ingestion/reconstruction, existing quantitative
formulas, Settings schema, session authority, service worker or TUI. No model
selector setting or runtime activation in this slice. Future6.3 uses the existing
analysis worker/cache/ANALYSIS1 channel, never a per-model socket/poller.

## Semantics

B0 center0, empirical calibration-return offsets. B1 four native inputs; C1 six.
Center=intercept+sum(beta_i*x_i), canonical native units unchanged. Offsets are
ordered earlier residual ranks ceil(n*tau),tau1/10,5/10,9/10. Prepare them ONCE at
artifact load; inference reads at most six coefficients. No sort/fit/update online.
The declared minimum calibration count is artifact/study metadata, not an invented
statistical threshold. Cap4096 residuals. Tests use synthetic required count10.

Artifacts carry schema/units/market/instrument/horizon, fit/calibration starts and
cutoffs, dataset/run IDs, finite parameters, ordered calibration and validity.
Calibration identifies the exact coefficient fit. A canonical SHA256 content pin
covers parameters/calibration/validity and scopes; the model version includes this
pin, preserving provenance in the existing AnalysisSnapshot model identity.
Admission is injected by the trusted caller, not accepted from artifact JSON.
Missing/rejected/inconclusive admission yields unavailable with NO forecast.
No fitting, empirical acceptance, target/stop/confidence or order authority.

Every prepared artifact/estimator retains the SAME full Settings Arc. Explicit
selection/load requests must originate at CLOSED session boundaries. No mutable
private selector. Actual runtime command/wiring/pinning remains6.3 work.

## Loading and nonblocking bounds

JSON<=256KiB; bounded coefficient/feature lists<=6 and residuals<=4096. Pure
inference cannot import the adapter or file APIs. Optional file loading is a
separate nonwaiting handle: ONE lazy persistent process-wide worker and ONE in-flight load/result slot,
256KiB worker stack,500ms total dispatch budget,try_send/try_recv, no join on
poll/drop. Cancellation/timeout/configuration change rejects late results.
The bounded2MiB loading reserve plus full Settings and prepared/input retention
uses the SAME overall8MiB cap/caller's remaining bytes; no per-module8MiB pool.

Only regular local files; Unix open is nonblocking/no-follow. Kernel/file I/O
cannot be forcibly cancelled portably: a stuck worker keeps the single slot
reserved until the job retires and its result is consumed/dropped. An idle worker
reserves320KiB; the public byte counter includes active/result retention. There is no replacement-worker leak/retry loop and
canonical processing never waits for it. No new runtime thread starts merely
because the package is compiled. Load handle rechecks actual caller Settings,
CLOSED state and semantic time at completion; inference rechecks validity/input.

## Finite proof and cleanup

New RED/GREEN only: numeric5.5 bps oracle,1..10 residuals ->1/5/9,B0/B1/C1 port
substitution, missing/incompatible/expired artifacts, bad chronology/units/
calibration/model pins and overflow. One new load isolation/cancellation/failure
fixture with artificial clocks and blocked reader,<=3s observation/<=10s parent.
One finite inference cohort<=20000 turns/20s, report requested bytes and separate
latency. Reuse all accepted source/book/admission proofs; compile affected APIs
without rerunning their tests. One offline target<=1GiB/build<=600s; compact
receipts<=2MiB and remove owned build/log artifacts after sealing.
