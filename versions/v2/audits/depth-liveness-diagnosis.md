# Canonical depth liveness — diagnosis and repair (2026-12-08)

The user asked for this diagnosis and repair. The input is the sealed calendar-v3 run
`study-1796672402640857000`, which stopped at 00:24:17 Madrid with
`NATIVE_REFERENCE_UNAVAILABLE_30S`. That was 15 minutes before its test phase was
due to start. The run evidence is left untouched, there is no automatic replacement
run, and no capture was relaunched. Receipts are in
`audits/evidence/depth-liveness-2026-12-08/`; the raw run directory is not committed.

## What the evidence shows

- **Last good inputs.** The last canonical depth receive was at 00:23:44.283. The
  last accepted native reference was at 00:23:45.213 (record 2648). `failure.json`
  reports `last_blocker` = `CANONICAL_SOURCE_UNSAFE` and `canonical_unsafe` = 5639
  polls.
- **Slot audits.** Every slot from 00:23:50 to 00:24:10 is `InvalidBook`. The
  first one falls 5.7 s after the last receive, which matches the 3 s
  `stale_after_us` freshness budget plus the 5 s slot grid. The book became Stale,
  and nothing ever refreshed it.
- **The other route stayed alive.** Flow evidence, which comes from the separate
  futures Market route, kept updating up to the final status. The local network
  and the Mac did not go down.
- **Losses before the stall were normal.** There were five evidence-loss episodes:
  20:40:20, 20:54:40, 22:21:55, 00:03:25 and 00:22:40. Each one shows up as a reset
  to MissingProvenance on the flow/liquidity window. These account for `loss_epoch`
  going up to 5. Each episode recovered in about 10–20 s through the existing loss
  boundary, resync and newer-generation path. `source_generation` reached 30.
  Generation churn is normal: deep-refresh restarts run at most once every 60 s,
  and an earlier run reached 138.
- **No loss marked the final stall.** No new loss episode or evidence reset appears
  after 00:22:40. The book simply stopped receiving, without any loss boundary.

## Cause (code)

The canonical futures depth worker had three unbounded waits. Each of them
produces exactly the signature above: the book goes Stale, no loss boundary is
recorded, and no reconnect happens.

1. **Silent stream** (`futures_worker::connect_and_stream`). The receive loop did
   `recv_timeout(100 ms) → continue` forever, and the reader thread blocked in
   `socket.read()` with no read timeout. A half-open or silent WebSocket never
   failed, so the recovery loop never ran. The only escapes were a deep-refresh
   restart, which depends on depth depletion, or a canonical rejection, which
   depends on new events. A silent stream produces neither.
2. **REST bootstrap** (`fetch_grid`, `fetch_snapshot`). These used
   `reqwest::blocking::Client::new()`, which has a 30 s default timeout. That alone
   can exceed the study's 30 s watchdog during a deep-refresh restart.
3. **Establishment** (`tungstenite::connect`). TCP connect and the handshake had
   no bound.

The available receipts cannot tell (1) apart from (2)/(3) after a deep-refresh
restart: the service log contains only its startup line. All three are repaired.

There was also a latent fourth problem. The reconnect budget (`reconnect_limit`
= 8, unchanged) counted every failure over the whole life of an adapter. After 8
transient losses spread over hours, the worker thread exited for good, and nothing
restarted it.

## Repair (new-only TDD: 4 RED → GREEN)

The new module `market-data-binance/src/futures_transport.rs` holds all of the
bounds:

- **Establishment.** `TcpStream::connect_timeout`, and the handshake runs with
  read and write timeouts.
- **REST.** grid and snapshot use one client with `connect_timeout` and `timeout`.
  The endpoints, the `limit=1000` query and the system resolver are unchanged.
- **Silence.** An established depth stream that is silent for longer than
  `PUBLIC_DEPTH_IDLE_LIMIT` (10 s) fails as a `transport` loss. Two mechanisms
  enforce this: a loop check, and the TCP read timeout, which also reaps the
  reader thread. The Market route keeps `stream_idle_limit: None` because it may
  be legitimately quiet.
- **Shared bound.** `FUTURES_TRANSPORT_TIMEOUT` = 5 s, the same value as the
  existing RPI transport policy.
- **Reconnect budget.** An attempt that bootstrapped before it failed restores the
  reconnect budget. Only consecutive failed bootstraps can retire the worker.

Every expired bound goes through the existing path: loss boundary,
`invalidate_depth_source` (GapDetected), evidence loss, then a strictly newer
generation and REST snapshot. The study already treats that loss as before:
endpoints are suspended and censored, and nothing is backfilled. Typical recovery
is now about 3 s stale + at most 10 s idle + about 1–2 s reconnect. That is well
inside the unchanged 30 s watchdog. A genuine longer outage still stops the study
terminally.

2026-12-08 follow-up: that figure was typical, not a bound. The worst case was
35.35 s; see `source-supervision-repair.md` (grid reused per adapter, idle bound
10 s to 5 s, exited workers replaced).

Not changed:

- Settings, schema or fingerprint.
- Statistical thresholds, counts or windows.
- The 30 s watchdog and the study censoring rules.
- Parser, book or Context formulas.

The bounds are transport constants of the adapter (`AdapterConfig`), not
operator Settings. The book-recovery tolerance in the study was deliberately left
alone: the root cause is fixed at the source, and the preregistered 30 s bound
stays protocol-identical.

A frozen source guard was revised on purpose:
`normal_compatibility_spec::normal_snapshot_grid_and_current_oi_keep_frozen_request_and_resolver_contract`.
It now pins one bounded default-resolver client in `futures_transport.rs`, in
place of the two `Client::new()` calls. Endpoint, query and no-hickory/no-resolve
assertions are unchanged.

## Tests

The new tests are in `futures_liveness_spec.rs`. They use a local HTTP and
WebSocket server, with no external network:

- `silent_established_depth_stream_fails_as_transport_loss_within_its_idle_bound`
  (RED reproduced the live signature: Streaming, 0 recovery attempts, 0 loss
  boundaries)
- `unanswered_rest_bootstrap_fails_within_the_transport_bound`
- `unanswered_websocket_handshake_fails_within_the_transport_bound`
- `a_recovered_stream_restores_the_full_reconnect_budget`
- `consecutive_failed_bootstraps_still_exhaust_the_reconnect_budget` (control,
  green before and after)

Results:

- `v2-market-data-binance`: 279 + 3 pass.
- Clippy reports no findings in the touched files.
- The V2 architecture check passes.
- The file-length ratchet lists only the five files that were already over it.
  The touched files are 278, 142 and 291 lines.

## Remaining risks

- DNS resolution (`to_socket_addrs`) is still unbounded. It is rare, and it fails
  closed through the 30 s study watchdog.
- The Spot adapter keeps its unbounded `connect`. Spot evidence is non-canonical.
- The worker does not log transport causes beyond the `recovery_cause` code.
