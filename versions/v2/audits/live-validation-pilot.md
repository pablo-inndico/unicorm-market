# Real operational pilot for6.2.2 — completed, predictive INCONCLUSIVE

2026-12-04. The operator explicitly selected a15-minute pilot, accepting that
predictive6.2.2 remains inconclusive without later outcomes. Scope and frozen
amendments: [preregistration](../contracts/manifests/live-validation-pilot.md).
Evidence: [summary](evidence/live-validation-pilot-2026-12-04/summary.json),
[observations](evidence/live-validation-pilot-2026-12-04/observations.json).

## What actually ran

The UNCHANGED actual headless service connected to the existing public Binance
BTCUSDT pipeline, using one complete applied Settings snapshot: revision1,
fingerprint871e780ecaa5e7b6, H600000000us. Book and adaptive
analysis were enabled; raw/base and companion recording were disabled. Existing
SNAPSHOT/ANALYSIS1 were observational telemetry only, not predictor input or labels.
Application/source crates remain byte-identical to HEADefba7b3. The same saved
Settings bytes/revision/fingerprint were retained across all control phases.

This was an INTERRUPTED original15-minute observation window, not continuous
15-minute capture. A client command-order error stopped initialization before
capture; a second client classifier mistook the initial waiting placeholder for
source refusal and stopped after2.01s/3health samples. Both were corrected with
NEW bounded regressions; the actual service was not changed. Original receipts
are preserved under startup-failure/ and placeholder-failure/.

The final phase ran704.73s with703samples,
following an observation gap of193.03s.
Its end was fixed to the FIRST sample+899s (conservative one-second margin), not
a new900s. The last sample preceded that fixed deadline; no result-driven extension
or further acquisition was performed. COMPLETED means the observation ended
normally, not that latency, scientific or trading acceptance passed.

## Actual observations and limits

| Area | Observed fact | What it establishes / limits |
| --- | --- | --- |
| Real acquisition | Final event counter58372; final stateVALID; final book1000x1000 | Existing deep-source pipeline advances. These are runtime counters, not a count of unique trades |
| Source generations | Positive generations2 and3 observed | Record epoch changes; this pilot does not explain their cause or prove uninterrupted continuity |
| Settings | Every accepted health frame matched revision/hash/pair/H; saved bytes identical | External identity verified. Internal same-full-Arc guarantees reuse unchanged accepted source/tests |
| Context | Final fast10000bps, slow1916bps; WARMING | Fast context populated; slow context was not ready in this cold pilot |
| Analysis | ADVISORY and SUPERSEDED/OUT_OF_ORDER observed; finalSUPERSEDED / OUT_OF_ORDER | Descriptive output exists; stale-identity results can be refused. No forecast/admission follows |
| Online ownership | Published requested peak4182138B, existing8MiB limit | Operator telemetry; not an allocator/RSS peak. Unavailable/default telemetry may report zero |
| Learning ownership | Published requested10519508B, existing16MiB limit | Includes fixed reserved capacity. No qualified model comparison or admission occurred |
| Process memory | Sampled service peak44793856B; client3407872B | Below512/64MiB watchdog caps; sampled process RSS, not instantaneous heap proof |
| New observer | Requested2304052B,4MiB cap | Bounded compact health samples and transient decode reserve |
| Shutdown | CLOSE/capture-OFF acknowledged; all owned children stopped | No live pilot service remains |

## Performance finding — do not report PASS

This actual build was DEBUG/unoptimized. Rolling published canonical p95 ranged
from3.887ms to1543.341ms;
last100.474ms. End-to-end rolling p95 ranged
from272.810ms to7189.803ms;
last313.618ms. The maximum published deadline-miss
counter was35355; context missing-sample maximum was3.
These are material observed delays. They do not renew the release/native latency
acceptance and do not isolate the cause. No A/B observer-impact attribution,
profiling, base optimization or second release capture was performed. The next
performance question must separate build mode, queue/scheduling and processing
cost through a separately bounded affected measurement, not rerun approved tests.
Ranges of per-snapshot p95 values are NOT the pooled p95 of this run.

Two pilot convenience booleans are not reliable transport/readiness classifiers:
they compare literal status tags while the operator publishes VALID and detailed
WARMING strings. Preserve them as originally recorded; use the raw published
status and depth/sequence facts for this report. They never fed domain logic or
statistical admission. No data is backfilled, relabeled or silently repaired.

## Evidence versus predictive admission

Predictive disposition is INCONCLUSIVE. Forecasts, paired outcomes, numerical
comparisons, confidence intervals and trusted admission are ABSENT, not zero.
The unchanged adaptive procedure remained SHADOW. A cold H10min session has a
3600s slow context window, and a genuine500-nonoverlapping-outcome comparison
requires at least83h20m of later market time before warmup/bootstrap/outages.
The operator selected this short operational pilot, not that longer campaign.

[Joulani et al.2013](https://proceedings.mlr.press/v28/joulani13.html) separates
prediction from delayed feedback;
[Grzenda et al.2019](https://link.springer.com/article/10.1007/s10618-019-00654-y)
explains delayed-label evaluation. Neither validates BTCUSDT alpha or the project's
chosen counts/cadence. UI health telemetry cannot replace a causal native cohort.

Only new client/supervisor cases executed:2identity/time/capacity/full-Settings,
1frame-bound,1aggregate-deadline,1known-refusal,2supervisor-marker/deadline,
1CLOSED-lifecycle and1placeholder regression:9distinct passes. No old test body or
previous market campaign was rerun. Existing app libraries/build and static
architecture/unit/OpenSpec checks are separate from scientific evidence.

## Continuation

The selected pilot is closed. Original6.2.2 remains OPEN; phase55/56, overall199/234.
Before genuine admission: investigate the observed delays with a separately
bounded build/performance question, then preregister a native real-clock adaptive
procedure comparison with a fixed full-life B1 reference, explicit scheduling/
loss/dependence rules and procedure/report-bound authority. The read-only reviewer
suggested112h; it is DEFERRED. No capture resumes automatically, no thresholds
are reduced and no Risk/economics/live-execution work is activated.

Owned build/runtime files are removed after source-bound evidence and independent
review are sealed. Existing user datasets/settings/global caches/V1 are untouched.
