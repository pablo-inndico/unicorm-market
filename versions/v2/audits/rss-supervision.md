# RSS supervisor correction for6.2.2

Status: engineering QUALIFIED; independent source ACCEPT,22 unique NEW cases
GREEN. No capture/restart or statistical admission during this correction.

The known operational defect is isolated: the optional study supervisor used a
blocking2s `subprocess.run(ps)` inside its main loop. TimeoutExpired escaped to
the terminal handler and stopped a real study despite sampled RSS far below its
limits. The sealed calendar-v3 attempt and all its outcomes remain unchanged.
The root reason for that operating-system command delay is not recorded.

Scope: [operational manifest](../contracts/manifests/rss-supervision.md).
Only `fixtures/live-procedure-study/control.py` and its new small
`rss_monitor.py` helper change operational behavior. No Rust, market source,
metric/formula/model, statistical gate, Settings snapshot or dependency change.
All1540 Rust/Cargo files and seven sealed receipts remain hash-identical.

## Corrected behavior

```mermaid
flowchart LR
    A[Existing study supervisor] --> B[One nonwaiting RSS probe]
    B --> C{Verified complete reading?}
    C -->|Yes| D[Keep original512/64MiB ceilings]
    C -->|Transient failure| E[Degraded observation; bounded retry]
    E -->|No complete reading for30s| F[Terminal stop and censored pending rows]
    D -->|Confirmed excess| F
```

One probe at a time,2s per probe,1s retry spacing, at most4096bytes of output.
Timed-out children are killed once and retained until reaped before replacement.
Read operations use nonblocking unbuffered output. Complete framing, both owned
PIDs, positive memory values and successful probe exit are required to renew
measurement authority. Missing rows never mean zero RSS. A confirmed over-cap
owned reading is terminal even in an otherwise partial/failed sample.

The30s monotonic unverified deadline is independent of retries. It is checked
before accepting late data, and sample age uses probe start. Both service and
supervisor limits remain512/64MiB. Real owned service exit is still checked
independently before memory polling. Existing Settings, disk, source/heartbeat,
interruption and112h limits remain active while RSS observation is pending.
Probe cleanup has a0.1s shutdown-only reap bound; its errors are recorded and
cannot skip mandatory service retirement.

Monitor/result expose bounded health, attempts/completions/timeouts/failures,
measurement age and cleanup state. Future source inventories include the helper,
both new proof files and operational manifest; run metadata pins rss-observer-v1
and its limits. No separate market connection, queue or domain Settings object.

## Finite TDD evidence

Evidence: `evidence/rss-supervision-2026-12-07/`. Initial causal RED groups cover
the old timeout behavior in the helper/actual controller and cleanup failure in
both boundaries. Each became GREEN after its corresponding minimal correction.

| New-only group | Cases | Body seconds |
| --- | ---: | ---: |
| Timeout recovery regression | 1 | 0.000 |
| Freshness, limits, output, process and clock controls | 9 | 0.001 |
| Actual controller integration with fake OS processes | 4 | 0.332 |
| Probe cleanup safety | 1 | 0.000 |
| Mandatory service retirement despite cleanup failure | 1 | 0.004 |
| Review: pending excess and post-read clock recheck | 2 | 0.000 |
| Review: post-I/O handoff expiry | 1 | <0.010 group |
| Review: monotonic startup, including delayed spawn | 1 | 0.014 |
| Review: unsafe pipe setup and buffered excess after read error | 2 | 0.000 |

22 unique NEW bodies passed; zero approved historical bodies or earlier GREEN
groups were replayed. Artificial clocks/processes and temporary files only;
no actual ps process, exchange connection, socket, Release build or live study.
Temporary proof directories clean themselves. No compiler artifacts were created.

Independent review initially withheld acceptance for pending over-cap stdout
and deadline gaps during startup, output reads and final handoff. Four NEW
counterexample cases were added before correction. Pending output is now drained
in at most two nonblocking reads into a4097-byte bounded buffer. Complete owned
rows enforce ceilings before probe exit. Full freshness still needs successful
exit, complete EOF/framing and both valid deadlines. A live monotonic callback is
rechecked after I/O before accepting a measurement; startup and final handoff
also recheck monotonic authority. Elapsed duration uses the monotonic clock.

An entry-only callback shim produced a causal RED showing an improperly accepted
late measurement, distinct from the initial unsupported-callback TypeError.
The first startup fixture used a hard proof guard during shutdown and reused a
closed fake probe after adding startup sampling. Those were fixture limitations;
startup now supplies a fresh fake process per probe and a bounded31s fake socket
arrival. Only the still-failing startup body was rerun; its already-GREEN handoff
sibling and the earlier16 bodies were not replayed. No production threshold was
weakened to satisfy these cases. Final source review covers the integrated code.

The final failure-path review added two NEW controls: a failed nonblocking
pipe setup quarantines stdout until child reaping; an error in a later read
cannot suppress a complete already-buffered owned-PID excess row. Neither
condition can renew complete-sample freshness. These two passed without
replaying the preceding20 bodies. The preregistered operational proof cap was
explicitly extended for each concrete reviewer counterexample, ending at22;
no statistical cohort, model or threshold changed.

The exact tests are recorded in qualification.json; do not rerun them without an
invalidating change. Source syntax, architecture/units/stable-kernel/V1 baseline,
strict OpenSpec and whitespace checks pass. Independent source review status and
final hashes are recorded with the qualification receipt.

## Limits and continuation

This removes immediate study termination from one transient memory-probe timeout.
It does not guarantee an operating system can schedule a process on time, that
a suspended machine can collect data, or that statistical acceptance will occur.
Sampled RSS ceilings are not kernel-enforced memory reservations. Sustained
unobservability and genuine data/resource failures still stop conservatively.

No campaign was launched or old outcome restored during this correction.
The completed real attempt remains interrupted with0/500 test results.6.2.2
stays OPEN55/56 Phase6,199/234 overall. A later fresh empirical attempt must pin
this qualified controller/helper and the unchanged qualified Rust/statistical
implementation. Do not apply the older controller hash as if it were current.
No automatic retry, threshold/count reduction, old-row resume or downstream
Risk/orders activation follows from operational qualification.
