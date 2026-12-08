# Real calendar-v3 capture after the depth-liveness repair

2026-12-08: explicit operator authorization. The card choice was "Relanzar ahora",
then the direct message "mientras realizar la ejecucion de eso que queda en
segundo plano". Scope: ONE fresh capture, detached, not babysat.
Source: commit ba33376 (repairs in audits/depth-liveness-diagnosis.md).

## Owned run

Run: `versions/v2/.runtime/native-studies/study-1796687985257848000`.
PIDs: supervisor 43112, service 43113, `caffeinate -dimsu -w 43112` 43134.
PIDs identify this run, not future liveness. Read result.json FIRST, then
worker-error.txt / failure.json / status.json / monitor.json.

| Boundary | Europe/Madrid |
| --- | --- |
| actual_anchor | 2026-12-08T00:59:55.130357+01:00 |
| fit_end | 2026-12-08T02:59:55.130357+01:00 |
| calibration_seal | 2026-12-08T04:58:55.130357+01:00 |
| test_start | 2026-12-08T04:59:55.130357+01:00 |
| protocol_end | 2026-12-12T16:59:55.130357+01:00 |

This run uses exactly the same configuration as the previous capture:
- Saved Settings: sha256 faac44f2…ffb6a, fingerprint 9736351449346336694.
- Protocol: adaptive-live-calendar-study-v3.
- Outcome counts 128/128/500, L10/L20, 112 h.
- Resource limits: RSS 512/64 MiB, compact 16+4 MiB, raw OFF.

Not done: no threshold or count change, no test replay, no resume of old rows,
no automatic retry.

## Verified startup

- Release build, compile-only: 54 s.
- Binary sha256 efe3e0b7…fc742e0.
- target (~432 MB) and the staging binary were removed.
- At about 01:00:40 Madrid the monitor showed state Bootstrap, 5 recorded and
  RSS VERIFIED.
- Receipts: audits/evidence/dl-live-study-2026-12-08/.

Status commands (read-only):

    cat versions/v2/.runtime/native-studies/study-1796687985257848000/result.json
    python3 -B versions/v2/fixtures/live-procedure-study/control.py status --run versions/v2/.runtime/native-studies/study-1796687985257848000

6.2.2 stays OPEN 55/56, 199/234 until actual acceptance plus handoff.

## Terminal outcome

On 2026-12-08 at about 01:28 Madrid the operator stopped this run with
`control.py stop` so that a capture with the source-supervision repair (9cea339)
could start. Outcome: OPERATOR_INTERRUPTION after 1722 s. The service stopped and
all three PIDs exited. Last status: Bootstrap, 341 recorded, 144 mature, 77
excluded, source_generation 10. Not accepted, not resumed. The replacement run
is recorded in ss-live-study.md.
