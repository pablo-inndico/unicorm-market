# Bounded Debug / Release latency diagnosis

2026-12-04. The operator requested diagnosis and a minimal correction, noting
that the current Europe/Colombia VPN route may contribute. Scope and fixed
limits: [manifest](../contracts/manifests/latency-profile-comparison.md).
This is operational evidence, not predictive admission or a hard real-time SLO.

## What each clock actually measures

```mermaid
flowchart LR
    E[Exchange event clock] --> N[Upstream network / VPN]
    N --> R[Socket reader buffer]
    R --> T[Local receipt stamp]
    T --> P[Parse / adapter queue / runtime lock]
    P --> B[Apply canonical book / context snapshot]
    B --> C[Canonical timestamp]
    C --> K[Coordinator / downstream handoff]
    K -. bounded observer .-> U[Existing snapshot / TUI]
```

- Source-to-receive = exchange timestamp to the local receipt stamp, which is
  assigned after reader dequeue. It includes upstream transport/server delivery,
  reader buffering and the difference between source/local clocks. It cannot
  identify VPN-only transit time.
- Local receipt-to-canonical includes parsing, adapter queue residence, lock
  waits and application up to the canonical timestamp. It excludes subsequent
  coordinator and handoff work. It is not CPU time.
- Source-to-canonical includes both preceding spans. Existing deadline misses
  compare this age to250000us when source time is valid; otherwise they use local
  residence. The threshold, fallback and counter semantics are unchanged.
- Evidence latency includes its queue wait. Open-interest request latency uses
  local Instant timing through response headers, not body completion. This is a
  round-trip/service-time indicator, without source/local clock subtraction.

These boundaries are visible in runtime-core/session_runtime.rs and
coordinator.rs, market-data-binance/futures_worker.rs and open_interest.rs, and
runtime-service/evidence_pipeline.rs. No timestamp was restamped or new hot-path
measurement added.

## Controlled comparison

Use the exact previous pilot Settings file: revision1, fingerprint
871e780ecaa5e7b6, BTCUSDT,H600000000us, book/adaptive ON, raw/base and companion
recording OFF. Each local consumer verifies Arc identity for the SAME complete
Settings object. Cross-process observations check applied identity/pair/horizon
and byte-identical persisted records; pointers cannot be shared across processes.

Both profiles use rustc/cargo1.88.0, offline locked dependencies, jobs2,
incremental OFF and debuginfo0. Cargo's ordinary dev/release optimization differs;
no custom runtime policy or safety setting differs. Same roadmap-6-analysis
feature set on both real services; one identical Release observer for both.

One fixed local L1000 seed followed by1024 accepted depth updates and3072 trades
measures complete accept_market_input call spans using Instant. Event construction
is outside each call span; total elapsed includes loop/input construction. Seed
construction/application is outside the total. This excludes source adapters,
network, service locks and asynchronous evidence/analysis workers; it characterizes
this synchronous boundary only. End states match exactly:4097events/revisions,
1000x1000 levels, zero gaps, sequence1025, checksum16101400574375026689.

| Local fixture | Debug | Release |
| --- | ---: | ---: |
| Total loop elapsed |684.937ms|83.111ms|
| Depth call p95,1024 spans |0.712292ms|0.136666ms|
| Trade call p95,3072 spans |0.037708ms|0.004375ms|

The finite fixture took about8.24times less elapsed time in Release. This is one
controlled workload on this host, not a universal service speedup or throughput
promise. [Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html)
and [Instant](https://doc.rust-lang.org/std/time/struct.Instant.html) define the
optimization and monotonic timing mechanisms.

## Real profile observations

Two sequential120s windows use the unchanged VPN/routing and source policy. They
have different live event traffic; this is not an identical-input benchmark.
Actual readings and limits are sealed under
[evidence](evidence/latency-profile-comparison-2026-12-04/).

| Baseline120s observation | Debug | Release |
| --- | ---: | ---: |
| Real events at final sample |21016|16572|
| Time-median rolling local p95 |128.216ms|93.484ms|
| Final rolling local p95 |81.867ms|186.772ms|
| Final rolling source-age p95 |326.450ms|300.032ms|
| Final rolling end-to-end p95 |329.460ms|387.797ms|
| Final evidence queue/work p95 |29.662ms|2.671ms|
| Sampled service RSS peak |59.736MB|41.042MB|

Both windows completed with120samples each, VALID1000x1000 final books, zero
canonical gaps and zero evidence-queue drops. Settings remained byte-identical;
service/client children stopped. Each table latency is an already-rolling window
statistic. The time-median of120 rolling p95 readings is explicitly NOT a pooled
event p95. Initial rolling source/local spikes are retained in raw evidence,
including8.49s source-age p95 and1.31s local p95 in the Release window. Different
live traffic and source generations prevent an identical-workload speedup claim.

Release alone did not eliminate local residence, and its final local p95 was
higher than Debug's. The loop imposed a2ms idle pause after every single fair
round, even with queued work. That limits service to at most500rounds/second
before processing costs and amplifies bursts. We therefore activated the
preregistered ONE conditional correction/observation, rather than declaring the
latency fixed from the synthetic speedup.

| Corrected Release, one120s window | Actual result |
| --- | ---: |
| Same-identity health samples |120|
| Real events / final canonical book |11795 / VALID1000x1000|
| Time-median rolling local p95 |3.1275ms|
| Range of sampled rolling local p95 |1.815–4.939ms|
| Final rolling local p95 |2.766ms|
| Time-median rolling source-age p95 |337.984ms|
| Final rolling source-age / end-to-end p95 |381.808 /383.073ms|
| Final OI request-header round-trip p95 |434.380ms|
| Canonical gaps / evidence drops |0 /0|
| Sampled service / observer RSS peak |43.516MB /3.441MB|

The local rolling distribution stayed in the low milliseconds throughout this
finite window. Before/after traffic differs (16572 versus11795events), so the
rough30x decrease in the time-median rolling local p95 is an observation, not a
controlled live speedup claim. The deterministic scheduling tests establish the
removed unconditional idle pause and finite/fair draining mechanism separately.

The remaining source age and request round-trip are compatible with a long VPN
route, but this test does not isolate VPN cost from server delivery, buffering
or clock offset. No VPN-off counterfactual, route change or synchronized one-way
network measurement was performed. There were no rejected clock-skew samples;
that excludes reversed clocks in the sampled distributions, not a constant clock
bias. A paired last-event example is280687us source age +2473us local residence =
283160us end-to-end; these are matching current observations, not subtracted
percentiles. The corrected window still published2761age deadline misses: a source age
above250ms can exceed that budget even with fast local processing. Do not increase
the budget or call the data fresh merely to remove the counter.

Source generation1, two missing context samples, raw recording OFF and zero
lifecycle shutdown errors are preserved in evidence. Initial source-age p95
spiked to2.555s; improving local scheduling does not remove upstream/reader
bootstrap delays. These120s observations do not establish a long-run latency SLO.

## Correction and invariants

Normal headless/live-service and console launch tasks in VS Code/Zed, plus README
startup commands, now select --release. Existing test tasks stay unchanged. Debug
remains available explicitly for development. The TUI now calls canonical latency
Local queue/work, evidence latency Evidence queue/work, and explicitly describes
source buffering/clock offset and age deadline misses. It does not calculate new
metrics locally or present all delay as CPU time.

The original Debug/Release comparison kept processing sources unchanged from the
pre-Debug baseline; only two console label files differed. The subsequent minimal
service scheduling correction polls all four existing routes once per fair round,
then repeats only while work is available, with8rounds maximum and a1000us soft
check between rounds. It yields after active work and sleeps2ms when idle. No
lock spans a batch. Existing per-call execution/lock waits can exceed that soft
check; it is not a new1ms hard processing deadline.

Progress includes consumed events later rejected by the existing authority checks;
no short-circuit skips Spot/OI when depth is busy. Full Settings/lifecycle checks
remain on the next outer turn. Parsers, source owners, canonical book/coordinator,
Settings schema/Arc, analysis, queue capacities/loss handling and the250ms age
budget remain unchanged. No per-module socket, Settings reduction, blocking
callback or additional hot-path logging was introduced.

The baseline evidence binds1490 source hashes and four executable hashes before
capture and checks them before/after each baseline window. The subsequent
corrected window separately binds1491 source hashes and its executable plus the
identical observer; this build verifies its source inventory both before and after
compilation. Baseline receipts are not rewritten to claim the corrected build. It is a post-build, pre-capture binding plus
an earlier unchanged-processing-source baseline, not hermetic build attestation.
The initial Debug fixture prototype was corrected before capture: its first delta
must overlap the seed snapshot, rows must be bounded before retention, and known
source refusal must remain visible. The supplementary binary receipt preserves
that distinction. No failed source attempt was restarted.

Fifteen NEW finite cases: two IDE-launch regressions (RED before profile selection,
GREEN afterward); three diagnostic contract cases; one local L1000/full-Arc case
(RED for fixture bridge, GREEN after correction); two retained-row bounds; two
mocked supervisor/source-binding cases; five injected-clock polling-budget cases
(RED under one-round scheduling, GREEN with bounded draining). The last use
standalone rustc --test to execute only this new dependency-free helper. The
review also verifies all four production calls execute before their flags combine. No previously approved test body ran.
Scoped measurement, book-analysis,5E and V2 architecture guards pass. Both service
and console compile in both profiles. No old workspace suite, historical dataset
scan, refitting campaign or raw capture was executed.

Build times were54.11s Debug,142.31s Release and126.95s corrected Release, each
within600s. The highest sampled target-plus-binary storage was644930311B, below
1GiB; all intermediates were retired after executable staging. No compilation
ran alongside a live window. Observer retained payloads were about272–274KiB,
with fixed150-row capacity,8192B per-row admission and a64KiB decode-frame cap.
Settings requested772B; the declared transient reserve is not an instrumented
whole-allocator proof. Service/client RSS observations stayed within512/64MiB.

The changed default-feature OI branch also compiles: cargo check --offline
--locked -p v2-runtime-service completed in29.96s without executing test bodies;
its198037721B observed target was removed. Existing features remain unchanged.
All three windows contain120same-identity samples and zero lifecycle stop errors.
All owned service/observer children stopped; owned build/staged-binary/test/runtime
artifacts were retired. Retained comparison evidence is about1.56MB; the prior
pilot's68fixture/evidence paths remain byte-identical. No existing user dataset
or unrelated cache was removed. Cleanup and preservation are recorded in
completion.json and each run's cleanup receipts.

Independent review found the initial fixture bridge/memory/classifier issues,
which were corrected before capture. The later scheduling review found no
short-circuit starvation, unbounded busy loop, lock held across the batch or
change to loss/admission handling. Final source-bound review verified the reported metrics, identity, preservation
and cleanup; its one horizon/context wording correction was applied. The review
result is recorded with the completion receipt.

Original6.2.2 remains OPEN/INCONCLUSIVE; Phase6 stays55/56, overall199/234. Risk,
economics and live orders remain gated. A latency diagnosis cannot establish
predictive edge, fill the one-hour slow context derived from H10min or admit a model.
