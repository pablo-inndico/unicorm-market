# Real calendar-v3 capture with censored outages and endpoint grace

2026-12-08: explicit operator authorization. Direct message "Si quiere hazlo
ahora" (14:56 UTC), which releases the earlier hold ("cuando te diga que
hacemos eso, lo hacemos", 02:36 UTC). Scope: launch ONE fresh capture,
detached, not babysat. Source: HEAD 7dcb43e, which carries the censored
outage budget (bf45aee, b9bf8bb) and the 2.5 s endpoint grace (70ef52d,
7dcb43e).

## Previous run

The run `study-1796689958421249000` (see ss-live-study.md) was not running at
launch time. It had already ended with outcome NATIVE_REFERENCE_UNAVAILABLE_30S
after 1309 s, with the service stopped, source Settings unchanged and RSS
VERIFIED. That end is the failure mode that censored-outage-v1 replaces. No
resume of its rows.

## Owned run

Run: `versions/v2/.runtime/native-studies/study-1796741948216402000`.
PIDs: supervisor 57386, service 57391, `caffeinate -dimsu -w 57386` 57399.
PIDs identify this run, not future liveness. Read result.json FIRST, then
worker-error.txt / failure.json / status.json / monitor.json.

| Boundary | Europe/Madrid |
| --- | --- |
| actual_anchor | 2026-12-08T15:59:20.096803+01:00 |
| fit_end | 2026-12-08T17:59:20.096803+01:00 |
| calibration_seal | 2026-12-08T19:58:20.096803+01:00 |
| test_start | 2026-12-08T19:59:20.096803+01:00 |
| protocol_end | 2026-12-13T07:59:20.096803+01:00 |

anchor is header start_us, seal is status seal_due_us and protocol_end is
end_us; fit_end and test_start follow the protocol's 2 h and 4 h offsets.

This run uses the same configuration as the previous capture:
- Saved Settings: sha256 faac44f2…ffb6a, fingerprint 9736351449346336694.
- Protocol: adaptive-live-calendar-study-v3, header schema
  native-live-procedure-calendar-v3, required counts 166/167/167, L10/L20,
  112 h.
- Resource limits: RSS 512/64 MiB, compact 16+4 MiB, raw OFF.

New in this run's header: `outage_policy` censored-outage-v1 (outage after
30 s, one episode at most 15 min, total at most 2 h) and `endpoint_grace_us`
2500000.

Not done: no source, Settings, threshold or count change, no test run, no
test replay, no resume of old rows, no automatic retry, no push.

## Verified startup

- Release build, compile-only: 78 s, first attempt. xcrun's default SDK path
  is missing, so SDKROOT was set to the Xcode MacOSX.sdk path from the start.
- Binary sha256 5540f968…0f7652f, 13219344 bytes, staged at
  /tmp/unicorm-res-live-runtime-service (kept).
- target (~446 MB) was removed.
- At 16:00:24 Madrid status showed state Bootstrap (Warming), 13 recorded,
  0 excluded, 0 outage episodes, both routes Streaming with 0 reconnects.
  The monitor at 61 s showed RSS VERIFIED, 31/31 probes, 0 timeouts.
- Receipts: audits/evidence/res-live-study-2026-12-08/.

Status commands (read-only):

    cat versions/v2/.runtime/native-studies/study-1796741948216402000/result.json
    python3 -B versions/v2/fixtures/live-procedure-study/control.py status --run versions/v2/.runtime/native-studies/study-1796741948216402000

6.2.2 stays OPEN until actual acceptance plus handoff.
