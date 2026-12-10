# Source supervision and failure classification (2026-12-08)

The user asked for a root-cause review of the repeated real-campaign stops
(RSS probe timeout, FutureInput, GenerationChanged, silent canonical depth),
followed by the corrections that need no protocol decision. This is source
work only. The running capture `study-1796687985257848000` was not touched,
read, stopped or relaunched, and its deployed binary does not contain these
changes.

## Common cause

Every stop had the same shape: a transient condition somewhere in the chain
became terminal for a 112 h campaign. Two design gaps made that the default:

- Liveness was enforced only at the far end (the study's 30 s watchdogs).
  Producers had unbounded waits (fixed in ba33376) and no owner restarted a
  source worker that had given up.
- There was no single place that decided whether a rejected read degrades or
  ends the run. The sampled worker turned any unlisted `InputReason` into
  `SAMPLED_NATIVE_*`, and each transient was added by hand after it had
  already stopped a live campaign.

Diagnosis also started blind each time: the service log holds only its
startup line and adapter status is lost at stop.

## Corrections

| Id | Change | Files |
| --- | --- | --- |
| R1 | An active depth, futures Market or Spot adapter whose worker has exited (`Unavailable` + `worker disconnected`) releases its slot. Depth goes through the existing `retire_active_depth`; `ensure_adapters` then starts a strictly newer generation through the existing floor. | `market_worker_sources.rs`, `market_worker_retirement.rs` |
| R3 | One adapter reuses the instrument grid it fetched across its own reconnects (a new adapter still fetches it). `PUBLIC_DEPTH_IDLE_LIMIT` 10 s to 5 s (the route is `@depth@100ms`, so 50 missed frames). A test pins the recovery budget against the watchdog. | `futures_worker.rs`, `adapter_contract.rs`, `research/recovery_budget_spec.rs` |
| R2 | `driver.poll` errors go through one exhaustive `disposition()` with no wildcard. Behaviour is unchanged: only Capacity and OutOfOrder degrade; WrongSource, MissingProvenance and every other reason stay terminal (user decision 2026-12-07). A new reason now fails to compile until it is classified. | `research/sampled_disposition.rs`, `research/sampled_worker.rs` |
| R6 | A bounded trail (32 entries, older ones counted) of depth and Market route transitions: connection state, reason, generation, recovery cause, reconnects and loss count, stamped with the study clock. Written to `status.json` and `failure.json` as `source_transport`. | `research/transport_trail.rs`, `research/sampled_worker.rs` |

### R1: why a dead worker was permanent

`run_recovery_attempts_with_clock` retires the worker after
`reconnect_limit` (8) consecutive failed bootstraps, with 250 ms × n backoff:
about 9 s of fast failures (DNS failure, network down, HTTP 429/418 on
exchangeInfo). `ensure_adapters` only starts an adapter when the slot is
`None`, and a dead adapter stays `Some`, polling `Ok(None)` forever. The
`worker_disconnected` predicate already existed but was applied only to
retired adapters. So an outage of about 10 s left the canonical book dead for
the life of the process, and the study stopped 30 s later with
`NATIVE_REFERENCE_UNAVAILABLE_30S` even after the network returned. The Spot
worker never resets its budget, so it also died after 9 transient losses
spread over any length of time.

The receipts of the earlier stops cannot show whether this path occurred;
R6 makes the next occurrence attributable.

### R3: recovery budget

Worst single recovery after the last depth message, from the adapter's own
constants: idle bound + 100 ms receive turn + one backoff + TCP connect +
WebSocket handshake + REST snapshot (each bounded by the 5 s transport
timeout) + one 5 s decision cadence for the next accepted native reference.

| Configuration | Worst case | Fits 30 s watchdog |
| --- | ---: | --- |
| ba33376 (grid per attempt, idle 10 s) | 35.35 s | No |
| Grid reused, idle 10 s | 30.35 s | No |
| Grid reused, idle 5 s (this change) | 25.35 s | Yes, 4.65 s margin |

The "typical 3 + 10 + 1–2 s" in `depth-liveness-diagnosis.md` was typical,
not a bound. The 30 s watchdog itself is unchanged and is now a named
constant (`NATIVE_WATCHDOG_US`) so the budget test can reference it.

## Reviewed and not changed

- **R4, monotonic watchdogs.** The watchdogs use `SystemTime`. `Instant` on
  macOS does not advance while the machine sleeps, so switching would let a
  sleep-length outage pass the preregistered 30 s rule unnoticed. That is a
  protocol change, not a repair. The loop-top `CLOCK_REVERSED` also stays.
  `control.py` (`age<0`) is unchanged; it is pinned in run source inventories.
- **R5, deep refresh inside one adapter.** It would change when a generation
  counts as continuous. It needs an explicit user decision first.
- Settings, schema and fingerprint; statistical thresholds, counts and
  windows; the 30 s watchdogs; study censoring rules; parser, book and
  Context formulas; Python supervisor.

## Tests (new only)

Receipts: `evidence/source-supervision-2026-12-08/`.

- R1 `market_worker/worker_exit_spec.rs`: 3 RED (`an exited depth/market/spot
  worker kept its slot`) → GREEN; control `a_live_depth_worker_keeps_its_slot`
  green before and after.
- R3 `futures_grid_spec.rs`: RED (3 exchangeInfo fetches for 3 bootstraps) →
  GREEN (1). `recovery_budget_spec.rs`: RED at 30.35 s → GREEN at 25.35 s.
- R2 `sampled_disposition.rs`: characterization of all 27 reasons (same
  behaviour as before; the guard is the compiler).
- R6 `transport_trail_spec.rs`: 3 cases (change-only recording, bound and
  drop count, exited worker reason).

Crate runs: `v2-market-data-binance` 280 + 3 pass. `v2-runtime-service`
(`roadmap-6-analysis`) 1245 pass; the only failures are the 3 known baseline
ones (`c1_repair_native_raw_family_loss_...`, two `rpi_depth_owner
pressure_spec`). `blocked_preselected_address_never_attempts_second_resolved_address`
is timing-sensitive and failed alone on the unchanged baseline too. Clippy
reports nothing on changed lines. The file-length ratchet lists only the
five files already over it.

6.2.2 stays OPEN 55/56 Phase 6, 199/234 overall. A future capture needs a new
build and an explicit launch decision; no capture was launched.
