# Existing-channel analytical operator attachment — 6.3.3

6.3.3 attaches the accepted6.3.2 cache to the existing console. No native metric,
model, source connection, Settings authority or execution path is added. This is
an external display boundary above the existing processing and typed read port.

## One traceable route

```mermaid
flowchart LR
  N[Existing native owners / same full Settings Arc] --> W[Existing analysis worker]
  W --> C[ONE current-result cache]
  C --> G[Typed current Settings / source / loss / expiry guard]
  G --> P[Existing explanation projection outside cache guard]
  P --> A[ONE ANALYSIS1 response: book + optional assessment]
  A --> U[Existing TUI request / whole envelope]
  U --> S[Summary: thesis / terminal range]
  U --> E[Evidence: six native readings / units / reasons]
  U --> B[Five preserved book pages / Settings F10]
```

`main::handle_client` passes the existing evidence reader into
`book_analysis::operator::respond`. Its small `attachment::capture` adapter uses
`LaneCache::analytical` with the SAME complete applied Settings Arc, current
canonical source and native/loss fence. It takes one cache try_lock and releases
it BEFORE projecting or serializing. Post-projection checks repeat full pointer,
source/fence, time, canonical age versus stale_after_us and explanation expiry.
Busy, disabled, stale, superseded or missing output has no retained numeric rows.
No new worker, cache, queue, poll schedule, socket or canonical callback is created.

The existing65536-byte `ANALYSIS1` response now optionally includes
`sections.assessment: AnalysisAssessmentView`. It contains version1, delivery
status/reason/message, current canonical generation/sequence, optional copied
`AnalysisMetricsView`, and optional ORIGINAL `ExplanationView` projection. The
metrics are already computed upstream: bounded64-sample total analytical-job
percentiles, readiness, provider dispatch age, requested bytes, coalesced/rejected
counts. The TUI never computes a percentile or health score.

The DTO preserves exact native value/quantile bits and closed units. Validation
reuses `validate_explanation_view` DIRECTLY, with no encode/decode roundtrip. It
checks Settings revision/hash, clocks/expiry, status/payload consistency, bounded
telemetry/text, and qualified Context/Liquidity generation and sequence against
the canonical header. Flow's processor epoch is independent and is not relabeled
or compared to that book generation. Section absence serializes exactly as the
old book-only response. Older readers ignore the optional section; strict legacy
SNAPSHOT and all Settings/session commands remain unchanged.

## What the operator sees

Press `6` for Analysis. Its initial page is **Thesis / Terminal range**. `]` goes
to **Evidence / reasons**, then the five existing book pages; `[` reverses. All
seven pages use the SAME received envelope/request. Settings/F10 retains the
existing complete-candidate enable/edit flow; Apply is authoritative only while
CLOSED. Ctrl+P continues controlling public capture from Settings. Existing
VS Code/Zed tasks already build service and console with roadmap-6-analysis.
Restart both processes with those tasks to use the updated binary.

| Surface | Meaning |
| --- | --- |
| Header | Runtime delivery status, actual pair/H, revision/hash; full viewport adds canonical generation/sequence/message |
| Thesis | Precomputed advisory agreement/conflict and original explanatory text; never a profit probability |
| Terminal range | Current `UNAVAILABLE / NOT_ADMITTED` reason; original q10/q50/q90 and model identity only if a future admitted result supplies them |
| Evidence | Six ordered native values, units, role and failure code; wide view includes owner generation/sequence; missing is `--`, never zero |
| Delivery | Upstream analytical p50/p95/p99/readiness, dispatch age, ownership/coalescing/rejection; compact retains p95 and range reason |

Green means qualified/available, yellow conflict or degradation, red unavailable.
These colors never approve execution. No chart or score is fabricated from six
heterogeneous readings. Units remain native; only shared duration formatting is
used. Sub-millisecond values remain visible as microseconds instead of `0ms`.

## Compact and stale display behavior

Columns use Ratatui Table constraints; headers/value units share exact offsets,
and wide numbers align right. Compact layouts use two-line rows when space
permits; short content uses six one-line value-or-native-reason rows and reduced
chrome. The actual80x24 App's50x16 content region displays all six. Below40x15
content an explicit resize notice replaces data. Reduced detail never looks like
a complete but silently clipped table.

BookControls stores one whole decoded envelope and borrows its sections on draw.
The old BookView rendering API is preserved, with a borrowed entry to avoid
cloning it on every frame. One existing100ms absolute connect/write/read/decode
budget applies per visible-page refresh. There is no per-section query or replay.
Failed ordinary receipts, changed applied Settings/session/generation and expired
analytical leases hide retained rows. Monotonic elapsed time since request START
conservatively advances the server receipt clock; the original expiry is never
renewed. This is transport presentation safety, not local market-state inference
or reconstruction of internal Settings. The headless runtime works independently
of terminal drawing, detach, resize and backpressure.

The current opportunity intentionally remains NotAdmitted: no prediction, barrier,
probability, fees, Risk action or order is activated.6.2.2 still needs6.5 empirical
admission and separately authorized6.0c study. Next6.4.1/6.4.2 define the later
payoff-authority/handoff contracts without equating endpoint quantiles to hit odds.

[Exact scope](manifests/analysis-tui-attachment.md),
[acceptance and screens](../audits/analysis-tui-attachment.md).
