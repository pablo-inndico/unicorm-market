<p align="center">
  <img src="docs/assets/readme-hero.svg" alt="Unicorm Market — local-first market observation workstation" width="100%" />
</p>

# Unicorm Market — V2

A local-first Rust market-data workstation with a headless service and a separate
Ratatui terminal interface. V2 is the active implementation; `versions/v1/` is
frozen reference material. New code, tests and product documentation belong to
[versions/v2](versions/v2/).

## Latency correction checkpoint —2026-12-04

The bounded [Debug/Release diagnosis](versions/v2/audits/latency-profile-comparison.md)
removed an unconditional2ms pause while source queues still had work, using fair
rounds capped at8 and a1000us soft check. Normal editor/README startup uses Release.
Across separate120s windows, time-median rolling local p95 was128.216ms Debug,
93.484ms Release and3.1275ms corrected Release. Source age remained~338ms with the
same VPN; it includes buffering/clock offset and is not VPN-only transit.
Same complete Settings, VALID1000x1000 final books,15NEW finite cases, zero observed
evidence drops and owned cleanup.6.2.2 remains OPEN; no more capture is automatic.

## Real pilot checkpoint —2026-12-04

The short [operational pilot](versions/v2/audits/live-validation-pilot.md) completed an interrupted original15min window:
final phase704.73s/703samples,58372runtime events and VALID1000x1000book with the
same Settings identity. Source/application code stayed unchanged;9NEW finite
client cases. Memory stayed within sampled caps, but DEBUG delays were high
(last rolling canonical p95~100ms/end-to-end~314ms;35355deadline misses). This is
not release/performance or predictive acceptance. Original6.2.2 remains OPEN /
INCONCLUSIVE, phase55/56. No further capture or Risk/execution activation follows.

## Current product

V2 collects public Binance data, normalizes source identity/units, reconstructs
the canonical normal book and an independently owned RPI book when configured,
maintains bounded active windows, calculates descriptive metrics and publishes
versioned facts/quality snapshots. Settings/session/public-data commands are
validated by the service; the TUI renders its state and never owns calculations.

The optional Roadmap6 layer adds descriptive analysis, explanations and book
views to this foundation. Predictive activation, Risk, Entry, position execution
and live orders remain disabled. Formula implementations and literature do not
establish predictive edge or profitability.

Current checkpoint2026-12-04: the optional [adaptive lifecycle](versions/v2/audits/adaptive-models.md)
adds background rolling training, a frozen active/candidate comparison and whole
immutable model replacement. Settings F11 configures the default-OFF policy;
Analysis [ / ] includes its lifecycle. Ctrl+P still controls public capture.
This is explicitly **SHADOW**: the original47/48 Phase6 tasks plus8/8 adaptive
engineering tasks are implemented; genuine predictive admission6.2.2 remains OPEN.
The [phase review](versions/v2/audits/roadmap-6-review.md) and prior INCONCLUSIVE
real study retain their original scope. Risk and execution remain gated.

```mermaid
flowchart LR
    D[Existing data foundation] --> A[Existing analysis cache]
    A --> O[Online descriptive assessment]
    A -. bounded optional consumer .-> R[Compact delayed-outcome rows]
    R --> F[Earlier fit / later calibration]
    F --> C[Frozen candidate]
    C --> P[Later paired comparison]
    M[Immutable active model] --> P
    P -->|screen passes / exact parent| M
    M --> O
    O --> T[Existing ANALYSIS1 / TUI]
    P -. SHADOW lifecycle .-> T
```

Roadmap5D and Roadmap5E are closed: **115/115 original5E tasks accepted**, including
the final independent architecture, data-integrity and performance audit. The implemented boundary is acquisition,
normalization, bounded active state and descriptive metrics, with no trading
or prediction authority.

| Verification | Accepted result |
| --- | --- |
| Combined60s load9.5 | All original rates, burst, blocked-writer, fairness, latency and exact-loss gates pass; independent656 |
| Release ring9.13 | Original hard limits, local/global memory and semantic replay covered; independent664 |
| Memory under combined load |11.8MB final/60.5MB high-water including producer stacks, below64/96MiB |
| Real-source retirement |3s observation,4.1s stop within20s; ordinary owner sealed cleanup-Ok and normal-depth channel retirement |
| Functional/compatibility | Prior source-bound workspace and exact six-section OFF proofs reused; no blanket rerun |
| Independent audit/closure |Whole9.17 approved672;22requirements/111scenarios/115tasks reconciled675; owned artifacts removed674 |

Read the [release assessment](versions/v2/audits/release-ring-closure.md),
[final audit](versions/v2/audits/foundation-independent-audit.md),
[completion](versions/v2/audits/roadmap-5e-completion.md) and
[validation report](versions/v2/audits/roadmap-5e-validation.md) for exact
source identities, cohorts and limitations. These measurements do not guarantee
latency on every future host schedule. Historical failed runs remain recorded.

The [real-source report](versions/v2/audits/public-observation-live.md) retains
330s acquisition/330 cache publications and explicit RPI-bootstrap/Funding-policy
unavailability. The short stop proof does not claim every source was healthy or
every legacy thread individually joined. Credential-required live tests remain
opt-in without supplied keys; deterministic fixtures are the accepted default.

The canonical [roadmap](openspec/project/roadmap.md),
[active tasks](openspec/changes/rebuild-headless-market-workstation/tasks.md)
and [continuation](versions/v2/audits/RESUME.md) retain current acceptance status.

## Start V2

Run from this repository root, in two terminals:

```sh
cargo run --release --locked --manifest-path versions/v2/Cargo.toml -p v2-runtime-service --features roadmap-6-analysis
```

```sh
cargo run --release --locked --manifest-path versions/v2/Cargo.toml -p v2-console --features roadmap-6-analysis
```

In the TUI, close the session in Overview (`1`, `x`), configure/apply in Settings
(`3`, `a`), enable the public-feed switch there with `Ctrl+P`, then open the
applied session in Overview (`1`, `o`). `q` detaches the TUI; the service continues.
Plain `p` selects the pair. Both programs use `V2_RUNTIME_SOCKET` and default to
`versions/v2/.runtime/runtime.sock`.

Compiling5E does not enable every source. General Settings keeps the base configuration
visible; `F9` opens Positioning policy details. In Settings, `s` opens Sources;
`F2`–`F8` stage the seven observation flags and `a` applies the complete snapshot
while the session is CLOSED. ON is configuration, not proof that data is arriving.
Existing saved policies restore exactly. See the [operator guide](versions/v2/operator-guide.md) for the
actual controls, configuration limits, refresh behavior, source/access state,
recording disable, rollback and verification commands.

## Roadmap6 book analysis

The five descriptive book families are attached as an optional analysis layer:
depth by distance, band imbalance, aggregate concentration/interior spacing,
sampled same-price persistence, and fixed-region depletion/recovery. All use the
SAME complete applied Settings Arc and canonical depth up to L1000. This closes
the 24-task book slice, not the remaining prediction/model work in Roadmap6.

With the feature above, close the session, open Settings (`3`, `F10`), stage
analysis with `e` and use existing `a` Apply. `Ctrl+P` still controls public data.
Panel `6`, with `[` / `]`, shows five pages and explicit disabled/warming/stale/
budget reasons. Persistence needs its declared fast window; recovery needs an
observed depletion episode. No episode is not zero recovery.

```mermaid
flowchart LR
  Book[Existing canonical L1000 book] -. latest eligible snapshot .-> Lane[One optional bounded analysis lane]
  Settings[Complete applied Settings Arc] --> Lane
  Lane --> Cache[One immutable five-family result]
  Cache --> Port[Typed predictor selection port]
  Cache --> Channel[ANALYSIS1 on existing runtime.sock]
  Channel --> TUI[Panel 6 / Settings F10]
```

No per-module socket, collector or independent predictor feed was added.
[Channel standard](versions/v2/contracts/analysis-channel.md),
[predictor contract/study gate](versions/v2/contracts/book-predictor-extension.md),
and [attachment validation](versions/v2/audits/roadmap-6-book-attachment.md)
document provenance, bounds and remaining statistical approval. Editor tasks in
VS Code and Zed enable the feature; `V2: Test book attachment only` runs only the
new scoped checks and removes its owned build artifacts.

The next internal slice, 6.1.1–6.1.3, is also complete: versioned native baseline
contracts, causal admission and exact six-input selection, with the same complete
Settings and input Arcs. No new forecast is activated. The
[input contract](versions/v2/contracts/baseline-input-selection.md)
and [validation](versions/v2/audits/baseline-input-selection.md) record provenance
requirements, finite checks and the separate statistical approval gate.

**6.1.4 is complete:** replaceable B0/B1/C1 estimators and a separate bounded
artifact loader share the same full Settings snapshot. Artifacts prepare three
residual quantiles once; inference performs no fitting, sorting or I/O. One
optional loader worker and one outstanding load/result slot isolate slow reads.
[Estimator contract](versions/v2/contracts/baseline-estimators.md) and
[acceptance report](versions/v2/audits/baseline-estimators.md) record the 16 new
checks and measured limits. Runtime/TUI model integration and empirical model
admission remain pending.

```mermaid
flowchart LR
  Input[Existing native input / full Settings Arc] --> Model[B0 / B1 / C1 estimator]
  File[Bounded artifact / one optional loader] --> Prepared[Verified immutable model / cached quantiles]
  Prepared --> Model
  Model --> Result[Versioned result / original input Arc]
  Input --> Thesis[6.1.5 descriptive book/flow tuple / context / invalidation]
  Thesis -. future 6.3 .-> Cache
  Result --> Opportunity[6.2.1 checked H contract / range or unavailable]
  Opportunity -. future admitted composition .-> Cache[Existing analysis cache / ANALYSIS1 / TUI]
```

**6.1.5 is complete:** descriptive agreement/conflict between book and executed
flow, with measured zero distinct from unavailable data. Liquidity, spread and
fast/slow volatility remain context. The same full Settings and original input
Arcs bind support/conflict reasons, expiry and current-source invalidation. The
[contract](versions/v2/contracts/descriptive-thesis.md) and
[acceptance report](versions/v2/audits/descriptive-thesis.md) record nine new
tests and the resolved independent-review finding. This is advisory evidence,
not a forecast or order; service/TUI publication remains later 6.3.
**6.2.1 is complete:** the [horizon opportunity contract](versions/v2/contracts/horizon-opportunity.md)
preserves original terminal quantiles/expiry and rejects next-tick/wrong-H,
missing, unadmitted or invalid candidates without numeric fallback. It shares
the complete Settings and exact request/result Arcs; no predictor is activated.
[Acceptance](versions/v2/audits/horizon-opportunity.md) records nine new tests,
a bounded cohort and independent review. Real predictive connection6.2.2 still
requires6.5 admission.

**6.3.1 is complete:** [deterministic explanations](versions/v2/contracts/analysis-explanation.md)
retain support/conflict/context/missing reasons and exact original input/model/
full Settings references. Bounded external projection/roundtrip preserves closed
units and native values; no probability, attribution or market calculation is
added. [Acceptance](versions/v2/audits/analysis-explanation.md) records ten NEW
tests and resolved independent findings.

**6.3.2 is complete:** [existing-worker composition](versions/v2/contracts/analysis-composition.md)
connects native inputs, thesis, unavailable opportunity and explanation to the
SAME analysis worker/cache. Full Settings and original inputs are shared;
revoked, late or mixed results are rejected within the same memory budget.
[Acceptance](versions/v2/audits/analysis-composition.md) records thirteen NEW
finite proofs and resolved review findings.

**6.3.3 is complete:** [Analysis in the TUI](versions/v2/contracts/analysis-tui-attachment.md)
uses ONE existing ANALYSIS1 response for thesis, opportunity, six native evidence
rows and upstream latency. Press `6`: summary first, `]` for evidence, then five
preserved book pages; `[` reverses. Settings/F10, Apply/session and Ctrl+P remain.
Wide/compact views show exact values/units/reasons and revision/hash; expired or
mixed receipts hide old rows. The current range is `NOT_ADMITTED`, without numbers.
[Acceptance/screens](versions/v2/audits/analysis-tui-attachment.md) record fifteen
new proofs and resolved independent findings.

**6.4.1 is complete:** [payoff authority](versions/v2/contracts/payoff-authority.md)
separates a checked hypothetical target/stop/deadline intent from predictive path,
executable outcome and complete-cost authority. The SAME full Settings/original
input remain shared; source/identity/expiry/budget checks reject incompatible reuse.
Terminal quantiles cannot activate any payoff gate. There is no first-passage
model, net utility, order action or runtime/TUI change. [Acceptance](versions/v2/audits/payoff-authority.md)
records thirteen new proofs and a scoped independent review with no findings.
**6.4.2 is complete:** [Economics/Risk handoff](versions/v2/contracts/analysis-handoff.md)
shares one checked immutable input and the SAME full Settings with both future
consumers. Original references/current authority/expiry/budget remain validated.
Favorable direction cannot override missing or insufficient economics; only
non-entry restrictions exist here, with no Risk approval, engine or order action.
[Acceptance](versions/v2/audits/analysis-handoff.md) records thirteen new proofs and
an independent review without findings.

**6.5.1 is complete:** [compact forward evaluation](versions/v2/contracts/forward-evaluation.md)
freezes origins/roles/H, accepts only causal endpoints at artificial-clock maturity,
purges overlapping labels and pins an earlier prepared model. The SAME full
Settings is shared; fixed compact RAM rows do not retain native/deep-book history.
[Acceptance](versions/v2/audits/forward-evaluation.md) records17 new proofs and a
resolved independent publication-identity finding. No active runtime/TUI behavior
changes.

**6.0c / 6.5.2 are complete for this bounded attempt:**
[statistical comparison](versions/v2/contracts/statistical-study.md) freezes
B0/B1/C1 and four diagnostic family removals, earlier fit/calibration, matched
held-out origins and paired uncertainty. Same full Settings, compact RAM only,
no runtime/source rewrite.17 new proofs and independent corrections are recorded
in [acceptance](versions/v2/audits/statistical-study.md).
**Actual result: INCONCLUSIVE**,0eligible real rows supplied; no real numerical
comparison/model fit, scores or confidence intervals. The bounded inventory was
not exhaustive and raw archives were unread. [Actual attempt](versions/v2/research/study-b0-b1-c1-2026-12-03.json).
Authentic128fit/128calibration/500held-out observations and their frozen comparison
are still required; synthetic tests are not predictive evidence.

**6.5.3 is complete:** [analytical qualification](versions/v2/contracts/analysis-qualification.md)
checks actual cache→handoff/research joins without product source changes. Eleven
new proofs cover shared Settings, consumer failure isolation, timing and ownership;
accepted source/wire/L1000 proofs are reused. In the bounded L2 fixture, native
advancement+worker p95 is114us and downstream live requested heap returns to its
baseline. [Acceptance and limits](versions/v2/audits/analysis-qualification.md).
**6.6 is complete:** independent phase review, four narrow integrity/recovery
fixes, six NEW passing regressions and explicit deferred-item dispositions.
The SAME full Settings and nonblocking pipeline remain; no queue/connection
was added. Real predictive evidence and6.2.2 remain outstanding. See the phase
review linked above; no automatic capture/Risk/order activation follows.




```mermaid
flowchart LR
  N[Existing native owners] --> M[Bounded lineage / loss fence]
  M --> W[Existing analysis worker / full Settings Arc]
  B[Existing book analysis] --> W
  W --> R[Thesis / NotAdmitted opportunity / explanation]
  R --> C[ONE existing cache / current-authority read port]
  C --> U[ONE ANALYSIS1 response / TUI summary and evidence]
```

## Data and ownership flow

```mermaid
flowchart LR
  Sources[Existing adapters and sibling sources] --> Owners[Canonical / independent source owners]
  Owners --> State[Bounded active RAM state and pure descriptive reducers]
  State --> Snapshot[Immutable provider facts / V2 metrics / quality]
  Snapshot --> TUI[Versioned operator cache and detachable TUI]
  Owners -. optional capture .-> Storage[Base Parquet and typed companion records]
  Storage --> Replay[Causal offline verification]
```

The diagram shows responsibilities. The normal book uses its L1000 policy;
selected visible depth only changes presentation. RPI has independent sequence
and recovery ownership. Descriptive metrics have one declared owner/version.
Missing, partial, stale, lost or credential-unavailable data stays explicit.

Active windows run in memory. Fresh recording defaults OFF; old saved preferences
remain unchanged. Full previous-session recovery is deferred. Optional storage
and operator consumers remain distinct from the current live book; partial
capture cannot claim complete semantic replay. Legacy lifecycle limits and each measured cohort remain explicit in the
validation report.

## Read the current contracts

| Topic | Document |
| --- | --- |
| Operating the actual service/TUI | [Operator guide](versions/v2/operator-guide.md) |
| Construction and accepted component evidence | [V2 guide](versions/v2/README.md) |
| Ownership, source manifests and nonblocking flows | [Foundation contract index](versions/v2/contracts/market-observation-foundation.md) |
| What is acquired, reused, dataset-only or deferred | [Source ledger](versions/v2/contracts/observation-source-delivery-ledger.md) |
| Provider facts versus normalized values, metrics and quality | [Data dictionary](versions/v2/contracts/observation-data-dictionary.md) |
| All11 descriptive metric identities | [Formula catalog](versions/v2/theory/observation-formula-catalog.md) |
| Online publication and actual persistence formats | [Snapshot/recording contract](versions/v2/contracts/observation-publication-and-recording.md) |
| Project-wide additive evolution | [ADR0007](versions/v2/adr/0007-stable-kernel-additive-extension.md) |
| Ingress, RPI, OI, reducers and companion storage | [ADR0008](versions/v2/adr/0008-observation-ingress-and-companion-storage.md) |
| Settings Sources page and typed activation | [Source controls](versions/v2/contracts/operator-source-controls.md) |
| Complete immutable Settings and canonical units | [Settings](versions/v2/contracts/settings.md), [measurements](versions/v2/contracts/measurements.md) |
| Recorded latency distributions and exact limits | [Distribution coverage](versions/v2/audits/distribution-coverage.md) |
| Accepted quality gate9.10;106/115 tasks complete | [Quality evidence](versions/v2/audits/quality-gate.md) |
| Avoid unchanged retries and guessed repairs | [Failure classification](versions/v2/audits/failure-classification.md) |

## Development boundary

Follow [AGENTS.md](AGENTS.md), [V2 boundaries](versions/v2/AGENTS.md) and the
active OpenSpec artifacts. Use TDD for production changes, reviewed exact source
scopes for compatible kernel touches, bounded nonblocking handoffs and explicit
source/Settings/capture provenance. Reuse already accepted unchanged proofs.
Required final workspace, compatibility, benchmark, live and independent audit
gates remain open until their evidence actually passes.

No V1 implementation, browser UI, hidden configuration migration or implicit
source activation belongs to active V2 work. The principal README's previous
mixed V1/V2 text is preserved in the documentation preimage under V2 audit
evidence; frozen V1/reference material is not rewritten.
