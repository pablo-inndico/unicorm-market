# Bounded Debug / Release latency diagnosis

2026-12-04. Authorized maintenance of the current Phase6 foundation; no new
predictive admission or acquisition architecture. Original6.2.2 remains OPEN.

## Fixed work order and scope

1. Preserve the existing pilot and reuse its exact persisted full Settings:
   revision1, fingerprint871e780ecaa5e7b6, BTCUSDT,H600000000us. Recording stays OFF.
2. Compare the same finite local L1000 mutation/trade workload in Debug and
   Release using monotonic call timing and identical semantic end-state checks.
   This is synthetic CPU/service characterization, never real predictive data.
3. Run ONE120s public-market observation per profile, sequentially, same source,
   features, full Settings, observer executable and unchanged VPN/routing. Each
   run has <=30s startup, <=150 samples, <=155s total work and <=10s shutdown.
   Stop on Settings mismatch, source absence after30s, process/transport failure,
   resource exhaustion or cancellation. No automatic retry of external failure.
4. Correct demonstrated launch/measurement-label problems with minimal changes.
   A further120s Release run is permitted ONLY if new production processing code
   is changed after comparison; never repeat unchanged approved test bodies.
5. Review independently, report limits and retire only owned artifacts.

New fixture/tests: fixtures/latency-profile-comparison. Existing pilot transport
may be reused read-only. No raw history, new exchange connection type, training,
order, admission, Settings schema/hash change or base rewrite. Production candidates
are normal editor launch profile selection and truthful console latency labels;
any actual hot-path change requires its own narrow characterization first.

## Measurement meaning

Source-to-receive includes upstream transport, source/local clock offset and
reader buffering: receipt is currently stamped after reader dequeue. Local
receipt-to-canonical includes parsing, adapter backlog, lock waits and application
up to the existing canonical timestamp; it excludes subsequent coordinator and
handoff work. Evidence latency includes its queue residence. Existing deadline
misses use end-to-end age when source time is valid, otherwise local residence;
the250000us budget and all safety semantics remain unchanged.

The local workload's Instant span measures the complete accept_market_input
call, without network/adapter queues. Existing OpenInterest request latency
measures send() through response headers, locally; it is a request round trip
plus service time, not pure network or one-way transit. Collect actual rolling
distributions with readiness/skew, counters, depth, queues and source generation.
Never subtract unrelated p95 values or relabel a percentile of rolling p95 as a
global event percentile. Sequential live windows have different market traffic;
they cannot alone prove a causal profile speedup or a VPN-specific contribution.

## Resource and exit limits

Owned offline builds only: each <=600s, aggregate target/binaries <=1GiB, jobs2,
debuginfo0/incremental OFF in both profiles. Copy executable before retiring Debug
build products; finish all compilation before live captures. Local workload <=10s.
Service sampled RSS<=512MiB, observer<=64MiB. Retained boxed rows are bounded
before admission at150*8192B plus vector overhead; full Settings <=128KiB. The
64KiB input-frame cap and2MiB transient reserve avoid unbounded JSON retention;
this is a diagnostic ownership budget, not allocator-instrumented whole peak. Evidence
and run files <=2MiB each, logs<=256KiB/run. External watchdog samples about1Hz;
these are sampled limits, not an instantaneous allocator proof. Source outages
are reported without retrying as internal regressions. No prior test replay.

- [x] Finite new fixture checks and controlled local characterization.
- [x] Two fixed live profile observations or explicit external refusal receipts.
- [x] Minimal evidenced correction, source-bound report and independent review.
- [x] Owned processes/build/runtime artifacts retired; previous evidence preserved.

Primary references: [Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html)
and [monotonic Instant](https://doc.rust-lang.org/std/time/struct.Instant.html).

## Conditional correction activated after the two sealed windows

Both120s windows completed. Release reduced local fixture elapsed by8.24x, yet
its time-median rolling local p95 remained93483.5us (Debug128215.5us); the loop
unconditionally slept2ms after consuming at most one item per route. Correct
this single service scheduling family without changing parsers, core/domain,
Settings, queue capacities/loss semantics, source owners or evidence calculators.

Use bounded fair rounds: poll depth, futures-market, Spot and current OI once
each; repeat only while work was consumed, at most8rounds or1000us between
rounds, with no lock spanning the batch. Yield after active work; sleep2ms only
when idle. This bounds additional work, not any pre-existing synchronous call's
execution/lock time. Recheck lifecycle/Settings on the next outer turn.

Exact production scope: runtime-service/{main.rs,market_worker.rs,
market_worker_sources.rs,market_worker_open_interest/poll.rs,polling_budget.rs};
the last is a dependency-free scheduling helper with finite injected-clock tests.
Narrow RED/GREEN tests cover backlog draining, hard round count, time cutoff,
idle exit and per-round route fairness. Standalone rustc --test runs only new
cases. Then one owned Release build and the ONE conditional120s observation;
no Debug rerun, external retry or old accepted body. Seal original source/binary
binding and two windows; the corrected run has its own binding/receipt. It is
an operational before/after observation with different traffic, not causal proof
of identical live inputs or statistical acceptance.
