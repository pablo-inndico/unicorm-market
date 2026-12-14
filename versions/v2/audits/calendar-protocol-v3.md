# Reconstruction-aware statistical protocol v3

Status: engineering QUALIFIED, statistical6.2.2 OPEN. The operator explicitly
authorized definition and bounded TDD implementation, with NO new validation.
There was no capture, readiness probe, service restart or Release deployment.
Scope: [frozen manifest](../contracts/manifests/calendar-procedure-study-v3.md);
[theory and assumptions](../theory/calendar-dependence.md).

## Problem and correction

The terminal v2 study required constant Context/flow/liquidity generations in
runs of ten H10min cases, approximately101min. Genuine deep-book replacement
can invalidate that statistical run without invalidating a later native pair.
V3 separates native validity from dependence between forecast errors. Every
observation retains actual provenance, source clocks and same-generation raw
liquidity predecessors. Actual loss still censors pending endpoints.

One Gaussian multiplier field spans the actual scheduled times across all three
strata, with missing slots retaining their physical distance. The construction
uses Bartlett covariance and basic confidence intervals for absolute paired
pinball improvement in bps. Mandatory L10 AND L20 sensitivity bounds form the
conservative envelope; no favorable scale is chosen after observing scores.

```mermaid
flowchart LR
    A[Existing native inputs and full Settings Arc] --> B[Existing chronological scoring]
    B --> C[V3 calendar inference: L10 and L20]
    C --> D[Versioned report and private qualification]
    B --> E[Existing compact audit sink]
    C --> E
```

The SAME saved Settings bytes and full applied Arc are used. Counts remain
128 fit,128 later calibration,166+167+167 test=500; >=1% point improvement,
positive95% absolute improvement lower bound, >=2 improving strata and observed
75–85% interval coverage remain mandatory. Time/memory/disk guards are unchanged.
Prior v1/v2 outcomes, manifests and admissions are not inherited or modified.

## Integration and operator evidence

The existing optional research actor, native port, model registry, sink and
ordinary handoff are reused. A future explicitly authorized controller invocation
can select `--calendar` in study mode. Defaults remain v1; `--sampled` remains
v2. Conflicting/readiness flags fail before process or directory creation.
No source, metric formula, model, setting, queue, socket or dependency was added.
No runtime-core, Binance acquisition, TUI or V1 implementation changed.

Terminal diagnostics expose selected/scheduled counts, selection prefix/span,
longest missing gap, occupied L20 calendar cells, observed epoch changes, both
sensitivity intervals and unclipped coverage bounds. Quota-unused slots are
separate from unavailable prefix slots. Capture, input, forecast and terminal
label reasons are retained; different reason fields may overlap. Existing raw
compact origin/label audit records remain authoritative.

## Bounded TDD evidence

Evidence: `evidence/calendar-protocol-v3-2026-12-06/`. Only NEW `calendar_v3_`
Rust cases and the NEW Python control file were executed. Existing fixture
helpers were reused without executing approved historical test bodies.

| Group | New cases | Result and parent test seconds |
| --- | ---: | --- |
| Calendar inference and artificial full-study/private admission | 9 | GREEN1.181s |
| Exact covariance and basic-interval algebra | 2 | GREEN0.007s |
| Actual native driver v3 constructor/full Settings dispatch | 1 | GREEN0.013s |
| Controller selection, limits, environment and source pinning | 4 | GREEN0.545s |

Six initial inference cases produced four causal RED failures under legacy
inference delegation. Native driver RED then demonstrated v2 selected instead
of v3. Python RED exposed missing selection, old timing and missing source pins.
Two build failures were proof/plumbing mistakes, not causal product failures:
the new fixture lacked existing helper imports; the new JSON mapper initially
passed EvaluationExclusion to an InputReason helper. Both were corrected before
their respective GREEN. No already-approved body was repeated after GREEN.

The synthetic full study uses an explicitly artificial future-derived oracle
to exercise positive qualification plumbing. It is not predictive evidence.
Negative controls preserve rejection for bad scores, foreign Settings, invalid
routes/missing generations, wrong lattice, nonfinite values and real source loss.
The source bootstrap is deterministic; exact Gaussian-kernel algebra verifies
cross-stratum covariance and nonadjacency of distant observations.

Each group stays below10s. Builds used offline/locked dependencies, jobs2,
incrementalOFF, <=600s and1GiB owned-target guards. The stale inherited SDKROOT
was overridden only in proof subprocesses with the existing SDK/clang, leaving
global developer settings unchanged. Final source hashes, exact commands, target
cleanup and immutable receipt checks are in `qualification.json` in that folder.

## Independent review and limits

The existing read-only auditor accepted the method, core implementation and thin
service/controller integration. Its final integration condition, passing the
one NEW Rust dispatch case, was fulfilled. Scoped architecture, unit contracts,
stable-kernel/V1 baseline, strict OpenSpec and whitespace checks passed.
Compilation artifacts were removed; compact proof receipts were retained.

The dependent-multiplier method is literature-based, with explicit project
bandwidth/seed/count choices. Its validity assumes weak dependence, moments and
suitable stability of the availability-selected loss process. It cannot repair
arbitrary informative censoring, nonstationarity or long memory, nor guarantee
finite-sample95% coverage or profitability. Both sensitivities passing synthetic
tests establishes implementation only. Live RSS limits remain safeguards, not
newly measured empirical performance in this no-capture task.

6.2.2 stays unchecked:55/56 Phase6,199/234 overall. No old outcome is reused.
A later separately authorized fresh cohort and current ordinary opportunity
handoff are required to close statistical admission. No automatic run, retry,
restart, test replay or downstream Risk/execution activation follows.
