# Real calendar-v3 capture after the source-supervision repair

2026-12-08: explicit operator authorization. Direct message "y cuando tengas
estos cambios detienes lo que estaba y lanzas mejor con estos cambios"
(00:22 UTC) and the approved decision card (00:27 UTC). Scope: stop the
running depth-liveness capture and launch ONE fresh capture, detached, not
babysat. Source: commits 9cea339 (fix) and c7f169b (docs).

## Stopped run

The run `study-1796687985257848000` (see dl-live-study.md) was stopped with
`control.py stop`. Its outcome is OPERATOR_INTERRUPTION after 1722 s, with the
service stopped, source Settings unchanged and RSS VERIFIED. Its last status
showed Bootstrap with 341 recorded and 144 mature. No retry.

## Owned run

Run: `versions/v2/.runtime/native-studies/study-1796689958421249000`.
PIDs: supervisor 60289, service 60295, `caffeinate -dimsu -w 60289` 60344.
PIDs identify this run, not future liveness. Read result.json FIRST, then
worker-error.txt / failure.json / status.json / monitor.json.

| Boundary | Europe/Madrid |
| --- | --- |
| actual_anchor | 2026-12-08T01:32:50.265610+01:00 |
| fit_end | 2026-12-08T03:32:50.265610+01:00 |
| calibration_seal | 2026-12-08T05:31:50.265610+01:00 |
| test_start | 2026-12-08T05:32:50.265610+01:00 |
| protocol_end | 2026-12-12T17:32:50.265610+01:00 |

This run uses exactly the same configuration as the previous capture:
- Saved Settings: sha256 faac44f2…ffb6a, fingerprint 9736351449346336694.
- Protocol: adaptive-live-calendar-study-v3.
- Outcome counts 128/128/500, L10/L20, 112 h.
- Resource limits: RSS 512/64 MiB, compact 16+4 MiB, raw OFF.

Not done: no threshold or count change, no test replay, no resume of old rows,
no automatic retry.

## Verified startup

- Release build, compile-only: 186 s. The first attempt used the SDK path from
  `xcrun`, which is missing, so it stopped in a build script. The rebuild used
  SDKROOT=MacOSX.sdk, as before.
- Binary sha256 d78408d5…8c40b3a.
- target (~451 MB) and the staging binary were removed.
- At about 01:33:41 Madrid the monitor showed state Bootstrap, 10 recorded and
  RSS VERIFIED with 0 timeouts.
- Receipts: audits/evidence/ss-live-study-2026-12-08/.

Status commands (read-only):

    cat versions/v2/.runtime/native-studies/study-1796689958421249000/result.json
    python3 -B versions/v2/fixtures/live-procedure-study/control.py status --run versions/v2/.runtime/native-studies/study-1796689958421249000

6.2.2 stays OPEN 55/56, 199/234 until actual acceptance plus handoff.
