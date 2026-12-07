# Real calendar-v3 capture after FutureInput/GenerationChanged repair

2026-12-07 explicit operator authorization ("haz los commits e inicia las
pruebas, dejas ahi corriendo"): ONE fresh capture, detached, not babysat.
Source: commit 98d8a79 (repairs in audits/future-input-diagnosis.md).

## Owned run

Run: `versions/v2/.runtime/native-studies/study-1796672402640857000`.
PIDs: supervisor 3438, service 3443, `caffeinate -dimsu -w 3438` 3478.
PIDs identify this run, not future liveness. Read result.json FIRST, then
worker-error.txt / failure.json / status.json / monitor.json.

| Boundary | Europe/Madrid |
| --- | --- |
| actual_anchor | 2026-12-07T20:40:15.239054+01:00 |
| fit_end | 2026-12-07T22:40:15.239054+01:00 |
| calibration_seal | 2026-12-08T00:39:15.239054+01:00 |
| test_start | 2026-12-08T00:40:15.239054+01:00 |
| protocol_end | 2026-12-12T12:40:15.239054+01:00 |

Same saved Settings sha256 faac44f2…ffb6a / fingerprint 9736351449346336694,
adaptive-live-calendar-study-v3, 128/128/500, L10/L20, 112h, RSS 512/64MiB,
compact 16+4MiB, raw OFF. No threshold/count change, no test replay, no old-row
resume, no automatic retry.

## Verified startup

Release compile-only 58s, binary sha256 b37d2177…cb541; target (~443MB) and
staging binary removed. At 20:40:25 Madrid: state Bootstrap, 2 origins, 3
observed, reason Warming, RSS VERIFIED. Receipts:
audits/evidence/fi-live-study-2026-12-07/.

Status commands (read-only):

    cat versions/v2/.runtime/native-studies/study-1796672402640857000/result.json
    python3 -B versions/v2/fixtures/live-procedure-study/control.py status --run versions/v2/.runtime/native-studies/study-1796672402640857000

6.2.2 stays OPEN 55/56, 199/234 until actual acceptance plus handoff.

## Terminal outcome (2026-12-08)

Stopped 00:24:17 Madrid with NATIVE_REFERENCE_UNAVAILABLE_30S, about 15 min before
the test phase. Fit/calibration common mature 493/967; 0/500 test outcomes; 110
pending rows censored; one FutureInput read was excluded as designed. Processes
3438/3443/3478 ended. Cause and repair: audits/depth-liveness-diagnosis.md.
