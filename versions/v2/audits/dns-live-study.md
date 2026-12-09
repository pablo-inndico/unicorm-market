# Real calendar-v3 capture after the DNS bound and recovery detail

2026-12-09: explicit operator authorization. The decision card choice was
"Relaunch now", then "continua" in the project chat (00:50:42 UTC) when asked
again whether to stop the running study. Scope: stop the running capture and
launch ONE fresh capture, detached, not babysat. This capture also starts the
24 h foundations gate (two-layer-edge-plan.md, roadmap foundations progress).
Source: local commits d4874ee, 0aa3bf3, abe1b14 (fix) and 709ca78 (docs), not
pushed.

## Stopped run

The run `study-1796771890170833000` (see
evidence/stream-silence-2026-12-08/receipt.md) was stopped with `control.py
stop` at 00:51:09 UTC. Its outcome is OPERATOR_INTERRUPTION after 5581 s, with
the service stopped, source Settings unchanged and RSS VERIFIED. Its last
status showed Bootstrap/Warming with 1114 recorded, 994 mature, 381 C1
eligible, 0 missed slots and depth at source generation 7 (6 depth
reconnects; market streamed at generation 1 throughout). No retry. The run
directory is kept.

## Owned run

Run: `versions/v2/.runtime/native-studies/study-1796777484486142000`.
PIDs: supervisor 68626, service 68631, `caffeinate -dimsu -w 68626` 68875.
PIDs identify this run, not future liveness. Read result.json FIRST, then
worker-error.txt / failure.json / status.json / monitor.json.

| Boundary | Europe/Madrid |
| --- | --- |
| actual_anchor | 2026-12-09T01:51:25.153098+01:00 |
| calibration_seal | 2026-12-09T05:50:35.263336+01:00 |
| test_start | 2026-12-09T05:51:35.263336+01:00 |
| protocol_end | 2026-12-13T17:51:35.263336+01:00 |
| 24 h foundations gate | 2026-12-09T01:51:25 to 2026-12-10T01:51:25 |

This run uses exactly the same configuration as the previous capture:
- Saved Settings: sha256 faac44f2…ffb6a, fingerprint 9736351449346336694.
- Protocol: adaptive-live-calendar-study-v3.
- Outcome counts 128/128/500, L10/L20, 112 h.
- Resource limits: RSS 512/64 MiB, compact 16+4 MiB, raw OFF.

Not done: no threshold or count change, no test replay, no resume of old rows,
no automatic retry.

## Verified startup

- Release build, compile-only: `cargo build --offline --locked --release -p
  v2-runtime-service --features roadmap-6-analysis`, 59 s. The first attempt
  stopped in a build script because the shell's SDKROOT named the missing
  MacOSX26.0.sdk; the rebuild set SDKROOT to MacOSX27.0.sdk for that command.
- Binary `/tmp/unicorm-res3-live-runtime-service`, sha256 928d9551…a518d1f,
  equal to `binary_sha256` in run.json; run.json head 709ca78.
- versions/v2/target was kept.
- About 60 s in, status.json showed Bootstrap/Warming, 11 recorded, 0 missed.
  Routes depth and market Streaming at generation 1, spot Streaming at
  generation 0, all with 0 reconnects and no recovery_cause/recovery_detail.
  Flow event intensity 16.6/s. Fields 2 to 4 MissingProvenance during warm-up,
  as in earlier runs. RSS VERIFIED, 0 timeouts.

Status commands (read-only):

    cat versions/v2/.runtime/native-studies/study-1796777484486142000/result.json
    python3 -B versions/v2/fixtures/live-procedure-study/control.py status --run versions/v2/.runtime/native-studies/study-1796777484486142000

6.2.2 stays OPEN 55/56, 199/234 until actual acceptance plus handoff.
