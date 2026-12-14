# Stream-silence fix: capture relaunch receipt

See `versions/v2/audits/stream-silence.md` for the incident, cause and fix.

## Stopped capture

- Study: `study-1796755191275645000` (calendar-v3, launched 2026-12-08 18:39:51 UTC).
- Stop requested: 2026-12-08 23:18:01 UTC via `control.py stop --run <study dir>`.
  Supervisor (27982) and service (27987) exited within 5 s.
- Why: since about 21:12:30 UTC the futures market and spot sockets were
  half-open, so `executed_flow` had no aggressor trades and C1 was frozen at
  1,094. The binary had no idle bound on either route.
- Result: `OPERATOR_INTERRUPTION`, `service_stopped: true`,
  `source_settings_unchanged: true`, elapsed 16,692 s. The study directory is kept.

## Fix and build

- Code commit: `d3afc1d` "fix: bound silence on market and spot streams" (pushed).
- Tests: `cargo test -p v2-market-data-binance stream_silence`: 5 passed.
- Build: `cargo build --offline --locked --release -p v2-runtime-service
  --features roadmap-6-analysis`, 66 s.
- Binary: `/tmp/unicorm-res3-live-runtime-service`, sha256
  `20d65653194737a961bd72cb74241abb2a9d9b7f7e3a66587d79d594304fde36`
  (matches `binary_sha256` in the new run manifest; manifest head `d3afc1d`).

## New capture

- Command: `control.py start --mode study --calendar --binary /tmp/unicorm-res3-live-runtime-service`.
- Study: `study-1796771890170833000`, started 2026-12-08 23:18:10 UTC.
- Pids: supervisor 45414, service 45419.
- Protocol `adaptive-live-calendar-study-v3`; header `outage_policy`
  `censored-outage-v1`, `endpoint_grace_us` 2,500,000.
- Seal due 2026-12-09 03:17:20 UTC; end 2026-12-13 15:18:20 UTC.

## Initial status (23:20:06 UTC, about 2 min in)

- State `Bootstrap`, reason `Warming`, 22 slots observed, 0 missed.
- Market and depth routes `Streaming` at generation 1, 0 reconnects.
- Flow evidence: event intensity 10.6/s, "freshness, continuity, warm-up, and
  coverage policy satisfied" (aggregate trades arriving).
- Spot socket (`:9443`) ESTABLISHED with 2.26 MB received.
- Fields 2 to 4 `MissingProvenance` on every slot so far. This matches the old
  study's warm-up, where field 4 filled at about slot 25 and field 2 by slot 40.

## Follow-up (23:22:21 UTC, slot 49)

- `missing_by_field` `[0, 0, 25, 49, 24, 0]`; last slot reasons are `None`
  except field 3. Field 4 (ExecutedImbalance) and field 2 are filled from slot
  26 onward. Field 3 still warms up, as it did in the old study.
- 0 missed slots; state `Bootstrap` / `Warming`.
