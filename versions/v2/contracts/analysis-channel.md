# Unified Roadmap6 operator protocol

2026-12-03 operator clarification: use ONE traceable channel for all Roadmap6
output/control, not a new socket/endpoint per module. This extends the existing
runtime.sock transport while preserving the strict legacy SNAPSHOT message.

`ANALYSIS` returns `ANALYSIS1|<json>` through the existing connection/request
machinery. A bounded typed envelope contains protocol/measurement version,
assessment time, complete-settings revision/fingerprint, and optional typed
sections. Current `sections.book` and optional `sections.assessment` (6.3.3) carry book,
thesis/opportunity/explanation and upstream telemetry in this SAME envelope. They do not add socket paths or independent
poll requests. Unknown optional sections are ignored by older analytical readers;
unknown major versions reject only the analytical response, not the market view.

`ANALYSIS_EDIT|{"section":"book","edit":"Toggle"}` stages a typed edit via
the same existing socket; additional control sections evolve this one dispatcher.
The runtime enforces CLOSED and validates the complete staged candidate. Existing
APPLY/OPEN/CLOSE/Ctrl+P commands and old SNAPSHOT readers remain unchanged.

Envelope identity is publication/configuration identity, not a claim that all
market sources are atomic. Each section retains actual selected source IDs,
clocks, windows/formula versions, readiness and explicit failure reasons. A
section incompatible with the applied full Settings Arc is not published.
Absent/disabled/stale sections never become zero or predictive authority.

Maximum response65536 bytes, one total100ms client request budget, one analytical
read per refresh only when an analysis/settings page is visible. Serialization
is off the canonical/analysis calculation path; internal readers and predictors
share typed immutable snapshots/full Settings Arc and never parse operator JSON.
Cache access uses try_lock; bounded lag/resource metrics are computed upstream.

One composition entry, one analysis worker/cache and one operator dispatcher are
the trace path. No per-feature worker, secondary feed or parallel canonical book.
Protocol compatibility, optional section absence, invalid version/size and typed
locked settings are new local tests; no replay of previously accepted base tests.

## Trace and evolution rules

`main::handle_client` -> `book_analysis::operator::respond` -> optional typed
sections in ONE `AnalysisEnvelope`. Future6 sections extend that envelope and
this dispatcher; they must not create additional sockets or per-module client
pollers. Internal path: existing CompositionLane -> ONE LaneCache -> typed book/analytical
Arc selection. Operator attachment is specified in analysis-tui-attachment.md.
A consumer issue is traceable by section/version, Settings revision/hash, route,
generation, sequence and analytical assessment time, without chasing many feeds.

The server closes each analytical connection after its one bounded response;
write timeout100ms prevents a nonreading analytical client retaining accept.
Legacy framing is untouched. Client connect/write/read/decode share ONE100ms
absolute deadline, not a separate100ms at each stage. Existing transport tests
supply deadline behavior; a new native Unix request test covers ANALYSIS and
unsupported older services. No network credentials or Binance call is required.

Typed edits copy only the bounded external book policy and its horizon under
try_lock, prepare/validate outside that lock, then commit only if CLOSED and
policy/horizon are unchanged. Existing Apply validates/persists the COMPLETE
candidate and publishes the SAME full Settings Arc to all internal owners.
No stage edit calls SQLite or reconnects source acquisition.

## 6.3.3 attached section

Optional assessment schema1 embeds the existing ExplanationView and copied native
metrics. Its validation runs directly, without a nested serialization pass. Whole
response/current Settings/source/expiry checks precede presentation; qualified
Context/Liquidity rows bind to the canonical generation/watermark header. Flow
keeps its separate owner epoch. Omitted assessment remains compatible with old
services; unknown optional sections remain compatible with old readers. Both
new views and old book pages share ONE existing request/whole-envelope receipt.
The UI's local monotonic expiry check only hides stale external display data and
cannot calculate domain state. See analysis-tui-attachment.md.
