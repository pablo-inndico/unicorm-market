# Sampled native adaptive-procedure study — 6.2.2

2026-12-05. The operator authorizes statistical validation after the CLOSED C1
input repair. This is one NEW attempt with the SAME saved pilot Settings bytes
(revision1/fingerprint871e780ecaa5e7b6), not a retry/resumption of either sealed
campaign. Old outcomes/protocols/artifacts remain unchanged and NotAdmitted for
this population. All implementation/tests are V2-only; no base formulas change.

## Frozen population and chronology

Add `adaptive-live-clock-sampled-study-v2`, explicitly requiring owner-issued
sampled Context provenance. Keep legacy v1 constructors, source semantics and
sampled rejection. Reuse the existing native reader, forward timeline, linear
fit, calibration, scoring, bootstrap, registry, sink and operator connection.
Same complete applied Settings Arc reaches every internal consumer. No reduced
Settings DTO, new exchange socket, queue, framework, dependency or raw archive.

Anchor T ONCE to the FIRST actual valid native reference observed within30s of
process start, without waiting for C1 eligibility. T is neither rounded nor
backdated. Publication deduplication retains original clocks. Every new price
publication is observed, including off-slot endpoints; duplicates only advance
time. Due origins may freeze the still-fresh, EXACT previously observed native
reference through an additive upper-layer `register_current_origin` seam; that
seam does not update any pending endpoint or renew its observation clock.
This separates schedule servicing from endpoint deduplication, including a
publication arriving1us before its slot. Scheduled origins remain within the original500000us allowance. Missed
slots remain missing, not reconstructed. Failure to obtain an anchor is terminal.

Reuse fit[T,T+2h), calibration[T+2h,T+4h-60s), one60s seal gap, and three36h test
blocks, endingT+112h. First128 common mature fit and128 later calibration rows;
first166/167/167 eligible mature paired test forecasts,500 total. Same3510
intended slots/4096 compact-row cap; no eviction, clock extension or sample
selection by profit. Test origins are H+cadence apart and strictly nonoverlapping.
Freeze the actual current adaptive model/version and forecast BEFORE its label.

The primary remains adaptive-periodic-ridge-v1 versus frozen B1. Fixed B0/C1
and four ablations remain diagnostics. Same ridge1, fit-only preprocessing,
residual q10/q50/q90, pinball/80%coverage/width/interval score. Same1000 fixed-seed
circular paired bootstrap replicates, length10, three time blocks and ALL THREE
route/generation tuples. Sampled Context governs price-label continuity; it does
not justify bridging changing feature-source epochs in dependence inference.
ANY matched run<10 remains INCONCLUSIVE. No fragment removal or IID fallback.

A preregistered early stop applies when a later common mature pair irrevocably
closes a matched run shorter than10 by a slot gap, block or source-epoch change.
Nonoverlap guarantees earlier labels are terminal before the later pair matures.
The full-run dependence gate would necessarily refuse that prefix. Preserve the
prefix/counts, report INCONCLUSIVE/DISCONTINUOUS and stop; never wait the remaining
days or select a new cohort. An open short run alone does not trigger this stop.

Unchanged acceptance: >=1% mean pinball improvement, positive95% paired lower
bound, improvement in>=2/3 blocks, C1 procedure observed coverage75–85%.
Adequate failing evidence is REJECTED; insufficient/unsupported is INCONCLUSIVE.
A successful run must also verify a fresh ordinary admitted opportunity through
the existing handoff. Running, matured inputs or synthetic proof cannot close6.2.2.

## Causality and admission

Reuse the accepted ReferenceCursor and persistent loss guard outside the runtime
producer. Raw feature-generation changes alone do not erase frozen price labels.
Unsafe source intervals suspend pending endpoint candidates BEFORE advancement;
only a genuine new post-suspension predeadline publication may recover them.
Actual sampled-epoch discontinuity, foreign Settings, invalid native provenance
or loss remain unsafe. No old excluded row, endpoint or price history is restored.

Bind the NEW protocol identity into headers, report digests and private report-
derived qualification. Only that trusted sampled capability may release sampled
inference. External artifacts, legacy qualification and report-looking strings
cannot self-admit; sampled qualification cannot authorize legacy input population.

## Fixed resources and finite verification

One112h protocol cap plus at most30s startup and existing shutdown grace. Stop
at the4h bootstrap gate if128/128/models are absent, on irreversible dependence
failure, source unavailability>30s, Settings replacement, resource/clock failure
or interruption. No auto-restart, resume, extension or second trial.

Existing requested research16MiB, online8MiB and learner16MiB remain separate
caps; no retained historical native/model leases. The existing reference cursor keeps
only its latest fixed-size Context/source identity, not a deep book/evidence
lease; its adapter metadata fits the existing2MiB reserve. Service sampled RSS<=512MiB,
supervisor<=64MiB. Disk<=16MiB compact payload plus4MiB immutable source ZIP;
logs<=256KiB each. Status heartbeat<=30s. No market-history recording.
Build<=600s/1GiB target/jobs2/incrementalOFF; remove intermediates before capture.
Only NEW constructor/population/causal/driver/dependence/controller tests, <=10s
per group, and one scoped static/build ring. Never rerun accepted test bodies.
No repeat readiness probe: the accepted70min native qualification is sufficient.

## Execution order and exit

1. Freeze this manifest and canonical roadmap; read-only boundary review.
2. NEW targeted RED/GREEN for protocol separation, causal native driver/slots,
   private admission binding and conservative irreversible-run early stop.
3. Scoped architecture/units/OpenSpec checks, Release build, independent review.
4. Launch ONE owned fixed attempt; verify anchor, Settings and native heartbeat.
5. Retain compact terminal evidence, clean owned artifacts, mark6.2.2 only if
   real acceptance AND current opportunity handoff are established. Otherwise
   retain its OPEN status with a precise running/rejected/inconclusive outcome.

The methods respect [delayed feedback](https://proceedings.mlr.press/v28/joulani13.html)
and [delayed stream evaluation](https://link.springer.com/article/10.1007/s10618-019-00654-y).
These sources support causal evaluation with delayed labels, not our exact counts,
112h duration, margins, performance or profitability. Those are frozen project
choices. Source continuity is not a guarantee of statistical predictive skill.

## One registered corrective replacement after pre-eligibility failure

The original owned attempt `study-1796507882525764000` stopped at65.00679s with
`SAMPLED_NATIVE_MissingProvenance`:3 origins,0 C1,0 mature, no fit/model/admission.
It remains sealed and INCONCLUSIVE; none of its observations or pending questions
may be resumed/relabelled. This is not evidence of predictive failure or of a
network cause. Its actual saved Settings and source/binary hashes are preserved.

A concrete new upper-layer rejection path exists: a scheduled origin sees the
prior5s-cadence publication after its unchanged3s source freshness has expired.
That cached-origin refusal must defer only inside the original500ms allowance;
it is not new evidence that the fresh canonical source was lost. It must neither
suspend all endpoints nor move the receive floor. A separate real suspension
already establishes a floor: an unseen pre-floor publication is stale BEFORE
exact retained-reference comparison, not a fatal post-floor identity mismatch.
Genuine post-floor identity mismatch remains fatal. No broad swallowing of
MissingProvenance, source-age relaxation, endpoint renewal or after-H backfill.

Four NEW finite causal tests cover cached expiry/defer, pre-floor unseen input,
post-floor identity refusal and late-slot expiry. Do not replay passed bodies.
After their RED/GREEN and finite independent review, ONE conditional corrective
replacement uses fresh actual clocks, identical Settings and ALL original
numerical/time/memory/disk limits. No statistical model or future outcome from
the failed65s launch influenced this correction. No third attempt or automatic
retry follows. This paragraph is frozen BEFORE replacement acquisition.
