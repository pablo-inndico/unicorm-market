# Roadmap6 book attachment — six-task closure

2026-12-03. 6.B6.1–6.B7.3 CLOSED; total book extension24/24. The broader
Roadmap6 model/baseline work and statistical approval6.0c remain OPEN. This is
technical/descriptive acceptance, not predictive or trading admission.

## Delivered boundary

```mermaid
flowchart LR
  Source[Existing canonical book<br/>up to L1000 per side] -. latest immutable lease .-> Worker[One optional BookLane<br/>cadence / identity / time / memory gates]
  Settings[Same COMPLETE applied Settings Arc] --> Worker
  Worker --> Cache[One cached BookAnalysisSnapshot<br/>all five families / native units / provenance]
  Cache --> Port[AnalysisPublicationPort<br/>same typed Arc]
  Port --> Selection[Required / optional feature selection<br/>region / window / unit / causal admission]
  Port --> Projection[External operator projection<br/>no feature recomputation]
  Projection --> Channel[ANALYSIS1 envelope<br/>existing runtime.sock]
  Channel --> TUI[Panel6 five pages<br/>Settings F10]
```

No collector, canonical reconstruction, source policy or persistence pipeline was
rewritten. Core gained only the manifested O(1) source-state accessor and public
read-only existing book-policy validation. The base does not import concrete
analysis. Exact semantic contracts remain in order-book-analysis-plan.md and
book-predictor-extension.md under ../contracts.

| Task | Delivered and qualified |
|---|---|
| 6.B6.1 | Optional versioned combined publication; unified bounded ANALYSIS1 on existing socket; optional/unknown section, version/unit/config identity and native cached-Arc selection; native projected-row wire round trip |
| 6.B6.2 | Five column-aligned pages; imbalance-only bars; native gap/concentration/recovery/persistence reasons; Settings SELECTED/RUNTIME and revision/hash; CLOSED edits/Apply/Ctrl+P preserved; narrow/wide/tiny snapshots and finite usability preview |
| 6.B6.3 | One latest-only worker/cache, no event backlog; try_lock boundaries; fault/deadline/suppression/replacement/budget tests; finite L1000 combined cohort and continued canonical supervision with blocked observer; compact evidence/cleanup |
| 6.B7.1 | Exact cached Arc, same full Settings pointer, closed units, one-sided/Both scope, formula/feature-set/horizon/region/window, causal lineage and explicit required/optional missing selection |
| 6.B7.2 | Five sequential named hypotheses, <=2 additions per family; frozen six-input experiment unchanged; <=16 total future inference scalars including missing indicators |
| 6.B7.3 | Separate explicit finite trial/time/memory/retention approval; chronology and matched-origin diagnostics; fresh later holdout after selection; ACCEPTED/REJECTED/INCONCLUSIVE without retries |

## Operator use

Start BOTH programs with `--features roadmap-6-analysis` (includes5E), or use
updated VS Code/Zed launch tasks. Close session, Settings3/F10, `e` to stage
analysis, `a` to Apply. Existing Ctrl+P controls public capture. Panel6 and
`[`/`]` select the five pages. F10 returns to normal Settings. Full Settings
revision/hash remain visible. Enabling does not reconnect Binance or reduce
canonical depth to selected visual L5/L20.

The analysis flag defaults OFF. Old services report unsupported analysis while
normal views remain usable. Persistence needs the declared fast window and sample
coverage. Recovery needs observed depletion and retains its frozen reference.
`--` means missing; NO_EPISODE, UnsupportedRegion, NoInteriorPair, Warming,
UnknownInterval and Censored have different meanings. No UI-derived domain state.

Manual bounded renderer review used the actual Ratatui draw functions via
console/examples/book_review.rs, twelve SYNTHETIC frames (five pages + Settings
at80/160 columns). Inspected headers/value alignment, selected/runtime hash,
explicit missing reasons and scoped keys. Improved compact band formatting and
wrapped reasons after this review. 40-column tiny layouts are panic-safe but
cannot show full text; taller terminals may be required for all16 anchor rows.
This is a renderer/fixture review, not operator acceptance of a live market feed.
The native transport fixture exchanges ANALYSIS and an old-service error over a
local Unix socket; no external market was contacted.

## Finite verification

25 distinct new checks were accepted across the identity accessor(1), requested
ownership(1), feature selection(6), wire/policy(4), console(4), and actual production
lane/projection harness(9). They were executed in bounded affected slices, not as
one repeatedly run workspace suite. Sealed earlier29 kernel/7 Settings/27 affected
Settings proofs were reused unchanged. Source hashes and exact logs are in
[evidence](evidence/book-attachment-2026-12-03/proofs.json).

The standalone book-attachment-proof imports the ACTUAL production lane/projection
files. It avoids linking unrelated recorder/dataset native code. Full service and
console, including their test targets, are type-checked by strict Clippy; default
feature paths were also checked. This does not claim every old service test ran.

Final combined cohort:1400 measured L1000 calls,8 bands,16 tracked anchors and
full120s artificial fast-window history; wall583602us. Whole lane-call p50=411us,
p95=603us,p99=651us,max691us; no deadline miss. Requested owned high991824 bytes
(<8MiB), including Settings, cache/working results, deep leases, reserved temporal
capacity and stack/wire/scratch allowance. All16 anchors became ready. Canonical
revision and supervision ticks reached1450 while the observer cache was held.
This is requested-storage accounting, not measured RSS or a universal host latency
guarantee. Native exchange/market/network latency is outside this fixture cohort.

There is no storage API/worker in the new lane; the dependency guard proves that
absence. The existing source-bound blocked-writer/base-progress proofs are reused;
no unchanged recorder campaign was rerun or claimed as a new run. Blocking an
observer cannot block the canonical caller because the lane is scheduled outside
that caller and uses try_lock. Saturation coalesces eligible revisions; it never
reconstructs event-exact OFI from sampled frames.

RED evidence: missing new selection/accounting/identity APIs; late duplicate
revival; simultaneous memory/deadline incorrectly choosing DEADLINE; future event
accepted after its calculation time. Corresponding targeted GREENs are retained.
One initial combined readiness assertion failed before diagnostic counters were
printed; its unique cause was NOT established. One diagnostic cohort passed.
The deterministic late-output defect was then fixed, and a distinct changed-source
combined cohort passed with the numbers above. No unchanged retry was used to
claim the original failure never happened. A subsequent late-panic regression
confirms partial temporal mutation is invalidated; completed late work alone may
retain known samples, while its suppressed revision cannot publish later.

The sandbox denied native Unix bind with EPERM. This was classified as an
environment restriction, not a Binance/internal-calculation fault; the exact
single native test passed on the host. No connection retry campaign occurred.

Final checks: feature all-target strict Clippy, default all-target compilation,
measurement/dependency/V1/stable-kernel guards, scoped formatting, diff whitespace
and strict active OpenSpec validation. No V1 modification, live order, model fit,
external capture or raw archive. Build target remained below1GiB; compact proof
files are retained and owned target/log artifacts are removed after sealing.

## Independent review

Read-only auditor Pauli found four issues: budget precedence, whole-candidate
clone under root lock, event-after-assessment admission and recovery-anchor
instrument provenance. All were corrected. The reviewer confirmed all four
resolved with no concrete residual within that review scope. This is a scoped
attachment audit, not a new audit of all previously accepted base code.

Stage edits now copy <=8 policy edges plus horizon under try_lock, prepare/validate
outside the lock, then commit only if policy/horizon and CLOSED status still match.
Existing Apply remains the COMPLETE candidate validation/persistence authority.
Memory rejection releases its analyzer before elapsed-time handling. No separate
internal configuration object or duration conversion was introduced.

## Next and limitations

Complete only the pending estimator/model portions of6.1.1/6.1.2, then reuse-only
selection/baselines per roadmap. Book contract/port is complete; do not rebuild it.
Future consumers must retain one bounded lease, not accumulate Arcs. Total model
scalar limits belong to the future model manifest; no model assembler exists yet.
Study6.0c needs explicit actual numeric/time/chronology approval before fitting.
No forecast, predictive admission, return probabilities, Risk or trading authority
exists from this attachment. Existing source limitations and sampled-book limits
remain; alternative providers and long historical recovery stay deferred.
