# Existing-worker analytical composition — 6.3.2

This outer adapter integrates the accepted descriptive thesis, horizon opportunity
contract and explanation with native publications. It reuses the existing
`v2-analysis` worker and `LaneCache`. The normative order is Roadmap6 section2A,
6.3.1 ->6.3.2 ->6.3.3. It does not activate an empirical predictor or collect data.

## Inputs and outputs

`AnalysisComposition` owns the SAME complete `SharedSettingsSnapshot`, original
`Arc<AnalysisInputView>`, thesis, opportunity and explanation Arcs, assessment time
in canonical microseconds and conservative requested bytes. Pure
`compose_unadmitted(input, context)` reuses the existing admission, thesis,
opportunity-unavailable and explanation functions. No native metric is recomputed.
The opportunity is explicitly `NotAdmitted`, without numerical ranges. B0/B1/C1
and artifact loading remain unchanged, awaiting separately approved6.5/6.2.2.

The existing evidence owner emits only lineage metadata beside its original
`EvidenceSnapshot` cache. Single-writer odd/even publication tokens bracket native
preparation/mutation through completion of the original publication and metadata.
Readers use one attempt with `try_read`, revision/time/Settings checks and a second
token check; they never spin or wait for native preparation/recording. Metadata
contention rejects that revision rather than associating old metadata with new
values. No new source, thread, queue, reducer or history archive is created.

Producer loss notification separately revokes authority immediately, including
while the evidence worker is blocked preparing optional persistence. An in-flight
producer counter prevents acknowledging a loss before it reaches the FIFO. The
owner acknowledges only after pending loss work/retries and the FIFO are drained;
known native-window loss keeps analytical publication unavailable. Counter
exhaustion cannot wrap back into a valid certificate.

## Honest native lineage

| Owner | Preserved identity and qualification |
| --- | --- |
| Context | Actual cadence market generation/sequence/region and event/receive/tick clocks; fast/slow history generation remains absent until observed unchanged-source elapsed history is strictly greater than slow lookback plus one cadence |
| Executed flow | Actual accepted trade sequence/clocks/native route; certification epoch belongs to the processor, not the exchange socket; a full fast-window purge is required |
| Liquidity | Actual accepted current/previous book pair and full represented region; mixed generations never qualify; retained-window certification requires a full purge |

Full Settings pointer changes revoke these certificates conservatively without
resetting or changing the native calculators. Different sources retain their own
clocks, route and scope. Missing certification is explicit missing evidence; no
old history is relabeled with the current socket generation. Context's watermark
is its actual cadence observation, while the dispatch/commit also checks the
current canonical book. No display-depth setting truncates the native book.

## Dispatch, commit and reuse

The provider's latest publication is the one pending slot. One existing worker
runs one job; intermediate provider publications are coalesced. Book-specific
cadence/duplicate suppression does not prevent a newer native flow job. Existing
book transitions publish to a private worker draft during composition, then book
and analytical result commit together under ONE existing cache `try_lock`.
Settings changes may revoke old authority earlier; they do not publish an
intermediate positive result. There is no second result cache or scheduler.

The outer20,000us deadline covers book plus native composition. Completion must
still match full Settings pointer, current canonical generation/sequence, stable
native publication/loss fence, enabled capture and non-reversed/non-expired clock.
Late, superseded or panicked jobs are discarded; the identical failed revision
cannot revive through a duplicate path. Contention skips work/publication without
blocking ingestion or position supervision. Disabled/unavailable sources clear
analytical authority. A stopped worker cannot keep a fresh result indefinitely.

`LaneCache::analytical(CurrentAuthority, now)` returns the same current aggregate
Arc only after current authority and explanation reuse checks. It is an internal
read port, ready for6.3.3. No additional ANALYSIS1 field or TUI view is installed
by6.3.2. Existing Settings, Apply, session and Ctrl+P controls retain their owners.

## Shared finite resources

The existing whole-analysis8MiB cap is retained. Existing BookMetrics account for
analyzer history, full-depth market lease and worker/codec reserves. Composition
deducts another1MiB provider/overlap reserve before admitting the aggregate.
Complete Settings admission is at most128KiB each; four overlapping revisions
leave512KiB for fixed context/lineage/native overlap. A native-copy preflight caps
all six families together at128KiB and64 metrics/family BEFORE cloning. Native
values are never truncated. Unsupported capacity is unavailable locally.

The same cache stores a bounded64-sample total-job latency distribution, current
provider-publication dispatch age in microseconds, conservative ownership,
coalesced and rejected counters. Duplicate polling adds no fake latency samples.
Owned build artifacts are temporary; compact source-bound receipts are retained.

[Scope manifest](manifests/analysis-composition.md),
[acceptance](../audits/analysis-composition.md).
