# Bounded study RSS observation

2026-12-07 operational correction only. The real calendar-v3 attempt is sealed
after a2s ps timeout. No new capture, readiness probe, Release build or retry is
part of this maintenance. Statistical protocol/Settings/native producers stay
unchanged. Only the optional Python controller and its new helper/proofs change.

One nonwaiting owned ps probe at a time; bounded4096-byte nonblocking stdout,
2s probe lifetime and1s retry spacing. Kill a timed-out probe once and reap it
before replacement; never accumulate observers. Last verified complete two-PID
measurement remains distinct from a partial/failed observation. Keep at most30s
of unverified monotonic time, including startup; check expiry before accepting a
late sample. Measurement age starts at probe creation, not result collection.
Exact boundary is terminal. A malformed/partial/duplicate/foreign
PID/nonpositive measurement cannot renew freshness or invent zero memory.

Confirmed service/supervisor excess remains immediately terminal at512/64MiB.
Actual owned service exit remains independently checked first. While a probe is
pending, continue existing source/heartbeat, disk/log/Settings, interruption and
112h checks. Expose bounded health/counters/age in monitor/result rather than
unbounded diagnostic history. Fail on monotonic-clock reversal.

Use artificial clocks/processes for <=22 NEW cases, <=10s per group. First pin
the existing TimeoutExpired failure causally; then recovery, exact expiry,
source/process/disk safety and memory limits. No historical approved-body replay
or exchange access. Pin helper/test/manifest in future source inventories and
record the observation-policy version/limits. Independent read-only source
review and scoped static checks close engineering, not statistical6.2.2.

The runtime is in another process; Python creates no domain queue/connection or
new Settings DTO. Process scheduling/creation by the OS is not a hard realtime
guarantee. Probe polling and output reads do not wait for completion. At shutdown
only, permit a bounded0.1s reap after kill. Preserve all sealed run receipts.
Probe-cleanup errors must be recorded without skipping mandatory service shutdown.

The Python [subprocess documentation](https://docs.python.org/3/library/subprocess.html)
distinguishes waiting `run()` from process lifecycle polling. The implementation
uses unbuffered binary output with [nonblocking pipe mode](https://docs.python.org/3/library/os.html#os.set_blocking).
No operating-system scheduling guarantee is claimed. Whole-machine suspension
can still invalidate source/heartbeat or measurement authority; those guards
remain mandatory. Memory limits are sampled ceilings, not OS-enforced reservations.

Independent review identified pending-output excess and startup/post-I/O deadline
gaps. Four additional NEW cases cover these counterexamples; do not replay the
16 already GREEN bodies. Require bounded draining while pending, monotonic
startup, fresh-clock measurement commit and pre-handoff authority checks.

Final probe-failure review adds two NEW cases only: quarantine a pipe if
nonblocking setup fails, and inspect already-buffered complete owned rows for
excess even if a later read fails. Existing20 GREEN bodies remain unreplayed.
