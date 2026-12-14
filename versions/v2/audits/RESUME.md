# ACTIVE continuation — calendar-v3 capture RUNNING (started 2026-12-08 00:59 Madrid)

User authorized ONE fresh capture after the depth-liveness repair, left running
unattended. Read audits/dl-live-study.md. Run study-1796687985257848000;
supervisor 43112, service 43113, caffeinate 43134. Anchor 00:59:55, test start
2026-12-08 04:59:55, protocol end 2026-12-12 16:59:55 Madrid. Source commit
ba33376. Check result.json first, then `control.py status --run <run>`. Do not
start another controller, restart or retry. 6.2.2 OPEN 55/56, 199/234.

---

# HISTORICAL — canonical depth liveness repaired in source (ba33376)

2026-12-08 ~01:00 Madrid. Run study-1796672402640857000 STOPPED 00:24:17 with
NATIVE_REFERENCE_UNAVAILABLE_30S, 15 min before test start (fit/calibration
common mature 493/967 met; 0/500 test outcomes; 110 pending censored). Read
versions/v2/audits/depth-liveness-diagnosis.md. Cause: the canonical futures depth
worker had unbounded waits (silent WebSocket, 30s-default REST, unbounded
connect/handshake); the book went Stale at 00:23:44 with no loss boundary and
never reconnected. Repair (new-only TDD, 4 RED -> GREEN) in
market-data-binance/src/futures_transport.rs: 10s depth idle bound, 5s
establishment/REST bounds, reconnect budget restored after a bootstrapped
attempt. Settings, thresholds, counts and the 30s watchdog unchanged. Relaunch
needs explicit operator authorization; run evidence untouched.

---

# HISTORICAL — calendar-v3 capture started 2026-12-07 20:40 Madrid (STOPPED 2026-12-08 00:24:17)

User authorized commits and ONE fresh capture, left running unattended. Read
audits/fi-live-study.md. Run study-1796672402640857000; supervisor 3438, service
3443, caffeinate 3478. Anchor 20:40:15, test start 2026-12-08 00:40:15, protocol
end 2026-12-12 12:40:15 Madrid. Source commit 98d8a79 (FutureInput and
GenerationChanged single-read exclusion, persisted failure.json). Check with
result.json first, then `control.py status --run <run>`. Do not start another
controller, restart or retry. 6.2.2 OPEN 55/56, 199/234.

---

# ACTIVE handoff — FutureInput diagnosed and repaired in source; NO capture running

2026-12-07 ~20:45 Madrid. User asked to continue the diagnosis and fix what is
needed. Read versions/v2/audits/future-input-diagnosis.md first. The sealed run
study-1796649620187513000 stays STOPPED and untouched; 0/500 test outcomes.

Proven: any non-Capacity/OutOfOrder `driver.poll` error ended the whole study, and
the `failure.json` attribution receipt was silently refused by the sink, so the
exact FutureInput sub-site is not recoverable. OS clock steps, phase boundary,
Context exchange skew, RSS/disk/Settings are ruled out with evidence.
Repair (new-only TDD, 4 RED -> GREEN): one future-stamped native read is excluded
and counted (`future_input_excluded`, `last_fault`), the study continues;
study-clock reversal stays terminal; `failure.json` now persists. Files:
research/sampled_driver.rs, sampled_driver/intake.rs, sink.rs, NEW
future_input_spec.rs, fixture helper in learning/repair_fixture_spec.rs.
Crate tests: 1233 pass; 3 deterministic failures pre-exist on the deployed
baseline and are unrelated. Architecture check passes with `rg` on PATH.

Follow-up (user decision): GenerationChanged now also excludes one read instead
of ending the study (a missed Context sample used to end the campaign); all other
rejection reasons stay terminal. 1 RED -> GREEN, research+learning 39/39.
Before any next capture: rebuild Release from this source and get explicit
operator authorization. No thresholds/counts/Settings changed.
Nothing committed: the Dec 5-7 work is staged only as intent-to-add and the
research/ directory is matched by .gitignore. 6.2.2 OPEN 55/56, 199/234.

---

# ACTIVE handoff — RSS-corrected study TERMINAL/FutureInput;0/500 test

Latest review2026-12-07T18:55:55.595412+01:00. User requested status only, with no restart
or test replay. Read audits/rss-live-study.md and its terminal review first.
Run `versions/v2/.runtime/native-studies/study-1796649620187513000` is STOPPED. Statistical phase began18:20:30Madrid;
service retired18:27:06 with SAMPLED_NATIVE_FutureInput after4h6m45s total.
result.json and termination.json override the stale Evaluating status snapshot.
No final statistical report, accepted qualification or current handoff exists.

Final ledger: Fit1399/287common mature; Calibration1388/720common mature; Test1,
one genuine frozen test forecast,0mature test outcomes. The1pending test origin
is terminally censored. Actual valid test0/500; fit/calibration returns cannot
be counted toward500 or restored into another run. The test horizon had not
elapsed when the temporal error stopped capture.

RSS VERIFIED/7333complete measurements/one earlier recovered timeout; last_error
null. Sampled service/supervisor peaks45383680/27181056bytes within512/64MiB.
Research10463916bytes/16MiB; compact7467322bytes/16MiB; sourceZIP3101497bytes/4MiB.
Settings unchanged, rawParquet0, no resource-limit failure. Current source still
qualifies the RSS fix; this new temporal failure has not been diagnosed.

Next possible work: bounded FutureInput source/clock-contract attribution from
sealed receipts and exact source, then NEW-only causal TDD if explicitly requested.
Do not guess the cause, relax timestamp guards, restore censored labels, replay
approved tests or launch another study from this status note. No source change,
restart, capture or tests occurred in this review. Frozen old run evidence stays
intact.6.2.2 remains OPEN55/56Phase6,199/234overall. No commits/tags requested.
Earlier RUNNING headings below are historical; do not restart from them.

---

# ACTIVE continuation — real RSS-corrected calendar-v3 capture RUNNING

## Latest live status review

Checked 2026-12-07T17:23:46.756523+01:00: capture RUNNING, no terminal result/error.
All2133 origins are Fit/Calibration, not Test.
Fit common mature287 and Calibration common mature362;
each already exceeds its128 quota. Final model sealing has NOT happened yet:
state Bootstrap/reason Warming now means waiting for the scheduled seal at
2026-12-07T18:19:30.072574+01:00, not incomplete slow Context warm-up. Test starts
2026-12-07T18:20:30.072574+01:00; actual test outcomes remain0/500.
C1eligible1354; C1calibration pending113.

RSS VERIFIED with5440complete observations. One isolated probe
 timeout/failure was recovered automatically; last_error=null. Capture continued.
Service/supervisor sampled peaks45383680/27181056bytes within512/64MiB;
research10463916bytes/16MiB, compact5681694bytes/16MiB,
sourceZIP3101497bytes/4MiB. Settings unchanged, rawOFF,
input-rejection0, producer loss epoch0. Transient skew/coverage still excludes
individual inputs, and stale/missing endpoints and phase-boundary overlap remain
excluded. Quotas count only actual common eligible mature rows.

No source change, test, restart, new capture or archived-source/Settings edit.
6.2.2 stays OPEN55/56Phase6,199/234overall. Exact review:
audits/evidence/rss-live-study-2026-12-07/status-review.json.

2026-12-07 Europe/Madrid. User explicitly requested this ONE fresh capture after
RSS qualification. Read audits/rss-live-study.md. Do not launch another controller,
restart, readiness probe or test ring to check progress.

## First continuation action: inspect the owned result, not stale status

Run `versions/v2/.runtime/native-studies/study-1796649620187513000`.
Recorded supervisor64834/service64835 identify this run only.
Read result.json FIRST if present, then study/worker-error.txt, study/failure.json,
study/status.json and monitor.json. A terminal result overrides a saved Bootstrap
status. The existing supervisor owns continuous health/clock/RSS/disk checks.

actual_anchor_madrid: 2026-12-07T14:20:30.072574+01:00
fit_end_madrid: 2026-12-07T16:20:30.072574+01:00
calibration_seal_madrid: 2026-12-07T18:19:30.072574+01:00
test_start_madrid: 2026-12-07T18:20:30.072574+01:00
protocol_end_madrid: 2026-12-12T06:20:30.072574+01:00

Same complete saved/applied Settings Arc rev1/hash871e780ecaa5e7b6,
BTCUSDT/H10min,fast120s/slow3600s, book/adaptiveON, raw/companionOFF,
active-window-v1. Same128 earlierfit/128latercal/500common test outcomes, both
L10/L20 and all original acceptance thresholds. Same112h and source/heartbeat
30s gates, research16MiB/online8MiB/learner16MiB, RSS512/64MiB, disk16+4MiB.
Policy rss-observer-v1 handles2s probe delays with bounded reaping/retry but
expires at30s without a complete verified measurement. No stale/zero substitute.

## Last verified checkpoint

Checked 2026-12-07T14:22:33.753618+01:00. StateBootstrap, native origins24, accepted
references24, C1eligible0, matured0.
Initial windows are warming; these are not500 valid common test outcomes.
RSS VERIFIED with60complete measurements,
timeouts0/failures0. Sampled service/supervisor peaks
43778048/27181056bytes within512/64MiB.
Research10463916bytes. Source archive and Settings identities
verified; raw Parquet0. Exact snapshot:
audits/evidence/rss-live-study-2026-12-07/live-checkpoint.json.

## Completed preparation — do not replay

Qualified calendar-v3 and22 RSS proofs/reviews remain approved. This turn only
verified source identities, compiled unchanged Rust in Release122.871s (0tests),
removed435623558bytes of intermediates and launched the existing controller with
--mode study --calendar. Temporary13MB binary removed after copying; only the
owned run executable remains. SourceZIP3101497bytes. No code/model/unit/
Settings/criteria changes. Current Python qualification supersedes the older
controller hash. Do not alter archived source/roadmap/tasks during this capture;
update audit/RESUME only. No compiler/test directories remain from this launch.

## Terminal/closure boundary

Existing supervisor stops on source/clock/resources/bootstrap/observability
failure, rejection/inconclusive, interruption or protocol limit. No auto-retry,
resume of censored rows or extension. Older attempts are sealed; none reused.
A genuine accepted report must verify current ordinary same-Settings opportunity
handoff to close6.2.2. Running evidence is not completion:55/56Phase6,199/234overall
remain. Do not activate downstream Risk/orders. No commits/tags requested.
Earlier headings below are historical and do not authorize duplicate launches.

---

# ACTIVE handoff — RSS supervision QUALIFIED; real6.2.2 remains OPEN

2026-12-07 Europe/Madrid. The operator asked what to do about the failed study.
The minimal optional controller correction is complete:22 unique NEW cases GREEN
and independent read-only ACCEPT, no approved body replay. No capture, readiness
probe, Release build or restart was launched. Read audits/rss-supervision.md and
contracts/manifests/rss-supervision.md. Earlier headings are historical.

## Implemented correction — do not rewrite/retest unchanged source

Only fixtures/live-procedure-study/control.py and new rss_monitor.py change
operational behavior. One nonwaiting ps child,2s per probe,1s retry spacing,
max30s without a complete verified owned-two-PID observation. Freshness is stamped
at probe start; retries, failed/partial/duplicate/foreign/zero readings cannot
renew it. Poll/drain is nonblocking and bounded4097bytes; failed pipe setup is
quarantined until reaping. Buffered complete over-cap rows are checked even while
pending or after another read fails. Service/supervisor ceilings512/64MiB remain.

Both deadlines are checked before measurement commit, using a fresh monotonic
clock after I/O. Startup is monotonic even if wall time moves backward or process
creation is late. Current RSS authority is rechecked before accepting handoff.
Kill is not reap: no replacement until the prior child is collected. Shutdown
cleanup has a0.1s bound, records failures and cannot skip service retirement.
Existing source/heartbeat/disk/log/Settings/interruption/112h guards remain.

Policy rss-observer-v1 and limits are pinned in future run metadata. Source
inventory includes helper, both new proof files and its manifest. Monitor/result
expose bounded health/counters/measurement age/quarantine/cleanup. No domain
Settings DTO, market connection, queue, dependency or Rust change.

## Qualified proof and limits

22 distinct NEW bodies GREEN, all artificial clocks/processes and local temp
files, under1s aggregate reported body time. Four additional reviewer counter-
examples cover pending excess and clock gaps; final two cover unsafe pipe setup
and buffered excess after I/O failure. Final ACCEPT covers all integrated changes.
Initial callback/startup-fixture caveats are documented; prior GREEN bodies were
not replayed. AST/static architecture/units/stable-kernel/V1 baseline, strict
OpenSpec and whitespace checks PASS. Qualification commands/hashes and exact
caveats: audits/evidence/rss-supervision-2026-12-07/qualification.json.
Temporary proof directories are removed; no compiler/Release artifacts created.

Whole-machine suspension or real prolonged source/measurement failure still
stops safely. This is no hard realtime/market/statistical success guarantee.
The same complete saved/applied Settings Arc and all native formulas/criteria
remain unchanged; all1540 Rust/Cargo files verified byte-identical.

## Actual statistical state and next work

Owned study versions/v2/.runtime/native-studies/study-1796603237805533000 is
TERMINAL at02:03:16Madrid, ps observation timeout.418Fit origins,159actual mature
non-C1 returns,143excluded,116pending censored, C1eligible0, test0/500. Do not read
its old Bootstrap status as live or restore its censored rows. Seven sealed
receipts, including sourceZIP/Settings/origin/label files, remain hash-identical.

A later fresh empirical attempt must verify the unchanged Rust/statistical source
against calendar-v3 qualification and the CURRENT Python controller/helper against
rss-supervision qualification. The older v3 controller hash is intentionally
superseded by this qualified operational fix. Rust binary source is unchanged;
its old temporary/run executables were removed, so check actual binary availability
before deployment. Keep same full saved Settings,128fit/128cal/500test, both
L10/L20 and all original thresholds/112h/resources; no old data or auto-retry.

No study is running from this correction. Phase6.2.2 stays OPEN55/56,199/234.
Only genuine empirical acceptance plus ordinary current same-Settings opportunity
handoff may close it. No new capture or downstream Risk/orders follows from this
maintenance handoff. No commits/tags were requested. Earlier entries below are
historical and cannot authorize duplicate runs or replay accepted proof bodies.

---

# ACTIVE handoff — real calendar-v3 attempt TERMINAL; no restart

Status checked2026-12-07 Europe/Madrid. The operator requested status only. Read
versions/v2/audits/calendar-live-study.md and its latest terminal review first.
Owned run `versions/v2/.runtime/native-studies/study-1796603237805533000` ended02:03:16Madrid after35min57.5s.
The authoritative result.json says the supervisor's RSS command `ps` timed out
at2s. Service stopped, binary removed, no predictive handoff/admission. Older
RUNNING headings below are historical; status.json Bootstrap is a stale snapshot.

Final ledger:418 native origins, allFit;159 actual mature returns,143excluded,
116pending terminally censored. C1eligible0; C1mature0; validtest0/500. At stop,
slow Context coverage59.44%, slow_ready=false; other five C1 inputs available.
Do not treat these159 returns as C1 qualification or the500 test outcomes.
RSS peaks45.1MiBservice/25.6MiBsupervisor within512/64MiB. Settings unchanged;
research10463916bytes/16MiB, compact1246154bytes, sourceZIP3090643bytes, rawOFF.
There is no statistical verdict; the direct stop cause is operational monitoring,
with no recorded proof of why the OS command itself was delayed.

No source change, test, build, restart, new capture or approved-test replay in
this status review. Next possible work: bounded RSS monitoring diagnosis/fix,
distinguishing transient unobservability from process exit, while keeping fixed
memory ceilings and a finite terminal observation deadline. Do not loop on live
Binance, alter statistical gates, restore censored rows or launch another study
from this note. The one authorized attempt is sealed; no auto-retry.

Exact result/termination are in the owned run; review receipts in audits/evidence/
calendar-live-study-2026-12-07/status-review.json. Phase6.2.2 remains OPEN55/56,
199/234 overall. No commits/tags requested. Earlier entries below are historical.

---

# ACTIVE continuation — real calendar-v3 statistical6.2.2 RUNNING

2026-12-07 Europe/Madrid. The operator explicitly requested actual6.2.2 execution.
This ONE new fresh run supersedes older no-capture instructions for this scope.
Read audits/calendar-live-study.md and contracts/manifests/calendar-procedure-study-v3.md.
No further launch, approved-test replay, readiness probe or source rewrite.

## First action on resume: inspect owned result, do NOT restart

Run `versions/v2/.runtime/native-studies/study-1796603237805533000`.
Recorded supervisor56551/service56552; verify current liveness,
never assume it from PIDs or this note. Read result.json FIRST if present, then
study/worker-error.txt, study/failure.json, study/status.json and monitor.json.
A stale status can survive a terminal result. Do not resume old rows/models or
start a second study. Existing supervisor owns deadline/RSS/disk/source guards.

actual_anchor_madrid: 2026-12-07T01:27:30.056709+01:00
fit_end_madrid: 2026-12-07T03:27:30.056709+01:00
calibration_seal_madrid: 2026-12-07T05:26:30.056709+01:00
test_start_madrid: 2026-12-07T05:27:30.056709+01:00
protocol_end_madrid: 2026-12-11T17:27:30.056709+01:00

These are empirical waiting boundaries, not service latency. Full same applied
Settings Arc and saved bytes rev1/hash871e780ecaa5e7b6: BTCUSDT/H10min,
fast120s/slow3600s, book/adaptiveON, raw/companionOFF, active-window-v1.
Protocol adaptive-live-calendar-study-v3, calendar-bartlett-dwb-v1, bothL10/L20.
Same128fit/128latercal/500test and original gates; no criterion reduction.

## Last observed live checkpoint

Checked 2026-12-07T01:28:55.888719+01:00. State Bootstrap, nativeorigins17, acceptedreferences17, C1eligible0, matured0. Startup windows are warming; these are not
common test outcomes. No final report/admission exists at this checkpoint.
Exact source reasons/coverage/loss/freshness and memory are in audits/evidence/
calendar-live-study-2026-12-07/live-checkpoint.json. Count only actual eligible
paired future test outcomes, not recorded origins, capacity or fit/calibration.
Requested research10463916bytes<=16MiB; sampled service/supervisor
RSS42549248/26804224bytes within512/64MiB. RawParquet0.


Latest startup progress at 2026-12-07T01:29:58.195483+01:00: 29 native origins, 29 references, C1=0, mature=0, missed slots=0, rejected native inputs=0. Fast Context ready=True; slow coverage=402bps and slow ready=False. Flow and liquidity report completed native warm-up; C1 still awaits slow Context. This is startup evidence, not statistical acceptance.

## Already completed — do not repeat

16 prior NEW calendar-v3 proofs and independent reviews remain approved.
This turn only compiled the unchanged source in Release (121.849s,0 tests),
verified full source/Settings/binary identities, removed435626707bytes of build
intermediates, and launched the existing controller --mode study --calendar.
Temporary13MB deployment copy removed; only the bounded run executable remains.
No production source or frozen method/manifest/Settings changed. Source ZIP
3090643bytes. Execution receipts in audits/evidence/calendar-live-study-2026-12-07/.
Do not change roadmap/tasks/controller/other source archived by the running study.
Update unarchived audit/RESUME status only until termination.

## Stopping/closure rules

Supervisor automatically terminates on bootstrap/source/clock/resource failure,
rejection/inconclusive, interruption or112h limit. No auto-retry or extension.
Only actual acceptance AND ordinary fresh same-Settings opportunity handoff may
close6.2.2. Until then OPEN55/56 Phase6,199/234 overall. Do not activate downstream
Risk/orders or claim synthetic/operational maturity proves statistical skill.
No commits/tags were requested. Preserve all sealed previous/current receipts.
Older ACTIVE headings below are historical and cannot authorize extra trials.

---

# ACTIVE handoff — calendar protocol v3 QUALIFIED; NO new validation

Latest operator scope: define AND implement with bounded NEW TDD; do NOT launch
another validation. This work is complete. Read audits/calendar-protocol-v3.md,
contracts/manifests/calendar-procedure-study-v3.md and theory/calendar-dependence.md.
No tests/builds or empirical process remain running after the owned cleanup.
Older ACTIVE headings below are historical and cannot authorize another run.

## Implemented boundary

V3 identity adaptive-live-calendar-study-v3 uses calendar-bartlett-dwb-v1.
One global Gaussian field preserves real scheduled distances across all strata
and missing slots; L10 AND L20 intervals must pass the conservative envelope.
It no longer requires101min of identical raw-book/flow provenance. Actual raw
source generations, same-generation liquidity predecessors, source/freshness/
loss guards, censoring and private qualification remain mandatory. No relabeling,
bridging, endpoint-clock renewal or invalid-history restoration is permitted.

Same full saved/applied Settings Arc rev1/hash871e780ecaa5e7b6, BTCUSDT/H10min,
fast120s/slow3600s, book/adaptiveON, raw/companionOFF, active-window-v1. Same
128fit/128latercal/166+167+167test500, >=1% pointgain, positive95% absolute loss
improvement lower bound, >=2 improving strata, observed75–85% coverage and112h
maximum. Existing16MiB research/8MiB online/16MiB learner, RSS512/64MiB and compact
disk16+4MiB limits stay. Runtime-core/Binance/native formulas/TUI/V1 unchanged.

The existing optional actor/port/sink/model registry/handoff are reused. Future
explicit --mode study --calendar selection pins v3 before launch side effects;
--sampled remains v2, noflag remains v1, conflicts/readiness flags are refused.
Old v1/v2 methods/evidence/admissions stay separate and sealed. Terminal report
shows both sensitivity bounds, calendar support, actual epoch changes and
reason-coded exclusions separately from post-quota-unused slots.

## Proof already approved — do not replay

16 unique NEW cases GREEN: integration9/1.181s parent, kernel2/0.007s,
native dispatch1/0.013s, controller4/0.545s. Zero historical test bodies executed.
Causal RED: four old-inference failures, wrong v2 driver selection, controller
selection/deadline/source pins. Initial missing fixture imports and a JSON
exclusion-type mismatch were compile mistakes, not market/product failures.
One synthetic full study proves only the wiring/private v3 admission, not skill.
Independent method/core/integration ACCEPT; its Rust dispatch condition passed.
Architecture/units/stable-kernel/V1 baseline, strict OpenSpec and diff checks PASS.
Exact commands/hashes/cleanup: audits/evidence/calendar-protocol-v3-2026-12-06/qualification.json.
Process-local existing SDK/clang override only; no global configuration changes.
No approved group is to be rerun absent a newly invalidating source change.

## Next scope and stopping point

No capture, readiness probe, Release deployment, service restart or automatic
retry is authorized. Do not run the controller or activate a new model now.
A later explicitly authorized fresh v3 study is the next statistical step, with
its own source archive/Settings/time origin and original limits. Do not reuse
the two sealed old returns, replay old histories, extend deadlines or reduce
thresholds/counts to get a pass. Normal same-Settings current opportunity
handoff must follow only a genuine accepted report. Assumptions/availability
limitations are in the theory; the method cannot guarantee market acceptance.

6.2.2 remains OPEN55/56 Phase6,199/234 overall. Engineering is complete and
unblocked; empirical admission has deliberately not been attempted. No commits
or tags were requested. Owned build/temp files removed; sealed study receipts
and user/global caches preserved. Earlier entries below are historical.

---

# ACTIVE handoff — generation correction QUALIFIED; NO new validation

2026-12-06 Europe/Madrid. Latest user scope is diagnosis/correction ONLY. Completed
with10 NEW cases GREEN5.81s and independent read-only ACCEPT; source/runtime
changes are not an empirical pass. No test/build/process remains running. Read
contracts/manifests/native-generation-integrity.md and audits/native-generation-integrity.md.

## Preserve the terminal study

study-1796571859487568000 ended21:24:45 INCONCLUSIVE/Discontinuous: two common
valid test returns,0 pending, original result/report/termination authoritative.
Its Context1/Flow7/Liquidity66 tuple changed to1/9/70. Four persistent revocations
and flow1,3,5,7,9 were recorded. Exact per-loss/retirement causes are not retained;
do not retrospectively claim VPN or source outage. Seven receipt hashes and saved
Settings are unchanged; old rows/models may not be resumed/admitted.

## Qualified minimal correction; do not repeat passed proofs

Only optional NativeOwner and the existing evidence worker call changed product
behavior. Work completion and applied/observed overflow counters are distinct.
Handled loss is checked independently of ACK; applied counter movement is a real
native-reset receipt. Unresolved real/unknown loss clears raw lineage every turn,
while generation increments are idempotent per boundary/episode. Pure preparation
deferral unpublishes without clearing; legacy unknown finish stays conservative.
Metadata writes remain try-only, sampled Context independent, raw pair predecessors
same-generation and all modules use the SAME full applied Settings Arc.

Original Settings bytes rev1/hash871e780ecaa5e7b6: BTCUSDT,H10min,fast120s/slow3600s,
book/adaptiveON, recordingOFF, active-window-v1. No schema/unit/formula/window,
freshness, model, raw-book or statistical-threshold change. No dependencies,
new queues, worker or connections. Owner/worker production240/271lines; tests251/47.

Ten NEW cases passed;1320 historical bodies filtered. The final intended one-case
rerun accidentally retained the broad NEW filter and repeated9 new cases; this
launcher mistake is recorded. Historical approved bodies never executed. Final
five fixture acquisitions became equivalent uncontended try_write guards; a
compile-only pass and independent ACCEPT followed, without another body run.
Causal RED and fixture/environment caveats are explicit in evidence. All current
production/test source hashes and commands are in evidence/native-generation-integrity-2026-12-06/qualification.json.
V2 architecture/units/stable-kernel/V1 baseline and strict OpenSpec PASS. Owned
build495383306bytes and baseline temp360084bytes removed; no global/user/trial cleanup.

## Continuation boundary

The user explicitly forbids another validation. No restart, readiness probe,
Release deployment, capture, old-row restore, automatic retry or Phase7/8 follows.
Do not rerun ten new proofs or historical suites without an actual invalidating
change. An inherited missing SDKROOT was solved only in proof subprocesses using
existing Xcode SDK/clang; no global configuration was changed.

Genuine liquidity epoch changes remain: raw depth below900 of an initially full
1000-level side can trigger a rate-limited adapter replacement; gaps/reconnects
are separate possible causes. Preserve deepest capture and actual raw epochs.
The registered all-three-epoch runs of10 H10 nonoverlapping cases require about
101min stable provenance. Frequent real replacements can make that study
unsupported. Reconsider that research feasibility only under later explicit user
scope; never relabel raw generations to manufacture continuity. Maintenance is
closed;6.2.2 stays OPEN55/56 Phase6,199/234 overall. No commits/tags asked.
All earlier entries below are historical.

---

# ACTIVE continuation — reference repair qualified; statistical6.2.2 RUNNING

2026-12-06 Europe/Madrid. User explicitly requested native-reference diagnosis/
correction, then continuation. This NEW authorization supersedes prior no-third
notes only for the ONE new post-fix attempt below. Read contracts/manifests/
native-reference-acceptance.md and audits/native-reference-acceptance.md first.

## First action: read actual run result/status; no new test/build/restart

Owned run `versions/v2/.runtime/native-studies/study-1796571859487568000`. Recorded supervisor60441/service60443, not a liveness guarantee.
Read result.json FIRST if present, then study/failure.json, study/worker-error.txt,
study/status.json and monitor.json. Old status can remain Bootstrap after a
terminal result. No automatic retry, new clock or pending-row restoration.

Actual T1796571870053978us =2026-12-06 16:44:30 Europe/Madrid.
Bootstrap seal gate2026-12-06 20:43:30, test begins one minute later;112h absolute
protocol end2026-12-11 08:44:30. Original128fit/128later calibration/500paired test,
scoring/dependence and early-stop criteria unchanged. C1 needs actual native
slow-window support; warmup is not source failure or statistical validation.

SAME original saved Settings bytes: revision1/hash871e780ecaa5e7b6,
BTCUSDT/H600000000us,fast120s/slow3600s,book/adaptiveON,raw/companionOFF,
active-window-v1 resources. Internal modules share the same full applied Arc.
Research16MiB; online8MiB and learner16MiB separate; sampled RSS512MiBservice/
64MiBsupervisor; disk16MiBcompact+4MiBsource ZIP, logs256KiB each. No raw archive.

## Qualified consumer-only repair — do not repeat passed bodies

The observer had called suspend(MissingInput) on runtime try-lock contention,
continually moving its floor past native prices. It also re-suspended on repeated
immutable invalid Context. WouldBlock now records/defer only, without clock or
floor advancement; missing applied Settings/poison are explicit errors. Current
full Settings, canonical safety and persistent-loss guards precede all resumed
maturation. loss_epoch(None) and genuine producer-loss handling are unchanged.
Invalid/absent episodes reset only on actual validated new-reference acceptance;
new invalid publications still suspend. Cached prices never renew timestamps.
Only successful new-reference acceptance updates native_at.

New fixed-size reference_acceptance diagnostics in existing status/failure sink
record authority contention, source unsafe, revocation, capture busy/moved,
invalid cached/new, duplicate/pre-floor and accepted counters. failure.json
preserves the final intake state before timeout/error; no new source connection.

7 NEW cases GREEN0.97s,1313 old bodies filtered; scoped static gates and Release
pass; independent read-only source ACCEPT. C1/H-maturity despite880 busy reads
and real loss while blocked pastH are covered. The first loss RED fixture jumped
indices0->120; its GenerationChanged is NOT claimed causal evidence; corrected
continuous1..120 case passed. Two causal REDs directly reproduce1vs881 accepted
publications and duplicate-invalid recovery starvation. No further old proof,
readiness test, rebuild or base work is required just to reconfirm this repair.

## Provenance and exact handoff

BinarySHA256=9dbd3e8b1e6a42f3e22470561b97eecdaf0d327835d42094ffd6182d8a81d9b0.
Immutable source ZIP1539entries verified against manifest; same Settings bytes.
No foundational crate/metric formula/schema/unit/window/threshold was changed.
All6 touched Rust files<=300lines; stdin/stdout formatting only, no recursion.
Build target470975965bytes and prepared executable duplicate removed. Preserve
current runtime and all earlier sealed trials/data/V1. No commits/tags requested.

Checkpoint 2026-12-06 16:55:33 Europe/Madrid: RUNNING, 129 accepted native references,
7 genuine mature H10 returns,6 exclusions (4StaleEndpoint,2MissingEndpoint),
116 pending origins and 0 C1-eligible origins. The first real
H10 return matured at16:54:31; the bounded read-only watch then exited normally.
This is early B0-only bootstrap outcome evidence, not scored/calibrated C1 or
statistical acceptance. Long-context and liquidity coverage are still warming.
3873 busy authority reads did not become reference input rejections
(input_rejected=0); actual canonical-unsafe periods and new invalid
publications still clear endpoints under the unchanged safety rules.
Sampled peak RSS: service46137344bytes /536870912limit;
supervisor26607616bytes /67108864limit. Research requested
10463268bytes /16777216limit. Compact study files
275046bytes /16777216limit; source ZIP
3064142bytes /4194304limit. No raw history or extra build.
See evidence/native-reference-acceptance-2026-12-06/continuation-checkpoint.json
for the exact snapshot, first actual label, counter distinctions and resource
receipts. No origin from an earlier terminated cohort was restored.

## Exit

6.2.2 remains OPEN55/56 Phase6,199/234 overall. Running/input maturity is not PASS.
Only actual accepted statistics PLUS fresh ordinary opportunity handoff can close
it. On terminal failure/rejection/inconclusive, preserve exact result/termination
and source receipts, report reason and clean only owned transient artifacts;
never restart automatically or resume censored rows. No Risk7/8/live trading.
Earlier scopes/results below are historical and remain unchanged.

---

# Latest status — statistical6.2.2 TERMINAL INCONCLUSIVE

Checked2026-12-06 Europe/Madrid from original result/status/origin/label records.
User requested status ONLY, with no restart or approved-test replay. No process
was restarted/stopped, no test/build ran and no production code changed.

Current referenced attempt `versions/v2/.runtime/native-studies/study-1796508637993589000`
is TERMINAL, not running. It stopped2026-12-05 23:27:57 Europe/Madrid after
1038.356804s (17m18s), outcome `NATIVE_REFERENCE_UNAVAILABLE_30S`. The result
reports the owned service stopped. Old `study/status.json` still says Bootstrap:
that is its LAST SNAPSHOT, not current process liveness. No final statistical
report/model/admission was produced. No third attempt is authorized.

Actual reconciled counters:91 origins; B0/B1/C1 eligibility91/0/0;7 valid matured
H10min returns, all from non-C1 origins;34 excluded before stop;50 pending questions
censored at termination. Held-out C1 pairs0/500. Every mature endpoint was genuinely
observed/published before its deadline and within the5s receive-age allowance.
C1 never became eligible: slow context remained27.63% covered when capture stopped.
This does not replace or contradict the separate earlier C1 operational proof.

Resource bounds stayed satisfied: sampled service43.328125MiB/512, supervisor
25.65625MiB/64; requested research9.97855MiB/16. Compact payload0.4394MiB/16,
source ZIP2.9144MiB/4; no raw Parquet. SAME saved Settings bytes, revision1,
fingerprint871e780ecaa5e7b6. This is reference availability failure, not a proven
Binance/network/VPN outage or memory/disk exhaustion.

Read `audits/evidence/sampled-procedure-study-2026-12-05/status-review-2026-12-06.json`
and original result/termination files first. Next work, if separately requested,
is a bounded diagnosis of why native references stopped being accepted. Do not
restart, restore pending rows, expand limits, change source data or rerun passed
proofs from this status review. Statistical6.2.2 stays OPEN55/56 and199/234;
no Risk7/8 activation. Historical launch instructions below are not live status.

---

# Historical launch — sampled statistical6.2.2 (now terminal)

2026-12-05 Europe/Madrid. User requested the remaining real statistical validation,
with finite time/memory, SAME full Settings and no base rewrite or approved test
replay. Read `contracts/manifests/sampled-procedure-study.md` and
`audits/sampled-procedure-study.md` before doing anything.

## Read actual status FIRST; no new run, rebuild or test

Owned current run: `versions/v2/.runtime/native-studies/study-1796508637993589000`.
Supervisor2413/service2415 were recorded at launch; do not assume PID ownership
or liveness later. Read `result.json` FIRST if present; otherwise
`study/status.json`, `study/worker-error.txt` and `monitor.json`. No third attempt,
automatic restart, pending-row restoration or clock extension is authorized.

- Protocol `adaptive-live-clock-sampled-study-v2`; same saved Settings bytes,
  revision1/fingerprint871e780ecaa5e7b6, BTCUSDT/H600000000us, fast120s/slow3600s,
  book/adaptiveON, raw/companionOFF, active-window-v1 resources unchanged.
- Actual first native reference anchoredT=1796508655074875us, within30s startup.
  First bootstrap seal gate: **2026-12-06 03:09:55 Europe/Madrid**; test starts
  one minute later. Maximum end: **2026-12-10 15:10:55 Europe/Madrid**.
-128fit/128later calibration/166+167+167paired test; original numerical criteria,
  ridge1/bootstrap1000/length10 and ALL THREE source epoch tuples unchanged.
  A permanently closed short paired run ends INCONCLUSIVE early.
- Research requested16MiB, online8MiB/learner16MiB separately; service/supervisor
  sampled RSS512/64MiB; compact payload/source ZIP16+4MiB. No raw-market archive.
- Latest checkpoint only: 28 recorded, 36 actual
  endpoint publications, 0 C1, 0 mature,
  2 missed slots. C1 is warming; this is not predictive
  validation. These counters are historical; always read the live file above.

Control commands (the existing local port/controller; do not start another):

```sh
python3 versions/v2/fixtures/live-procedure-study/control.py status --run versions/v2/.runtime/native-studies/study-1796508637993589000
python3 versions/v2/fixtures/live-procedure-study/control.py stop --run versions/v2/.runtime/native-studies/study-1796508637993589000
```

Stop is only for an explicit operator stop, an evidenced required safety action,
or the existing supervisor rules. Let the registered attempt run otherwise.
User-requested monitoring uses current chat/status; no recurring automation added.

## Closed first launch; never resume or rewrite it

`study-1796507882525764000` stopped at65.00679s with
SAMPLED_NATIVE_MissingProvenance:3origins,0C1,0mature, no fitted model/admission.
All3 pending rows were censored. Exact14-file seal is in
`audits/evidence/sampled-procedure-study-2026-12-05/failed-startup/`; the verified
duplicate runtime directory was removed. Do not reinterpret it as a network
failure, restore its rows, change its result or restart its clock.

The ONE registered conditional replacement above follows a new causal source
correction: cached5s publication expiry under the unchanged3s source age budget
only defers origin intent inside500ms; it does not assert source loss or move
the endpoint floor. Real suspension still revokes endpoints before maturation.
Unseen pre-floor references are Stale before retained identity comparison;
post-floor mismatch remains fatal. No values, thresholds or native formulas
changed. Current-origin registration never refreshes existing endpoint clocks.

## Engineering is qualified; do not repeat it

17 NEW Rust +3 NEW Python cases passed; all approved previous bodies skipped.
Native jitter case freezes801 origins and matures C1; startup/three-clock scope,
private population admission, floor/no-backfill, slot expiry and conservative
dependence support are covered. Initial three-clock fixture used a stale4s
reference against the actual3s budget; its failed logs are not causal guard RED.
Corrected fresh2s case consumes all3 clocks and passes. Scope/evidence records it.
Independent source review ACCEPT, final corrected Release and scoped static gates
passed. No further tests/compile/capture are necessary merely to reconfirm them.

Current binarySHA256=13405e3259c2c71a05db977c9579bd485580ffab49d6e3b41cc6c34f53666105.
Source ZIP1535files was fully verified; same Settings bytes checked. No frozen
base/market-data crate changed during this work. All explicit active Rust paths
stay<=300lines; formatting used stdin/stdout only, never historical recursion.
Build targets485283468+447466783bytes and the prepared duplicate executable are
removed; only the current running executable and compact audit/source evidence
remain. Preserve unrelated user campaigns/caches/V1 and all previous sealed data.

## Exit and next action

Statistical6.2.2 remains OPEN:55/56 Phase6,199/234 overall. No Risk7/8 or trading.
If running, inspect only meaningful status transitions and honor the fixed limits.
If terminal REJECTED/INCONCLUSIVE/error, seal actual outcome, resource/termination
receipts and own cleanup; report the precise reason, never repeat automatically.
Only actual accepted statistics PLUS fresh ordinary admitted opportunity handoff
can check6.2.2. Never label technical tests, input maturity or a running job PASS.
No commits/tags requested this turn. Other pre-existing worktree changes remain.

---

# Latest continuation — C1 input integrity correction CLOSED

2026-12-05 Europe/Madrid. The requested continuity, freshness and full Settings
repair is complete. Read `contracts/manifests/c1-input-repair.md` and
`audits/c1-input-repair.md`. Do not repeat accepted tests, rebuild, start another
capture or rewrite the foundation to reconfirm this result.

## Actual result and authority

- Ordinary service via the existing ANALYSIS/TUI connection:74 C1 rows,1 valid
  H10min maturity,73 pending,0 excluded at the coherent deadline snapshot.
- Bounded native qualifier:41 six-field C1 origins,1 valid maturity;40 future
  pending rows explicitly censored on termination. No endpoint backfill.
- Exact saved Settings bytes reused: revision1/fingerprint871e780ecaa5e7b6,
  BTCUSDT,H600000000us,fast120s,slow3600s,book/adaptiveON,raw/companionOFF.
  Internal capture binds the same full applied Settings Arc, not reduced DTOs.
- Sampled epoch1 throughout;30 raw-generation transitions remain explicit
  diagnostics. Zero unobserved native contributions is not raw-event completeness.
- Actual endpoint observed141564us before the exact H deadline; receive age
  168335us. Midpoint43069.25 ->42783.05 gives -66.45112232bps. Negative outcomes
  are valid; this is terminal midpoint return, not fill/net P&L or predictive edge.
- Qualification elapsed4215.858s/5100s. Peak sampled service/supervisor RSS
  56229888/27049984bytes; unchanged512/64MiB caps and active-window-v1 policy.

## Accepted correction

Typed bounded sampled witnesses bind native Context and full Settings identity;
raw book reseeds do not fabricate or erase retained sample history. Actual source
loss, unseen contributions, skipped observer indices and regressions still fail
closed. Known invalid slots retain series identity without inventing prices.
Native capture uses existing nonwaiting readers; stale analytical jobs cannot
masquerade as current source failure. A real publication is observed once.
Persistent loss clears pending endpoints BEFORE maturation; recovery requires a
new post-suspension predeadline observation. Ordinary composition preserves the
sampled epoch and exact native two-frame liquidity provenance. Legacy reports
cannot admit this corrected population. No native formula/schema/unit/threshold,
TUI connection or acquisition architecture was rewritten.

Thirty NEW Rust and seven NEW receipt cases passed; old approved suites were not
replayed. Default/analysis Release builds and scoped static gates passed.
Independent read-only review ACCEPTED source and final sealed receipts, with no
must-fix remaining. No more tests or capture are required for this repair.

## Sealed evidence and cleanup

`audits/evidence/c1-input-repair-2026-12-05/qualification/` retains the successful
result, full Settings, source inventory/ZIP, native origins/labels/clocks,
termination and budgets. `real-learning-horizon-100000.json` is the ordinary
service/TUI maturity. `diagnostic/` retains the earlier1064.94s agent diagnostic
stop: its known-invalid-slot metadata defect was fixed by NEW causal RED/GREEN
before the one registered conditional replacement. Never relabel its result.

Owned validation supervisor/service PIDs84430/84431 and98199/98200 have exited.
Build intermediates1075995646bytes and source-recovery temporary data14581639bytes
were removed. Both runtime duplicates were removed after every file matched its
sealed copy by SHA256; final temporary logs/tools and Python cache were removed.
Only compact source/audit provenance remains. See the scoped `cleanup.json`.
No background validation remains.
The accidental historical-source formatting incident is CLOSED: all107 originals
restored and SHA256-verified; V1 was not written. Preserve historical receipts.

## What comes next — not automatic

Statistical6.2.2 remains OPEN:55/56 Phase6,199/234 overall. This proof closes C1
input/maturity integrity, not predictive validation. Next define a compatible
frozen statistical protocol for this corrected sampled population, before a
separately authorized real campaign. No automatic500-outcome run or Risk7/8.
The earlier `.runtime/native-studies/study-1796433860267025000/` is TERMINAL
INCONCLUSIVE:2541 B0-only origins,0 C1,0 mature. Do not restore/resume/relabel it.
No commits/tags were requested this turn; preserve other pre-existing changes.

---

# Latest continuation — bounded latency correction CLOSED

2026-12-04. Read audits/latency-profile-comparison.md and contracts/manifests/
latency-profile-comparison.md first. User requested bounded Debug/Release diagnosis
and warned about the unchanged Europe/Colombia VPN route. Completed two120s
baseline windows, then the ONE authorized conditional120s corrected Release
window. No further observation/retry or unchanged test body is authorized.

Exact original pilot full Settings reused: revision1/fingerprint871e780ecaa5e7b6,
BTCUSDT,H600000000us, book/adaptive ON, recording OFF. Baseline controlled L1000
workload:684.937ms Debug/83.111ms Release, identical semantics and full Arc.
Sequential live time-median rolling local p95:128.216/93.484/3.1275ms respectively;
corrected sampled rolling p95 range1.815–4.939ms. Distinct market traffic is not a
controlled speedup trial. Source age remained~338ms; VPN contribution cannot be
isolated from buffering/clock offset. Do not weaken the250ms age budget to hide it.

Correction: service polling_budget.rs + thin existing market-worker hooks. All
four routes execute per round, max8rounds/1000us soft check between rounds; yield
when active, sleep2ms when idle. No lock across batch. Core/parsers/source owners,
loss handling/capacities/Settings/analysis unchanged. Normal IDE/README startup
uses --release, console labels queue/work and source age truthfully. Default and
roadmap-6-analysis configurations compile.15NEW finite cases, no approved body
replay; independent review found no remaining scheduling defect.

Evidence: audits/evidence/latency-profile-comparison-2026-12-04/ including separate
corrected-release binding. All360health rows have the same Settings identity;
three final VALID1000x1000books, zero canonical gaps/evidence drops, owned children
stopped and build/binary/test/runtime artifacts removed. Keep~1.56MB comparison
receipts and unchanged original pilot68paths; preserve user data/caches/V1.

NEXT: this performance slice is done, not an endless test. Original predictive
6.2.2 remains OPEN/INCONCLUSIVE;55/56 Phase6,199/234 overall. Any genuine native
adaptive-procedure study needs separate preregistration/authorization; the112h
campaign remains DEFERRED. No Risk7/8 activation, base rewrite, extra capture,
commit or tag in this slice. Prior72commits/tag remain unchanged.

---

# Latest continuation — real short pilot CLOSED; predictive6.2.2 OPEN

2026-12-04. Read audits/live-validation-pilot.md and contracts/manifests/
live-validation-pilot.md FIRST. Operator explicitly selected15min operational
pilot and INCONCLUSIVE predictive outcome instead of112h statistical campaign.
The original fixed observation end was honored; this was NOT continuous15min
capture. Preserve two pilot-client failures: OPEN-before-CLOSED-toggle (no source
activation) and waiting-placeholder misclassification (3early samples/2.01s).
Explicit corrected continuation retained SAME Settings bytes, used only remaining
original window and recorded193.03s gap. No further continuation/retry is allowed.

Final phase704.73s/703samples,58372runtime events, final VALID book1000x1000.
Positive source generations2/3; fast context100%, slow19.16%/WARMING. Source and
all existing application crates stayed byte-identical to HEADefba7b3; new code is
ONLY standalone fixtures/live-validation-pilot client/supervisor/tests. Same
applied revision1/fingerprint871e780ecaa5e7b6 is checked on both operator wires;
exact fingerprint value is authoritative in prepared/summary evidence. No raw
market archive, predictor input conversion or statistical comparison occurred.

Memory: sampled RSS service44793856B/client3407872B; observer requested2304052B;
published online requested peak4182138B and learner10519508B. Source real-data
latencies were HIGH in DEBUG: last rolling canonical p95100474us/end-to-end313618us;
max published rolling p951543341us/7189803us; deadline-miss counter35355. These are
not pooled percentiles, release qualification or causal diagnosis. Pilot's literal
streaming/context-ready booleans do not match VALID/detailed status labels: report
raw states/depth/sequence; do not use convenience flags as predictive authority.

Nine distinct NEW finite cases pass, plus scoped checks. Previous test bodies/
campaigns were not repeated. Evidence audits/evidence/live-validation-pilot-2026-12-04/;
all owned children stopped, capture stop/session close acknowledged. Owned build/
runtime artifacts removed after sealing; preserve user data/caches/V1. No commits
or tag requested in this slice. The preceding72commits remain intact.

NEXT: separate bounded diagnosis of DEBUG/release/scheduling/processing delays
using this evidence first; no indiscriminate suite replay or base rewrite.
Then separately preregister genuine native adaptive-procedure evidence with a
full-life fixed B1 comparator, truthful slot/lateness/loss/dependence handling
and procedure-bound admission.112h suggestion is DEFERRED, not authorized by the
short-pilot selection. Original6.2.2 OPEN,55/56phase,199/234overall; Risk7/8 gated.
The pilot itself is CLOSED/INCONCLUSIVE, not an endlessly failing internal test.

---

# Current continuation — adaptive engineering CLOSED; predictive admission OPEN

## Latest checkpoint —2026-12-04

Read audits/adaptive-models.md, contracts/adaptive-models.md and
contracts/manifests/adaptive-models.md first. The user approved background rolling
training, a frozen active/candidate comparison and atomic whole-model replacement,
with the SAME full Settings Arc, TDD, literature alignment and a nonblocking
runtime. Implemented6.A.1–6.A.8. No base/V1 rewrite, previous approved-test replay,
real capture campaign, commit or tag. Original6.2.2 stays OPEN; Phase6 is55/56
(original47/48 plus8/8 adaptive), overall199/234. Risk7/8 remain gated.

Actual modules: adaptive Settings schema11; analysis-contracts/adaptive and
operator_adaptive; market-analysis/adaptive/{rows,training,trial,registry,learner};
shared linear_fit numeric kernel; internal prepare_shadow_baseline; pinned
model_composition. Existing service composition/cache/attachment have model-epoch
currentness and reserve hooks. One learning consumer drops guards before work.
Existing ANALYSIS1 adds optional metrics.learning; Settings F11 / Analysis learning
page render snapshots, typed edits require CLOSED. F10 and Ctrl+P preserved.

Default OFF, H from full Settings, update30min, retention2h, minpairs10. At most
4096compact rows,16MiB requested whole learner, input loan<=2MiB, online<=8MiB.
Earlier128fit labels /128later calibration labels, purged intervals. B0 SHADOW
reference and one frozen C1 candidate. Due ticks coalesce while common later
nonoverlapping H outcomes mature. For H10min, ten pairs need about100min AFTER
sealing, in addition to native/data warm-up. No timer-only promotion, backdating,
retrospective endpoint repair or inherited static admission. Restart loses the
in-memory rows/models; no new persistence or recovery layer was introduced.

Independent Pauli found6issues; all fixed with NEW bounded regressions: exact
current provenance, inner prepared-Arc credit, ordered native arithmetic, sealing
clock, known source loss before maturity and retained credit after OFF. Normal
publication-only supersession/guard contention does not invent source loss.
Final narrow review confirms both later P2s resolved, no further established
findings in scope.42distinct new technical cases; actual app/fixture Clippy,
V2 static guards and strict OpenSpec. One64sample synthetic actual-boundary
cohort p95=85us/p99=115us/online peak3994249B, not Binance/L1000/RSS proof.
Source-bound receipts: audits/evidence/adaptive-models-2026-12-04/. Owned temporary
build artifacts removed after sealing; preserve existing data/caches/V1.

NEXT, only as separately scoped real-evidence work: preregister a real-clock
causal evaluation of the ENTIRE changing procedure against a matched fixed
reference; define missing/generation/serial-dependence handling and finite data
ceiling before capture. Technical screening is SHADOW and not alpha/admission.
Do not restart closed6.A/6.6 proofs, silently change protocol to pass, or activate
Risk/economics/live orders. The static-v1 scheduling feasibility note below stays
historical; its previously pending modeling question is superseded by approval.

---

# V2 continuation — Independent review 6.6 CLOSED; Phase6 OPEN

## Active6.2.2 prerequisite — real-clock feasibility (2026-12-04)

User requests real evidence/6.2.2, SAME Settings/TDD/nonblocking/no base rewrite
or approved-test replay. User chose BTCUSDT10min and then challenged the apparent
multi-day predictor delay/training from past data. Explained inference versus
H10min versus756outcome experiment(127h3m plus native warm-up). A modeling-scope
question is pending: keep live descriptions with B0/B1/C1 validation in parallel,
or review the predictive method first. Do not infer cancellation or approval of
a different model/protocol. No feed/session/campaign has been started.

Read audits/real-evidence-feasibility.md. Preflight only: no local endpoint/saved
Settings; bounded archive metadata examples are artificial clocks/loss fixtures,
not an authenticated real cohort; no raw archive read. Public clock HTTP200
outside sandbox, while sandbox DNS failed (not internal runtime failure).
Existing actual service compiled offline24.41s; no native tests or product edits.

Independent Pauli confirms live-v1 incompatibilities: seal exact microsecond,
bootstrap exact605s actual origin gaps, fixed windows/no spare intended slots,
generation warm-up >slow3600s+cadence5s. Blind multi-day capture is likely futile
for qualification under unchanged v1. Accepted v1 technical proofs remain valid
within their original scope; never rerun them to address this prospective gap.

After modeling clarification, NEXT: preregister distinct live-clock version with
truthful observation/origin clocks+scheduled slot ID/bounded lateness, finite
pre-test sealing gap, explicit missing/epoch/re-warm handling, frozen candidate
allowances/hard acquisition ceiling. Keep H10min/native features/requiredcounts/
thresholds. No backdating/watermark fabrication/tuning until pass. New narrow
collector/scheduler/admission TDD, then actual real cohort;6.2.2 only on accepted
exact artifacts. No corrected protocol/collector/admitted integration is done.
Overall191/226, Phase6 47/48. Four6.6 fixes/prior work remain unchanged. No commit
or tag requested. Owned build/temp artifacts cleaned after the feasibility
receipt; preserve existing data/global caches/V1. Earlier statuses are history.

## Latest frontier — 6.6 CLOSED (2026-12-04)

The user requested completion of the independent phase review with TDD, SAME
complete Settings, nonblocking runtime, no base rewrite or approved-test replay.
Read audits/roadmap-6-review.md and contracts/manifests/roadmap-6-review.md FIRST.
Evidence: audits/evidence/roadmap-6-review-2026-12-03/proofs.json. No commit/tag.

Pauli's authorized READ-ONLY phase review found two P2 defects. Both are fixed:

1. Liquidity metadata compared sequence before resetting changed generation.
   analysis_provider/lineage.rs qualifies the native point, resets its existing
   generation state, then applies unchanged within-generation order checks.
   A new actual-native integration RED exposed the same lower-sequence defect
   in runtime-core/evidence_liquidity.rs. Its ONLY additive change clears
   previous/latest/window/capacity-loss state on generation change. First new
   sample has no difference; actual owner/reader recovers with qualified new
   points. Removing that block restores HEAD source byte-for-byte; no formula
   replacement, collector or source-policy change.
2. Final cache try_lock contention lost failure status/running-marker cleanup.
   book_analysis/composition.rs and composition/commit.rs extend the EXISTING
   suppressed key with fixed status/reason, conservatively charged within8MiB.
   Exact-key replay uses current full Settings/source/fence/enabled/age authority
   outside the cache guard. It never waits/recomputes a failed job/recounts its
   rejection/adds latency samples. No retained result/deep lease or new queue.
   Lost book drafts stay absent; normally committed independent book survives.
   Dropped successes expire and need fresh computation/current validation.

Exactly FOUR production paths above and ONE NEW test file under existing
fixtures/analysis-qualification-proof/tests/review_regressions.rs. Six distinct
new cases pass,0.11s native/724205us owned-process guard,10s execution limit.
Initial native fixture incorrectly assumed a first unready baseline was
qualified; corrected and excluded as sole bug evidence. Correct metadata RED
ran against exact old lineage SHA; actual-native integration RED identified
the lower calculator. New book-preservation RED corrected an interim replay
regression. No approved case/cohort repeated; no old body is pending execution.

Scoped strict Clippy, rustfmt and all five changed Rust files<300 lines; V2
units/architecture/nonwait/stable-kernel/V1 checks, local links, strict OpenSpec
and whitespace pass. Generic runtime skill scripts reference frozen V1 and were
not executed. Read-only independent final review confirms no actionable residual
in the scoped fixes/new regressions; no auditor edits/tests.

Initial200code/fixture identities,14receipt records and20qualification children
verified.197initial sources remain unchanged;202final current source hashes bind
the changed paths/new tests separately. Old timing/memory/host measurements stay
historical, not renewed latency/RSS qualification for changed branches. No live
Binance, raw history, real fit/comparison or new empirical campaign. All receipts
compact; ONLY owned regression target/temp files cleaned. Prior work/data/global
caches/V1/base tagv1.0.0 preserved.

Task6.6 CLOSED. Overall191/226. Phase6 is47/48, OPEN: ONLY6.2.2 is unchecked.
The actual6.5.2 attempt remains INCONCLUSIVE,0eligible real rows supplied; no
real comparison/admission. No technical blocker remains in6.6. NEXT is an
explicit bounded empirical-scope decision: actual applied Settings/causal compact
128Fit/128Cal/500Test observations in166/167/167 blocks, frozen comparison, then
only accepted horizon/feature/artifact versions may connect under6.2.2. No promise
that the study will accept a predictor. Do not silently mark6.2.2 done, retry/
capture until it passes, or start Risk7/Economics8. Alternative descriptive-only
phase closure requires explicit re-scoping. Stop here; await the next request.
Older frontiers below are historical and do not revoke this status.

## Previous frontier — 6.5.3 CLOSED (2026-12-03)

The user requested compatibility, failure isolation and bounded lag/memory with
TDD, the SAME complete Settings and no base rewrite or accepted-test replay.
Completed: new versions/v2/fixtures/analysis-qualification-proof ONLY, plus
contract/scope/audit/roadmap/README/this continuation. No product source, Settings,
service/cache/TUI/wire/dependency manifest or prior test body changed.

Read contracts/analysis-qualification.md, contracts/manifests/analysis-qualification.md
and audits/analysis-qualification.md. Receipts: audits/evidence/
analysis-qualification-2026-12-03/proofs.json. The fixture depends on accepted
analysis-tui-proof LIBRARY, compiling ACTUAL native provider, composition lane,
cache and attachment; dependency tests do not run. All187 prior dependency pins
match, with only the new fixture package added to its OWN lock.

New joins carry the actual current cache/input through payoff/handoff/two trait
consumers and an independent study. SAME complete Settings/original Arcs; no
reduced settings or native formula changes. Consumer budget refusal leaves
current aggregate/fence/ANALYSIS1 envelope unchanged. Advancing native authority
revokes old current delivery while a pending research origin retains its original
point/provenance/role/H. A blocked immutable delivery consumer allows16actual
native/current-cache publications to advance. Contended cache does not partly
commit; recovery replaces coherent state and old root/request leases retire.
No handoff/study is invoked from the online worker by these proofs.

Nine NEW Rust cases:5joins,1latency,2ownership,1telemetry. Existing implementations
passed characterization-first without production changes. One NEW process runner
had missing-module RED ->2GREEN Python cases(normal output, blocked pipe child
killed/reaped after100ms).11distinct new proofs; no approved body/cohort replay.
Initial wrappers bounded compile+test to120s; native groups took0.02–0.10s.
New tools/bounded_run.py starts an owned process group,10s execution deadline,
2s kill/drain allowance. It was applied to the current binary --list ONLY, not
accepted test execution. Compile separately and use this guard for future changed
cases. No old artifact is pending execution.

ONE128-turn L2 join cohort: native fixture advancement + full worker call
p50 88/p95 114/p99 129/max151us; observer projection+encode+decode/round-trip
validation p95 354us; handoff+research capture p95 107us; wall57138us; wire<=5568B.
The raw receipt originally labeled the outer timer worker_*; source/comment/
interpretation renamed to native_plus_worker_* without rerunning or changing
executed timing statements. Treat it as a conservative whole-worker upper bound,
not isolated worker telemetry. Separate telemetry test checks actual cache current/
p50/p95/p99/max forwarding and invariance after consumer work. Dispatch7–19/23us
is INJECTED artificial-clock forwarding/isolation, not OS scheduling delay.
No L1000/live/global/RSS latency renewal is claimed.

Online joined ledger2995458B<8MiB; separate whole research8423052B<16MiB.
An isolated single-thread System allocator process counts successful caller-visible
requested layouts and realloc grow/shrink/injected-null failure. Reset peak keeps
existing live bytes.128consumer lifetimes: baseline==final1046668B, added peak
6260716B<=conservative downstream9000948B. Current cache stays held throughout;
all weak requests/handoffs expire. No stacks/RSS/allocator-internal transient
overlap measured; stack/scratch/codec reserves are separate ledger facts.

Reuse ledger reconciles11accepted receipts and190current code/fixture hashes.
All27latest6.3.3 and16latest6.5.2 sources match. Source match alone does not
automatically establish every old assertion: changed older cache/main/attachment
map to newer6.3.3 compatibility/current-authority proofs; current lane/provider
remain unchanged. Accepted500canonical/500supervision blocked-analysis, L1000
kernels, oldreader/optional/absent wire and algorithm proofs reused, not run.
New16-publication/retirement cases bridge current joins.

Read-only Pauli review clarified failure direction, allocator scope, timing
labels/injected age/codec scope and process deadlines. Final: no actionable
residual findings within scope; no auditor edits/tests or broad base review.
New-fixture all-target strict Clippy, format/new files<300, V2 units/architecture/
analysis nonwait/V1/kernel guards, strict OpenSpec/whitespace pass. Generic runtime
skill scripts reference frozen V1 and were not run; V2 guards used. Existing
unrelated global ceilings unchanged. Compact source-bound evidence sealed; ONLY
owned target/temp artifacts removed. Previous work/data/archives/global caches/V1
preserved. No network, socket bind, fit, statistical campaign, commit or tag.

NEXT6.6 is separately requested phase review; do not start it automatically.
The actual6.5.2 available-cohort attempt is still INCONCLUSIVE: authentic128fit/
128calibration/500held-out chronology and comparison remain missing. No6.2.2
predictive admission, recapture/refit/retry or Risk7/Economics8 activation. Broader
Roadmap6 stays OPEN; no6.5.3 blocker remains. Earlier frontiers are historical.

## Previous frontier — 6.0c / 6.5.2 CLOSED for bounded attempt (2026-12-03)

User explicitly authorized6.5.2 through completion. This supersedes stale
UNAPPROVED notes below. Frozen exact scope: contracts/manifests/
statistical-study.md; public contract/theory/audit statistical-study.md.
The full comparison implementation is done; actual available-cohort attempt
CLOSED INCONCLUSIVE. Real result research/study-b0-b1-c1-2026-12-03.json:
no active runtime.sock/appliedSettings,0eligible real rows supplied, no real
fit/comparison/scores/CI. Metadata inventory64entries hit limit and is NOT
exhaustive; raw archives unread. No defaults/syntheticSettings substituted as
market authority. Authentic128fit/128calibration/500held-out chronology and
comparison remain the empirical gap; this is not predictive validation.

New analysis-contracts/study.rs defines private frozen protocol, roles, records,
counts/metrics/research dispositions. Pure market-analysis/statistical_study.rs
and children capture/fitting/model/reporting/reporting/scores/bootstrap wrap ONE
existingForwardEvaluator, preserve SAMEfullSettings acrossnativeinput/model/report.
Native admission/required-field selection guard freshness/currentwatermark/skew/
provenance/scope; flatfeatures/reasons/scopes/sourceepochs/clocks/predictions only,
no retained native/deep lease. No source/nativeformula/Settings/dependency/
service/cache/TUI/wire or old test rewrite. Existing source changes:2libexport
pairs andONEforward_evaluation.rs moddeclaration to NEWrejection.rs, whose tiny
internalmethod reuses unchanged clock/finalize/censor for rejected inputs.

Fixedprotocol: originstride=SettingsH+cadence,128Fit strides,128laterCal strides,
then166/167/167Test strides. First eligible common128/128, seven models SEALED
aftercal/beforeANYtestorigin; predictionsfreezeatoriginbeforeoutcome. B0zero,
B1four,C1six;4C1diagnostic refits removebook/vol/flow/liquidity onSAMEmask.
Fit-only centeredmeanlossridge1,unpenalizedintercept,populationRMSconditioning,
zerovarscale1,pivoted6normal,nativeexportedcoeff; earlierresidualceilquantiles.
ExistingBaselineArtifact/hashwithadmissionNone; noEstimatorPort/AnalysisSnapshot
orAdmissionIdentity output. FitidentityusesONLYearlierFit rows, calONLYCal.

Matchedprimary500outcomes,166/167/167laterblocks; proper scores/coverage/width/
intervalscore,perblock/nativefast<=slow/>slowcontextstrata,ablationdeltas.
1000fixedseedCIRCULARblock10 bootstrap stratifiedbytimeblock+contiguous exact
stride/ALL3route-generationrun; ANYrun<10 ->UnsupportedDependence. Eachrun
retainsoriginalN withuniformstarts/endcorrection, so noorigin/weight omitted.
Streamonly1000improvement/coverage scalars, not1000x4096matrix.95%ranks25/975;
>=1%improvement,positiveCI,2/3blocks,75-85%coverage acceptance gates. Adequatefail
REJECTED; missingdata/model/numerics/dependence INCONCLUSIVE. ZeroB1lossrejects
withoutrelativegain/CI. Diagnostic variants neverbecomeselectable fromsameholdout.
4096fixedrecords/16MiBWHOLEpeak incltimeline/models/fullSettings/transientnative
leases/2MiBscratch. Borrowoutputs, noeviction/source/queue/worker/I/O/wait/callback.
Batchseal/finish outsidecanonicalpath; noonlineinferenceSLA asserted.

Evidence audits/evidence/statistical-study-2026-12-03/proofs.json.17NEW tests:
initialmissingAPIRED ->6GREEN;6NEWlimitcases; independent3P2 + meanoverflow
reproducedby2NEWintegrationRED and3filteredlibrarycases(2RED1pass). Fixes:
preflightclock/censorseamwithoutadmittinglargeinput; everyrunweighted/supported
circularblocks; compacthashv2 bindsfullSettings/origin+endpointpresence/clocks/
value/phase/state/scopes/reasons/eligibility/sourcepositions; stablepositive
scoremeans.5focusedGREEN;Pauli confirms4fixes/bounds/noresiduals,docsnotmisleading.
Noindependentedits/tests,broadbaseaudit,approvedsuite orcohortreplay.

ONEearlierSYNTHETIC_ONLY756origin measurement(128fit128cal500test): capture
p50 51/p95 70/p99 164/max371us,finish16046us,requested8423052Bunchanged,
nativeleasesreleased. It precededreviewhash/bootstrap/mean/rejection fixes and
wasNOTrepeated; notfinalRSS/livelatency/market/predictiveevidence. Allnewnative
groups<0.4s. StrictscopedClippy withoperatorwire/newlibrary+3newintegration
targets,format/newproduction<300,architecture/units/V1/kernel/nonwait/strictOpenSpec/
whitespace pass. Semantic aliasesfixmeasurementguardwithoutvalueconversionor
guardexception. Existing unrelatedceilingsreferenceworker302/main316/tui560
unchanged;priorreceiptsreused. ONLYownedtarget/temp artifactsremovedafterseal;
previouswork/receipts/runtime data/globalcaches/V1preserved. Nocommit/tag.

NEXT6.5.3 separatelyrequested technicalnew-boundaryqualification. Do not restart
unchanged base/load/live campaigns, re-runacceptedcohorts, enablehistory, fit/
collectautomaticallyorconvertSyntheticresearchacceptancetoactualAdmission.
A future realcohort/comparison is anewboundedattempt withgenuineappliedSettings.
6.2.2 stillrequiresrealpredictiveevidence/trustedadmission. BroaderRoadmap6and
Risk7/Economics8remainOPEN/gated. No6.5.2implementationblocker; empiricalgap
explicitabove. Earlierfrontiersarehistorical;preserveoriginaluncommittedwork.

## Previous frontier — 6.5.1 CLOSED (2026-12-03)

User requested bounded artificial-clock temporal evaluation, TDD, SAME full
Settings, no base rewrite/approved-test replay/runtime block. Done: new
analysis-contracts/evaluation.rs and pure market-analysis/forward_evaluation.rs
+reference.rs/model.rs, two lib exports ONLY. No source/native formula/producer/
Settings/dependency/service/cache/TUI/wire or old test changes. Borrow native
input through existing admit_analysis_inputs; retain compact clocks/scalars only,
release original input/deep/source Arcs. SAME full Settings Arc and optional
original PreparedBaseline remain pinned; internal units stay native.

Plan freezes ordered half-open fit/calibration/test windows. Origin registered
only from reference observed at current established artificial clock; one origin,
checked original+configuredH deadline and role/optional test quantiles never
change. New references may supply endpoint only when ACTUALLY observed by original
deadline. At now>deadline finalize PREVIOUS candidate first; equality observation
can qualify before closure. Endpoint age=deadline-native receive time, <=Settings
decision cadence; preserve all clocks. Missing/stale/invalid/foreign/generation/
route/order failures exclude/censor, not zero/interpolation. Completed/excluded
rows cannot be repaired by late or backdated observations or later losses.

Full label intervals touching/crossing role end are purged; retained test
intervals cannot touch/overlap. One original prepared model can pin only AFTER
calibration/before any test row; exact full Settings, earlier declared artifact
fit/calibration ranges and validity checked. No inference/fit or admission is
added. Supplied research quantiles freeze at test origin; future producer still
must prove they actually came from that model/causally fitted data. Staged label
access uses established clock, not caller's future read timestamp.

Outcome/three pinball losses/mean/80% coverage/width/interval score follow plan2A.
Score overflow preserves valid label with explicit reason. At most4096 fixed
compact rows and16MiB whole evaluator peak including model/full Settings/native
transient leases/reserve; borrowed outputs, no eviction. Capacity stops new
origins but existing rows can mature. No I/O, wall-clock reads, locks, workers,
queues, callbacks, canonical runtime attachment or raw recorder.

Contract/theory/scope/audit: forward-evaluation.md under versions/v2/contracts,
theory,contracts/manifests,audits. Evidence: audits/evidence/
forward-evaluation-2026-12-03/proofs.json.17NEW distinct tests accepted: initial
missingAPI RED ->9GREEN;5NEW model/limit/ownership cases; independent P2 reproduced
by3NEW publication cases(2RED1pass), local qualifier fix ->3GREEN. SAMEbooksequence
keeps price/event/receive; NEWcontextpublication may advance revision/calc/pub
clock. SAMEpublicationrevision cannot change native content. Pauli independently
confirmed resolution/documentation and no actionable residual findings; no edits
or tests. No approved base/model/runtime/source/old suite or cohort replay.

ONE128turn synthetic debug cohort reserved4096slots/retained128rows: p50 31/p95 48/
p99 106/max609us, requested1279156B unchanged; native leases released. Not full
4096row tail/RSS/live/predictive proof. This measurement preceded the identity
comparison fix and was NOT rerun; final structural ownership/capacity unchanged.
Final strict scopedClippy withoperator-wire on all3NEWtargets, default test
builds/feature compile-only, format/new production<300(100/213/160/85), architecture/
units/V1/stablekernel/nonwait/strictOpenSpec/whitespace pass. Existing unrelated
referenceworker302/runtimemain316/consoletui560 ceilings unchanged, prior receipt
reused. Narrow test-only duplicate_mod allowance reuses private fixtures read-only;
no production guard relaxed. ONLY owned target/temp artifacts removed after source-
bound evidence sealing. No commit/tag, capture, network, socket, fitting or study.

NEXT:6.5.2 is still separately UNAPPROVED with6.0c; no statistical campaign or
predictive6.2.2 activation.6.5.3 remains the separately requested technical boundary
qualification; reuse accepted compatibility/base/load proofs, test only newly
changed/unproven seams. Do not silently bypass study approval or declare all6
complete. BroaderRoadmap6 and future7/8 stay OPEN/gated. No6.5.1 blocker remains.
Older frontiers below are historical; preserve original uncommitted work andV1.

## Previous frontier — 6.4.2 CLOSED (2026-12-03)

User requested contract of delivery to Economics/Risk with TDD, SAME complete
Settings, no runtime block/base rewrite/approved-suite rerun. Exact task is PIN
future7/8 handoff, not implement their engines. Done: analysis-contracts/handoff.rs
(new request/read-only AnalysisHandoffPort/negative-only restrictions), pure
market-analysis/handoff.rs private immutable implementation and validation.rs,
plus two lib exports ONLY. New tests analysis_handoff.rs/handoff_limits.rs and
handoff_common. No existing production body, native producer/formula, model,
Settings, dependency, service/composition/cache/TUI/wire or old test change.

Original request/source/payoff/input/section/full Settings Arcs remain EXACT.
Both future consumers can share the SAME Arc<dyn AnalysisHandoffPort>. Existing
validate_explanation/thesis/opportunity/current-owner qualification and payoff
validation are reused. Whole root/section graph, supplied intent input, both
assessment clocks, earliest original expiry and current request/config/source/
model/vector are rechecked at construction/reuse. Root byte counter is verified
against guard-recomputed explanation ownership; root/payoff/request/snapshot+
4KiB reserve fit the SAME8MiB caller remainder. No copied features/Settings,
renewed expiry, extra pool or drop/truncation of source coverage.

Analysis entry authority is ONLY NotGranted; Risk status is ONLY
RequiresIndependentAssessment. These are absence/requirements, not performed
Risk checks or a permanent veto. A negative-only externally supplied Economics
limitation maps to compatibility restrictions: Unavailable ->WATCH/NO_TRADE;
Insufficient ->NO_TRADE. No positive/Approved/Enter state, economic numeric result,
cost calculation, Risk veto/sizing, final Decision or order exists. The classifier
is NOT inferred from direction, quantiles or configured fees and NOT stored as
completed economic evaluation. Future independent owners/final Decision retain
their own authority; continuous position protection never waits for this packet.

Contract/scope/audit: analysis-handoff.md under versions/v2/contracts,
contracts/manifests/audits. Evidence:
audits/evidence/analysis-handoff-2026-12-03/proofs.json.13NEW distinct tests pass:
initial missingAPI RED ->10GREEN, then3NEW coupling/limit cases. Positive thesis
with missing economics and positive q50 with insufficient economics preserve
evidence but grant no entry/Risk approval. Same-object fanout, original identity,
whole graph/drop/source/clock/schema/budget/model failures, exact payoff-intent
input and earlier payoff expiry all covered. Pauli read-only design review and
implementation review: no actionable findings; no edits/independent tests/base
review. Accepted private fixtures reused with narrow test-only duplicate_mod
allowance; no old source/model/payoff/runtime/transport suite or cohort rerun.

ONE128turn new pure delivery preparation+reuse cohort: p50 74/p95 119/p99 159/
max168us, wall9500us, requested571189B; original source/input Arc counts unchanged.
Synthetic debug metadata validation only, not live runtime/RSS or Risk latency.
No I/O, lock/wait, thread/queue, port invocation or canonical callback. Send+Sync
alone is not the nonblocking guarantee; actual implementation is bounded/pure.
Strict scopedClippy/default pure andoperator-wire compile, format/new production
<300 (79/66/74), architecture/units/V1/stablekernel/nonwait/strictOpenSpec accepted.
Existing global debt referenceworker302/runtime main316/console tui560 unchanged;
prior source-bound receipt reused, no unrelated repair or guard weakening.
Compact evidence retained; ONLY owned target/temp artifacts cleaned. No source/
network/socket campaign, recording, fit, statistical study, commit or tag.

NEXT6.5.1: compact artificial-clock forward evaluation for mature labels, future
leakage, overlapping-label purge and fit/calibration/test chronology. This is a
bounded technical module, NOT permission for a raw archive, live collection,
fitting or6.5.2 statistical campaign.6.0c remains separately UNAPPROVED;
predictive6.2.2 and future7/8 engines keep their gates. Roadmap6 stays OPEN;
no6.4.2 blocker remains. Preserve pipeline/Settings identity/accepted source,
base/model/runtime/transport proofs; do not rebuild cleaned accepted targets.
Older frontier notes below are historical.

## Previous frontier — 6.4.1 CLOSED (2026-12-03)

User requested authority of target/stop/timeout and first-passage limits with
TDD, SAME complete Settings, no runtime blocking/base rewrite/approved-suite
replay. Exact task is SPECIFY authority, not implement a new path or cost model.
Done: new pure analysis-contracts/payoff.rs +payoff/reference.rs/validation.rs,
lib export ONLY. New consumer tests market-analysis/tests/payoff_authority.rs,
payoff_limits.rs/payoff_common. No existing production body, native producer/
formula, Settings, model, service/composition/cache/TUI/wire/dependency/old test
is changed. Existing active TUI/range remains correct and unavailable as before.

BarrierRequest explicitly supplies hypothetical side/reference/native bps
distances/version/H/originalinput/expiry. Private checked BarrierIntent retains
EXACT request/input/SAME full Settings Arcs and borrows original native midpoint/
source; no price/midpoint/feature conversion or barrier-selection rule. Shared
construction/reuse check validates current source/config/identity/provenance,
causal clocks, finite positive geometry/positive-price domain, configured H,
original checked origin+H deadline and separate reference expiry. New reads
cannot renew the lease or infer a realized timeout from expiry. Intent is NOT an
executable plan; callers' distance-selection provenance is not proven here.

Private PayoffAuthoritySnapshot is unavailable-only with three independent named
missing gates: admitted path/first-exit model, conditional executable payoff and
complete execution costs. Valid endpoint quantiles ->TerminalRangeOnly; configured
fees do not clear costs. Existing OpportunitySnapshot/originalvector/manifest
validation is reused, with exact input/origin/H matching intent. No retained
terminal/result/model lease or numerical probability/payoff/utility/Ready payload.
Terminal state/reason are assessment-time diagnostics only, not a current forecast
lease. A valid intent can retain original native input for audit under the SAME
8MiB caller remainder;4KiB scratch and conservative combined terminal-validation
peak are counted. Even the small no-intent missing report must fit. No I/O,
lock/thread/queue/scheduler/history/training/canonical callback is added.

Contract/theory/scope/audit: payoff-authority.md under versions/v2/contracts,
theory, contracts/manifests and audits. Evidence:
audits/evidence/payoff-authority-2026-12-03/proofs.json.13NEW distinct finite tests
accepted: initial missingAPI RED ->10GREEN, then3NEW limit cases for same-endpoint/
same-extrema different-order witnesses, overflow/referenceclock and substituted
originalinput. Original helper extraction is mechanical and reads H from the
full Settings. Old fixtures are reused read-only with a narrow test-only
Clippyduplicate_mod allowance for existing private visibility, not a production
exception. Read-only Pauli design/implementation audit: no actionable findings,
no edits/independent tests or broad base review. No old suite/cohort rerun.

ONE128turn new-contract debug cohort: p50 7/p95 15/p99 35/max44us, wall1173us,
requested8247B; original input/terminal Arc counts unchanged. Synthetic contract
only, not runtime RSS, live latency or predictive evidence. Scoped strictClippy,
default pure +operator-wire consumer compile, formatting/new production<300,
architecture/units/V1/stablekernel/nonwait and strictOpenSpec accepted. Existing
referenceworker302/runtime main316/console tui560 filelength debt unchanged;
reuse prior receipt/source hashes, no unrelated fixes/guard relaxation. Compact
source-bound evidence retained; ONLY owned target/temp files cleaned. No network,
Binance/socket/source campaign, raw recording, model fit or6.0c study. No commit/tag.

NEXT6.4.2 pins later7/8 handoff: positive description/terminal direction with missing
or poor net economics cannot authorize entry. Do not implement fees/slippage/
impact engine, Risk veto/sizing/Decision/order or a path model in this contract
handoff.6.2.2 still requires6.5 empirical admission and separately UNAPPROVED6.0c
study. BroaderRoadmap6 OPEN; no6.4.1 blocker remains. Preserve existing pipeline,
Settings/object identity, accepted proofs and active source acquisition.
Older frontier notes below are historical. Do not rebuild cleaned accepted proofs.

## Previous frontier — 6.3.3 CLOSED (2026-12-03)

User requested TUI attachment via EXISTING connection with TDD, same complete
Settings, no runtime block/base rewrite/repeated accepted suites. Done: optional
sections.assessment embeds existing ExplanationView plus copied upstream timing/
bytes/status in ONE ANALYSIS1 response. Old omitted section/book-only readers
and strict SNAPSHOT are preserved. Current model range remains NOT_ADMITTED.
No collector, native metric/formula/Settings schema, source API, model, worker,
cache, queue, poll schedule, socket or live trading is added.

Runtime: small book_analysis/attachment.rs reads cache.analytical undertry_lock,
releases guard before projection/serialization, postchecks SAME full Settings Arc,
canonical source/current native-loss fence/clock/canonical freshness/expiry.
Operatorrespond/main pass existing native reader and attach both sections to ONE
response. cache.rs only removes now-used port's temporary dead-code annotation.
Native producer/calculators/composition and accepted contracts remain unchanged.

Console: actual BookControls stores one complete envelope, borrows old/new views,
records monotonic request START for conservative display-lease checks. Applied
Settings/session/gen/expiry or failed ordinary receipt hides retained numbers.
No domain state is derived/reconstructed. New analysis_view/format and
analysis_display modules render supplied values/units/reasons and upstream
percentiles. Existing100ms/65536B query path/deadline stays in place. Default
Analysis page5 is summary,6 evidence,0..4 preserved book pages; [/ ] cycles7.
Press6 in TUI; SettingsF10/Apply/session/CtrlP retain old authority. Existing editor
service/console tasks already enable roadmap-6-analysis; restart to load changes.

Contract/scope/audit: analysis-tui-attachment.md under versions/v2/contracts,
contracts/manifests and audits. Evidence:
audits/evidence/analysis-tui-attachment-2026-12-03/proofs.json.15NEW distinct tests
accepted, with initial missing API/module and controller helper RED. Pauli3findings
reproduced by focused actual3RED: canonical freshness crossing during projection,
replaced canonical header gen/seq, and actual80x24 App's50x16 content clipping.
Fixes: canonical age recheck; qualified Context/Liquidity header bindings (Flow's
owner epoch independent); short chrome and six one-line value-or-native-reason
rows, explicit min40x15 content resize fallback. All3GREEN and independently
confirmed; no residual for those findings. No independent tests/edits.

Normal/compact/short screen texts retained for150x36,72x32,44x27,50x16. ONE128turn
publication+JSON+TestBackend debug cohort measured p50 1490/p95 1996/p99 2354/
max8375us, wall207260us, response<=5568B, original input Arc count3 unchanged.
This is observer cost, not live/global/canonical latency or RSS. After concrete
layout/header fixes only affected NEW screens/protocol checks repeated; no old
approved source/base/book/model/transport suite or prior cohort rerun. No network,
Binance campaign, fitting, recorder/raw history, blocking socket test or sleep.

Optional console/service strictClippy, default builds and newfixture all-target
Clippy pass offline. Scoped format/production ceilings, architecture/units/V1/
stablekernel/nonwait/strictOpenSpec pass. Existing global filelength debt remains:
referenceworker302, runtime main316, console tui560. main/tui have NO line growth;
no unrelated fix or guard weakening. Compact source-bound receipts retained and
ONLY owned target/temp artifacts cleaned. Prior work/data/evidence preserved;
no commit/tag requested/created. Do not rebuild/rerun cleaned accepted proofs.

NEXT6.4.1: specify target/stop/timeout estimate authority and first-passage limits,
separate from endpoint quantiles. Then6.4.2 pins later7/8 economics/Risk handoff;
no endpoint quantile becomes a hit probability, fee model or order action.6.2.2
still needs6.5 empirical admission and separately UNAPPROVED6.0c study. Broader
Roadmap6 OPEN; no6.3.3 blocker. Older notes below are historical.

## Previous frontier — 6.3.2 CLOSED (2026-12-03)

User requested integration in existing processing/cache with TDD, SAME full
Settings snapshot, no canonical block/base rewrite/repeated approved suites.
Done: existing v2-analysis worker/LaneCache now compose accepted native selection,
descriptive thesis, numeric-free NotAdmitted opportunity and explanation. No new
socket/source/thread/queue/collector/archive/model selector. Default remains OFF
under existing book_analysis.enabled. Original input/thesis/explanation/Settings
Arcs are shared. Native publications are unchanged; a bounded metadata reader is
wired to the EXISTING evidence owner, with immediate producer loss revocation.

New aggregate modules/exports in analysis-contracts and market-analysis; new
runtime-service analysis_provider/{budget,lineage,owner}, book_analysis/{cache,
composition,composition/commit,lane/staging}. Thin existing evidence pipeline/
worker/startup and analysis startup hooks. Existing process_command/start bodies
mechanically extracted into private child files; same signatures/native behavior.
Actual context cadence/gen/sequence/region; actual accepted flow ID + independent
owner epoch; actual accepted liquidity pair + generation. Conservative retained-
history certificates warm after config/loss/source changes; no invented socket
generation. Same full Settings pointer everywhere; native base/calculators untouched.

One latest pending publication, one running job, ONE joint cache commit.20ms total
job deadline and exact current settings/canonical-source/native-loss fence/time
checks; identical failed revisions cannot revive. Existing8MiB budget retained:
book ownership/reserves +1MiB provider overlap + result. Complete Settings128KiB
and native copy128KiB/64metrics-per-family guard BEFORE clone. Unsupported capacity
refuses only this surface, without truncating canonical depth. Combined budget
refusal releases analyzer/cache state. Cache has bounded64-sample total latency,
provider dispatch age, bytes/coalescing/rejection; typed analytical() returns SAME
current aggregate Arc. It is ready for next UI slice, currently intentionally unused
by UI; existing book view and controls persist.

Contract/scope/report: analysis-composition.md under versions/v2/contracts,
contracts/manifests and audits. Compact receipts:
audits/evidence/analysis-composition-2026-12-03/proofs.json.13NEW distinct tests
accepted. Initial missingAPI RED; first-delta fixture fixed (native rule correct);
late duplicate revival RED/GREEN; new allocation guard RED/GREEN. Pauli3findings
had focused RED/GREEN and confirmed fixes: stale-generation liquidity; live book
fields during staging; excess book ownership with zero remainder. No residual for
these findings. Only affected new positive case rerun; no old approved suite.

Actual runtime processed500 events and500 supervision ticks with analytical work
blocked. New boundary128-turn debug L2 cohort p50 58/p95 66/p99 72/max102us,
wall15349us; requested total2417550B. Synthetic integration only, not live/global
latency/RSS. Old full-depth proof reused; production canonical depth unchanged.
Optional service strictClippy, defaultservice compile and old consumer compile-only,
architecture/units/V1/stable-kernel/dependency/nonwait, scopedformat/ceilings and
strictOpenSpec accepted. Global filelength guard still reports existing main314
(now316 thin wiring), untouched referenceworker302/tui560; not silently fixed or
exempted. Changed evidence modules were mechanically split below300. Compact
receipts retained; ONLY owned target/temp files cleaned after sealing. No commit/tag.

NEXT6.3.3 MUST attach cached thesis/explanation/range-unavailable/status/lag in
readable narrow/wide views via SAME ANALYSIS1/runtime.sock/TUI and typed current
cache port. Preserve old readers and Settings/Apply/session/Ctrl+P. Do not create
new schedulers/sources or calculate metrics in the renderer. No numerical forecast
is active:6.2.2 still depends on6.5 and separately UNAPPROVED6.0c study. No6.3.2
blocker remains; Roadmap6 OPEN. Do not rebuild/rerun cleaned accepted proofs.
Older notes below are historical, not the current next task.

## Previous frontier — 6.3.1 CLOSED (2026-12-03)

User requested explanation/reasons with TDD, same full Settings and no runtime
block/base rewrite/repeated approved suites. New contract/codes/operator DTO/
codec/coherence/projection under analysis-contracts; new pure mapper/guard under
market-analysis. Exports and forwarding EXISTING operator-wire feature only;
no new package/dependency/flag/connection. New tests analysis_explanation.rs and
explanation_common fixture use existing producer APIs read-only. All prior
uncommitted implementation/tests/evidence remain unchanged except planned
exports/feature forwarding and current planning/README frontier.

Six fixed rows preserve support/conflict/zero/independent/context/missing native
reasons and English text. Exact original input/qualified thesis/opportunity/full
Settings Arcs and actual available model/version remain referenced. No market
calculation, attribution, confidence, count-as-probability or actions. Required
common-input/scope checks prevent mixed bundles; section failure is explicit
while independent qualified sections survive. Future rendering does not calculate.

Exact contract/scope/theory/audit: analysis-explanation.md under versions/v2/
contracts, contracts/manifests, theory and audits. Evidence:
audits/evidence/analysis-explanation-2026-12-03/proofs.json. Ten NEW distinct tests
accepted across finite slices: initial missingAPI RED ->8 GREEN; static units RED
required canonical MeasurementUnit in new DTO ->affected wire GREEN only;2 new
focused RED regressions reproduced3 audit findings (clock lower bound, header/row
contradiction, unavailable required input under Available model). Cache/wire fixes
->2 GREEN plus affected positive wire proof only. Pauli confirmed all3 resolved;
no residual, no independent tests. No approved base/book/estimator/thesis/
opportunity/source/recorder suite rerun. No network/capture/study/sleep.

One unchanged-mapper cohort2,000 turns: p50 18us/p95 25us/p99 27us/max58us,
wall39597us, requested ownership597556B including512KiB codec/projection scratch.
Stable retained thesis Arc count; synthetic debug boundary only, not live/global
latency or RSS. No I/O/lock/thread/queue/history/canonical callback.32KiB fixed-six
operator DTO preserves exact numeric bits, closed units and source/scope/model
references; never reconstructs Settings/domain authority. No global parser feature
changed. Strict scoped Clippy, current architecture/units/V1/stable-kernel/
dependency, format/production ceilings, OpenSpec/whitespace accepted. Compact
receipts sealed; ONLY owned target/temp files cleaned. Accepted evidence retained.

NEXT6.3.2 MUST extend the existing default-disabled book analysis lane/cache and
provide real owner bindings/current-result checks; no second scheduler, socket,
collector or base rewrite. Then6.3.3 attaches optional explanation/range view via
SAME ANALYSIS1/TUI, preserving current controls/old readers.6.2.2 still needs6.5
empirical admission and separately UNAPPROVED6.0c study. No predictive activation,
training or source campaign authorized by this closure. No6.3.1 blocker remains;
Roadmap6 OPEN. No commits requested/created. Do not rebuild/rerun cleaned accepted
proofs. Older frontier notes below are historical, not the current next task.

## Previous frontier — 6.2.1 CLOSED (2026-12-03)

Operator requested horizon-specific opportunity contract/unavailable path with
TDD, same complete Settings and no runtime block/base rewrite/old suite rerun.
New source ONLY analysis-contracts/src/opportunity.rs, opportunity/validation.rs,
opportunity/memory.rs and lib exports. New consumer tests ONLY
market-analysis/tests/opportunity_contract.rs; reused estimator_common read-only.
No existing implementation/test/dependency/Settings/collector/base/service/TUI/
worker/socket change. Prior uncommitted6.1.4/6.1.5 work/evidence is preserved.

Private immutable OpportunitySnapshot wraps ALREADY supplied accepted result,
exact original vector/result/full Settings Arcs, typed elapsed H vs NextTick,
unchanged native q10/q50/q90 and original expiry. Uncertainty is nominal central
80% interval mass, not per-case profit/hit probability. Endpoint is input origin
+H, never assembly+H. Shared construction/reuse checks qualify actual required
owner validity/generation/watermark, causal origin, identity and remaining same
8MiB ownership. Invalid/unadmitted/advisory/missing candidates become explicit
Unavailable without numbers or rejected-result/history lease. Even the small
failure must fit its budget or return Capacity. No fallback/fit/selector/action.

Contract/manifest/theory/audit: horizon-opportunity.md under versions/v2/contracts,
contracts/manifests, theory and audits. Evidence:
audits/evidence/horizon-opportunity-2026-12-03/proofs.json. Initial missingAPI RED;
9 NEW integration/contract tests passed once. B0/B1/C1 fixture uses existing APIs,
not rerunning their suites. Pauli read-only review: no actionable findings, no
independent test execution. Scoped strict all-target Clippy, current static
architecture/units/V1/stable-kernel/dependency, format/file ceilings, strict
OpenSpec and whitespace pass. No network/capture/sleep/statistical campaign.

Single2,000-turn debug cohort: p50 9us / p95 14us / p99 21us / max633us,
wall21581us, requested ownership39633B; original source Arc count unchanged.
Synthetic new-boundary fixture only, not live/global latency or process RSS.
No canonical callback, I/O/lock/thread/queue/history added. Source-bound compact
receipts sealed; ONLY owned target/temp files cleaned. Accepted proofs preserved.

NEXT ungated technical slice is6.3.1 deterministic explanation mapping.
6.2.2 remains DEFERRED until6.5 horizon-specific empirical admission;6.0c separate
study approval remains UNAPPROVED. No code/report completion authorizes fitting,
source campaign or predictor activation. Later6.3 MUST reuse existing worker/
cache/ANALYSIS1, actual source-owner bindings and same complete Settings/current
result checks. Service/TUI is unchanged. No6.2.1 blocker remains; Roadmap6 OPEN.
No commits requested/created this turn. Do not rebuild/rerun cleaned approved
proofs. Older frontier notes below are historical, not the current next task.

## Previous frontier — 6.1.5 CLOSED (2026-12-03)

Operator requested thesis/support/conflict/invalidation to completion, TDD, same
full Settings, no canonical blocking or base rewrite/repeated approved suites.
Implemented analysis-contracts/src/thesis.rs and market-analysis/src/thesis.rs,
thesis/validity.rs with export lines only; new tests/descriptive_thesis.rs.
Existing native admission is reused unchanged. New shared admit_current qualifies
exact owner watermarks at construction AND reuse. Support/conflict uses only
book/flow signs; measured zero differs from missing. Spread/liquidity/fast/slow
volatility remain native context, never extra votes or a structural direction.
The original input and complete applied Settings Arcs remain shared. Versioned
policy/horizon, per-reading/common expiry and named current-source/scope/time
invalidation are exposed. Maximum ADVISORY; no confidence/forecast/action field.

Exact contract/manifest/theory/audit: descriptive-thesis.md under contracts,
contracts/manifests, theory and audits within versions/v2. Evidence:
audits/evidence/descriptive-thesis-2026-12-03/proofs.json. Nine NEW tests accepted;
initial missing-API RED and focused current-watermark RED are retained. Read-only
Pauli finding (construction could immediately fail reuse on N vs N+1) resolved
and confirmed. No approved base/book/estimator/source suite rerun. The updated
new module was rerun only after that actual production change. A later Clippy
Boolean-collapse style fix did not trigger another behavior execution.

Final cohort: 2,000 assessments, p50 9us / p95 21us / p99 23us / max 62us,
wall 23920us, requested ownership 37273B, stable input Arc count. Synthetic debug
fixture only; not live/full-pipeline latency or RSS. Pure bounded six-slot mapping,
no I/O/lock/thread/queue/sleep/history. Strict scoped Clippy, current static
architecture/units/V1/stable-kernel, format/ceiling/OpenSpec/whitespace accepted.
Compact source-bound receipts sealed; ONLY owned target/temp logs cleaned.

NEXT is 6.2.1 horizon-specific opportunity contract and unavailable path. Do not
rebuild or rerun accepted cleaned proofs. Later 6.3 MUST reuse existing worker/
cache/ANALYSIS1 with actual owner bindings/current-result checks and the complete
Settings; no per-module connection or base rewrite. The service/TUI is unchanged
by 6.1.5. Statistical 6.0c is UNAPPROVED; no fitting/market campaign/admission/
trading is implied. Broader Roadmap 6 remains OPEN. No 6.1.5 blocker remains.
Prior uncommitted 6.1.4 implementation/evidence is preserved; no commits requested
or created this turn. Older frontier notes below are historical.

## Previous frontier — 6.1.4 CLOSED (2026-12-03)

User explicitly requested B0/B1/C1 and artifact loading to completion, TDD,
same Settings and no canonical blocking/rewrite/old test replay. Delivered:
- Native artifact/load contracts and a readonly vector-validation delegate in
  analysis-contracts; existing result/input checks remain authoritative.
- market-analysis baseline_artifact/hash/memory and baseline_estimator: immutable
  artifact, SHA256 content/fit identity, native coefficients, cached residual
  offsets, same full Settings and exact original request Arc. No fit/sort online.
- model-artifacts: bounded strict JSON/bit-exact coefficient parse; one optional
  lazy persistent worker and one load/result slot; nonwaiting poll/drop,500ms
  budget and2MiB reserve under the caller's same8MiB remainder. Idle reserve320KiB.
  Ready results retain the slot until consumed/dropped. A stuck OS read cannot
  be forcibly cancelled; the single slot stays held with no replacement thread.

Exact contract/manifest: contracts/baseline-estimators.md and manifests/
baseline-estimators.md within versions/v2/contracts. Report/evidence:
audits/baseline-estimators.md and evidence/baseline-estimators-2026-12-03/proofs.json.
16 distinct NEW tests accepted; no approved base/book/live/recorder suite run.
2000-turn final inference fixture p50=6us,p95=9us,p99=13us,max36us,wall15538us;
prepared3516B,input36993B. Loader reader blocked while canonical/supervision500/
500 progressed; final fixture3674us. Not a live/whole-pipeline/RSS guarantee.
Strict Clippy, affected production book attachment compile only, units/V1/
stable-kernel/dependency/format/OpenSpec gates. Scoped independent domain review
had no actionable issue; adapter pre-deserialization memory finding resolved and
confirmed. Owned target/log artifacts cleaned after compact sealing. No trained
artifact, model setting, active predictor, service/TUI wiring or new data source.

NEXT is6.1.5 descriptive thesis, then existing explanation/evaluation/integration
order.6.3 MUST extend the existing worker/cache/ANALYSIS1, provide actual missing
source-owner bindings and validate CLOSED-session model selection. No per-model
socket/poller or private mutable selector.6.0c study remains UNAPPROVED; technical
Accepted fixtures are NOT actual empirical model admission. No blocker remains
for6.1.4. Wider Roadmap6 remains OPEN. Do not rebuild cleaned accepted proofs.
The earlier6.1.1–6.1.3 frontier below is historical, not the next work order.

## Latest frontier — 6.1.1–6.1.3 CLOSED (2026-12-03)

User requested small English/no-scope commits BEFORE continuing.17 commits
3ffa091..c27c7c2 captured the prior completed book work/research/planning/evidence.
This slice then completed native baseline contracts/admission/selection without
changing any acquisition/base/book formula, Settings schema, service/TUI or socket.
Exact new contract: contracts/baseline-input-selection.md. Report/evidence:
audits/baseline-input-selection.md and evidence/baseline-input-2026-12-03/proofs.json.

Implemented: analysis-contracts baseline/input/model/result/retention modules;
market-analysis input_admission/context/evidence and baseline_selection. One full
AnalysisInputView retains native snapshots + SAME complete Settings Arc. Exact
B1 four/C1 six selection, B0 reference; current source-local watermarks/freshness,
independent absent reasons, declared scopes/units, no conversions; total required
receipt span <=configured skew. Estimator port/results retain the original request
Arc and require matching ACCEPTED admission for ANY numerical forecast, including
Advisory. No estimator algorithm, fitting or predictive activation exists yet.

Legacy native snapshots lack some generation/previous-pair metadata. Real owner
bindings are mandatory; no current-socket generation is invented. MissingProvenance
is expected until future outer6.3 read binding supplies actual lineage. Do not
rewrite collection to conceal this limitation. The existing channel/lane/cache
is the required extension point for ALL future6 publications.

Proofs:20 new checks (7 contract,12 admission/selection,1 native conformance),
strict all-target Clippy for the two packages, actual book-attachment fixture
compile only, format/units/V1/stable-kernel/dependency/OpenSpec gates.721 native
fixture samples in12183us; requested retained bytes38203 with32KiB reserve, NOT
process RSS/live latency. Five scoped audit findings resolved and confirmed.
First native gap was a synthetic snapshot-overlap fixture issue; base untouched.
Owned temporary target/logs are removed after proof sealing. No old approved
suite/live/recorder campaign rerun. Do not rebuild these checks just because
binaries were cleaned; rerun only a new/invalidated boundary.

NEXT is6.1.4, then6.1.5, per canonical roadmap. Freeze its narrow manifest and
write bounded synthetic estimator/artifact proofs first.6.0c remains UNAPPROVED;
no statistical fit/calibration/capture study starts automatically. No block remains
on the three requested tasks. Whole Roadmap6 stays OPEN. The earlier book/frontier
record below is historical; do not execute its old6.1.1–6.1.3 NEXT instruction.

## Active frontier — book extension CLOSED24/24 (2026-12-03)

The six requested6.B6.1..6.B7.3 tasks are CLOSED. Read the canonical roadmap,
roadmap-6-book-attachment.md and evidence/book-attachment-2026-12-03/proofs.json.
Initial accepted kernels/Settings proofs remain in roadmap-6-book-kernel.md;
DO NOT rebuild/retest them just because owned binaries were cleaned.

What is delivered:
- analysis-contracts: BookAnalysisSnapshot, unified optional ANALYSIS1 envelope,
  external typed policy edits, exact region/window/unit feature-selection contract.
- market-analysis: five descriptive calculators/cache and strict typed selector.
- runtime-service/book_analysis: ONE off-path worker, ONE latest-only cache,
  source scalar accessor, nonwaiting publication/admission and dispatcher.
- console: panel6 with five pages and SettingsF10; existing Apply/Ctrl+P/session
  remain. Editor launch tasks enable roadmap-6-analysis (includes5E).
- All internal modules retain the SAME complete Settings Arc. External control
  prepares bounded book fields off the root lock and Apply validates/persists ALL.
- 8MiB requested-ownership gate; failure/deadline/source/config reasons; no late
  duplicate revival, no temporal retention after partial panic, memory precedence.

Protocol is fixed in contracts/analysis-channel.md: extend ONE envelope/dispatcher
on runtime.sock for ALL future6 operator sections. No per-module socket/poller.
Internal predictor port returns the SAME typed Arc; no operator JSON/config DTO
is an internal module authority. Policies remain CLOSED-only, default disabled.

Proof frontier: new native channel check PASS (sandbox EPERM was environmental;
exact host retry passed); new layouts/selection/memory/fault checks PASS; final
feature all-target strictClippy and default compile PASS; architecture/units/V1/
stable-kernel guards PASS. L1000 finite cohort:1400 measured calls, p50=411us,
p95=603us,p99=651us,max691us,owned high991824B,16 ready sampled anchors;
1450 canonical/supervision ticks with blocked observer. This is finite fixture
qualification, not a live-Binance latency guarantee. Independent four findings
resolved. Failed initial readiness cohort and focused REDs remain documented.
Owned /tmp build/log artifacts are cleaned after compact proof sealing.

NEXT, without repeating acquisition/base/kernel proofs:
1. Complete pending estimator/model/admission portions6.1.1/6.1.2; book-only
   contracts/admission are complete. Reuse the six defined native inputs.
2. Then6.1.3/6.1.4 reuse-only selection and replaceable B0/B1/C1 code under the
   existing roadmap order, same full Settings and nonblocking rules. This is not
   permission for fitting/capture;6.0c still requires explicit finite study approval.
3. Prospective five-family hypotheses and ACCEPTED/REJECTED/INCONCLUSIVE gates
   are frozen in contracts/book-predictor-extension.md. No automatic predictor
   expansion, outcome-selected holdout reuse, Risk/order path or raw archive.

No blocker remains for the requested six tasks. Whole Roadmap6 is NOT complete.
All older planning-only frontier notes below are historical, not current work order.

## Latest clarification: all five book modules planned (2026-12-03)

Read versions/v2/contracts/order-book-analysis-plan.md and canonical roadmap
before continuing. All five are now Roadmap6 scope: profile, imbalance,
concentrations/gaps, sampled absolute-price persistence and fixed-region
depletion/recovery. Exact formulas/units/coverage, full-Arc proposed Settings,
numeric RED/GREEN cases, bounded state/work, TUI and predictor contracts are there.
Execute 6.0 -> 6.1.1/6.1.2 -> 6.B0..6.B7 sequentially -> baseline/evaluation.
Do not treat the older blanket depth-band deferral below as current scope.
All implementation tasks remain unchecked and 6.0b/6.0c approval is pending;
this request is planning. Five research/planning tasks are documented complete.
B0/B1/C1 still uses six inputs. Later book-family studies are separately frozen,
bounded and validated on fresh chronology; no automatic predictor-input expansion.
V1/base code, live sources, current Settings schema and accepted proofs are intact.

## Closed Roadmap6 calculation scope (2026-12-03)

Layer-plan section 2A fixes six reused inputs: spread, latest depth imbalance,
fast/slow volatility, executed buy/sell imbalance and latest-pair quote liquidity
change. New analysis outputs: input admission, descriptive sign agreement/conflict,
B0/B1/C1 return center and calibrated q10/q50/q90 at H, reasons and delayed
pinball/interval evaluation. Exact formulas/endpoint semantics are in that section.
No additional predictor, structural regime classifier, target/stop hit chance,
unit conversion or base rewrite is authorized. Five research/planning tasks
are documented complete; implementation decision 6.0b remains pending.

## Future portability clarification (2026-12-03)

Additional operator requirement: metric interfaces must be explicit individually.
Read versions/v2/contracts/analysis-metric-interfaces.md: all 11 observation IDs,
30 evidence scalars, context fields and separate quality, including required
identity/formula/unit/window/scope/owner/quality/missing semantics. This is a
documentation inventory/contract, not a new universal metric API. 6.0 must map
actual metadata/read-port gaps; 6.1.1 remains gated before source implementation.
Do not alias Ratio/bps, populations, latest-pair/rolling values or fill missing with zero.

Alternative markets/providers are deferred, not current implementation. The
operator wants the current system validated first. Canonical roadmap and the
Roadmap6 layer plan now require stable semantic interfaces so a future lower
adapter can be replaced without rewriting analysis/decision consumers. No new
connector/framework/source refactor is authorized. Preserve capability/quality,
units/clocks/provenance and reader contracts; revalidate any model per market.
Deferred tasks F.1–F.5 are parked future work, not the next apply batch. Existing
Roadmap6 implementation-approval gate remains pending.

## Current request: Roadmap6 research/planning only (2026-12-02)

The operator requested a research report and revised6 plan BEFORE deciding
whether to implement. Base tagv1.0.0/44fa177a and all production code are unchanged.
Read versions/v2/research/roadmap-6-analysis-research.md and
versions/v2/contracts/roadmap-6-analysis-plan.md, then the updated canonical
roadmap and existing rebuild-headless-market-workstation artifacts. Corrected6.0
is an unchecked read-only seam audit, never runtime/lock replacement. Five report/
planning tasks are checked; 6.0b implementation decision is PENDING. Do not run
apply, create crates, fit models, start a campaign or repeat previous proofs.
Strict OpenSpec/local links pass; independent document review accepts the plan
for operator review with the ablation-selection correction. Await the user's
decision on named slices and budgets. Earlier acquisition closure remains valid.

## Latest follow-up: RPI and funding recovered (2026-12-01)

`restore-public-rpi-and-funding` is a separate six-task repair before Roadmap6.
Source-local external-I/O5s budgets/cancellation are implemented; other sampled
and authenticated budgets remain2s. Native09 publishes real BTCUSDT funding
cap0.003/floor-0.003/8h and Ready continuous L1000 RPI,10 deltas, same RF/FP and
same final operator wire. Stop154623us; recordingOFF, no dataset roots.
09 is explicitly pre-freshness/oracle-change evidence: its funding value was
Stale under the generic streaming TTL. Final12 uses existing funding-specific
expiry from the complete Settings Arc; exact boundaries and error precedence
are proved without repeating Binance. Strengthened same-frame Ready predicate
is reconciled against09 in17.68 adapter+7 reference checks pass; strictClippy16
and scoped format/architecture/units/boundaries pass. Independent source review
accepts both fixes; no extra test is requested. Exact report and evidence:
public-source-recovery.md and evidence/public-source-recovery-2026-12-01/.
Final identities/owned build cleanup are recorded there. No build/native source
work remains pending for this follow-up. Restart the service with updated code
and use Ctrl+P to view it. Do not replay completed long/workspace/load campaigns.
Roadmap6 is the next product phase only when explicitly requested; no prediction
or order work was started. The older closure below retains its historical scope.

No implementation, native test, build, permission or auditor request remains
pending for complete-market-observation-foundation. Branch:
codex/integrate-top-account-observation. OpenSpec sync/archive and subsequent
roadmap phases remain separate explicit work; do not start them automatically.

## Authoritative final evidence

P=versions/v2/audits/evidence/joint-load-2026-11-16/.
-656 accepts original9.5:653 ONE actual60s workload passes every original rate,
 burst, blocked-writer, fairness, exact-loss, CPU/wall and memory gate.
-664 approves original9.13: originalnamedring plus653 andcurrentSlice-C662.
-672 approves WHOLE9.17: architecture, semantics, compatibility, replay,
 isolation/nonblocking and actualordinary/depth lifecycle; no open blockingfinding.
-675 reconciles22requirements,111scenarios,115tasks,13routes/7explicitdeferrals,
 unchangednormative text and30byte-exact codeanchors across18groups.
-673 passes V2architecture/V1physicalbaseline, canonicalunits andstrictOpenSpec.
-674 verifies physical666binary/source before removing2527ownedCargo files:
 517085707logical/525275136allocatedB. Target and allnew ownedroots absent;
 everyownedprocessgroup terminal/reaped. Realruntime/Settings/V1/globalcaches intact.

Current source232scoped/1078protected; exact131preimage inverses/actualfilecaps.
647/657 add only compiler-enforced test reporting/seams/proofs, with no production
behavior change.666compile/667strictClippy/668bexactinventory and670 pass.
Old649artifact was sealed656/664 before supersession. Do not rebuild or rerun
accepted proofs because executable artifacts have been retired.

## Useful measured outcomes and limits

653 final live/high memory11771814/60503601B including262144producerstacks,
strictly below64/96MiB. RPIbodymax1071us; largestbody1936us. RPIordinal65001/no
loss;235checksums; freshmarker; D91705=L91616+O89; partialreplaydenied.
341806947allocationcalls/189691326039requestedB are cumulativework, NEVER disk
or retainedmemory. Its156549951B/539filecapture wasverified thenremoved.

662 currentSlice-C fundinglive/high1104304/1167329B, basis533385/600906B,
combined593743/726576B pass original4/4/8/12MiB with70/70/140accepted.
One13.762s currentaffectedcohort, isolatednetworkfactories, no rebuild/retry.
640fullfamilysemanticreplay32warmcalls/896logicalrecords:5101.85records/s,
p50/p95/p99/max5033/8157/9765/9765us. Usabilityaccepted644; no equivalent
frozen5Dcohort/retainedallocation or productiontailconfidence is invented.

670 actualpublicsources:3.002935s observation beforestop,4.112809s retirement
within20s. OldordinaryowneractualJoined/sealedcleanupOk; normaldepthchannels0,
diagnosticNone anddatasetrootsabsent. Normal/futuresConnecting0,SpotStreaming4,
OI1sample/0reportedfailures are its source-state witness, not all-sourcehealth.
Legacyworkers remain process-reaped, not individuallyjoined.

563 and594 remain historicalFAIL with no proven uniquecause.653's pass does
not claim to explain olddescheduling;670 does not prove594's uniquecause.
640's admissionworkflowdeviation is retained. Later failfastguards, including
668's zero-test rejection beforeexecution, address that processfinding.
RPI/Funding unavailability retains accepted9.14 scope. F2/F3 credentiallive
remains optin/unprovenwithoutkey; defaultfixturesaccepted568. No more330s,
workspace, compatibility, replay640, load653 orSlice-C662 repeats are needed.

## Product boundary

Activewindows remainRAM; freshrecordingOFF; completeimmutableSettingsArc and
canonicalunits are preserved. DisplayL5/L10/L20 nevertruncates analyticalL1000.
Ctrl+P/settings/sessioncontrols and the detachable snapshot-onlyTUI remain.
Dataset-onlyhistory neverbecomes onlinepredecessor. Old-sessionrestore stays
Roadmap9deferred. No prediction, Risk, Entry, Execution or liveorder work is
partofthisclosure. Currentreadme/roadmap/completionreport describeonlydelivery.

Read roadmap-5e-completion.md and roadmap-5e-validation.md. Historicalpreclosure
continuation is archived atP/preimages-676/versions/v2/audits/RESUME.md;
its oldtaskcounts/currentlabels are not today's status. No newcommits requested.
