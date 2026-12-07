# Real calendar-v3 capture with qualified RSS observer

## Terminal status review

2026-12-07 follow-up: diagnosis and source repair are in
audits/future-input-diagnosis.md. This sealed run stays unchanged.

Checked 2026-12-07T18:55:55.595412+01:00. The statistical phase DID begin at
2026-12-07T18:20:30.072574+01:00; the supervisor then stopped this owned attempt
at2026-12-07T18:27:06.087534+01:00 after14805.448887834005s. Recorded reason:
SAMPLED_NATIVE_FutureInput. There is no statistical report/verdict or handoff.
The exact source/clock condition causing that temporal refusal is NOT established
by this status review. Do not attribute it to VPN, Binance, OS sleep or RSS.

Final ledger2788 origins: Fit1399 (287common mature), Calibration1388
(720common mature), Test1. One actual test forecast with all native inputs eligible
was frozen; its H10min outcome had not matured before termination. That one
pending origin is terminally censored. Actual common valid test outcomes0/500.
Earlier fit/calibration returns are not test evidence and cannot be reused in a
replacement campaign. Evaluating/terminal=false in status.json is a stale saved
snapshot; result.json and termination.json are authoritative.

All limits were respected at stopping: service RSS45383680bytes/512MiB,
supervisor27181056bytes/64MiB, requested research10463916bytes/16MiB,
compact7467322bytes/16MiB, sourceZIP3101497bytes/4MiB.
RSS VERIFIED with7333completed observations, one recovered earlier
timeout, last_error=null. Settings unchanged; rawParquet0. Service stopped and
no current opportunity handoff occurred. This status review ran no tests, code
change, restart or new capture. Next issue is a narrowly scoped temporal-contract
FutureInput diagnosis, not a second launch or statistical-gate relaxation.
6.2.2 stays OPEN55/56Phase6,199/234overall. Exact evidence:
audits/evidence/rss-live-study-2026-12-07/status-review.json.

Status: STOPPED by a temporal-contract failure; statistical6.2.2 is OPEN.
2026-12-07 explicit operator authorization: start ONE fresh capture. Earlier
no-capture maintenance notes are historical for this launch only. No prior rows,
old outcomes or artifacts are resumed; no automatic replacement or retry.

## Owned run and time boundaries

Run: `versions/v2/.runtime/native-studies/study-1796649620187513000`.
Supervisor/service recorded PIDs: `64834` / `64835`.
PIDs identify this run, not future liveness. Always read result.json FIRST, then
worker-error/failure/status/monitor. A stale status survives a terminal result.
Do not create another controller to check the existing capture.

| Boundary | Europe/Madrid |
| --- | --- |
| actual_anchor_madrid | 2026-12-07T14:20:30.072574+01:00 |
| fit_end_madrid | 2026-12-07T16:20:30.072574+01:00 |
| calibration_seal_madrid | 2026-12-07T18:19:30.072574+01:00 |
| test_start_madrid | 2026-12-07T18:20:30.072574+01:00 |
| protocol_end_madrid | 2026-12-12T06:20:30.072574+01:00 |

Same saved/full applied Settings rev1/hash871e780ecaa5e7b6: BTCUSDT/H10min,
fast120s/slow3600s, book/adaptiveON, raw/companionOFF, active-window-v1. Statistical
protocol adaptive-live-calendar-study-v3 with mandatory L10/L20,128fit/128latercal/
500common test outcomes, all original improvement/coverage/resource/time gates.
RSS policy rss-observer-v1:2s probe/30s maximum unverifiable gap,512/64MiB limits.

## Verified actual startup

Checked 2026-12-07T14:22:33.753618+01:00. State Bootstrap, origins24, accepted native
references24, C1eligible0, mature0.
These are startup counts, not the500 test results. Windows are warming; source
absence is explicit. Read live files for changing counts. Source archive/hash
and saved Settings identities match. Raw Parquet files:0.

RSS health VERIFIED, completed measurements60,
timeouts0, failures0. Sampled peaks:
service43778048bytes/512MiB;
supervisor27181056bytes/64MiB.
Requested research10463916bytes/16MiB. The supervisor continues
source/heartbeat/disk/Settings/clock checks while its single nonblocking RSS
probe runs. Compact16MiB/sourceZIP4MiB/log256KiB ceilings remain automatic.

## Deployment and continuation

No production source changed or approved test/readiness body replayed. Qualified
Rust and Python/controller/helper hashes were checked separately. Compile-only
Release succeeded in122.871s. Owned build435623558bytes was removed BEFORE capture;
temporary13MB staging binary removed after the owned deployment copy was verified.
Only the run executable remains. SourceZIP3101497bytes.
Receipts: evidence/rss-live-study-2026-12-07/ (authorization/build/launch/first-live/
current checkpoint). Earlier studies and censored outcomes stay sealed.

Historical execution configuration: the supervisor enforced the fixed attempt and terminal
outcome. Real rejection/inconclusive/interruption stays unadmitted. Only genuine
statistical acceptance plus ordinary fresh same-Settings opportunity handoff may
close6.2.2; until then55/56 Phase6,199/234overall. No automatic retry, deadline
extension, old-row restoration, count/threshold reduction or downstream orders.
