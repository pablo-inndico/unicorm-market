<p align="center">
  <img src="docs/assets/readme-hero.svg" alt="Unicorm Market — Observe. Explain. Simulate. A local-first Market Intelligence Workstation." width="100%" />
</p>

<h1 align="center">Unicorm Market</h1>

<p align="center">
  <strong>Understand the market. Explain the decision. Measure the outcome.</strong><br />
  Live public market data · Independent Risk · Local Shadow Simulation
</p>

<p align="center">
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/Rust-2024_edition-dea584?style=flat-square&amp;logo=rust&amp;logoColor=white" alt="Rust 2024 edition" /></a>
  <a href="versions/v2/Cargo.toml"><img src="https://img.shields.io/badge/V2-Rust_headless_runtime-dea584?style=flat-square&amp;logo=rust&amp;logoColor=white" alt="V2 Rust headless runtime" /></a>
  <a href="versions/v2/crates/console"><img src="https://img.shields.io/badge/V2-ratatui_TUI-0f766e?style=flat-square" alt="V2 ratatui TUI" /></a>
  <a href="versions/v1"><img src="https://img.shields.io/badge/V1-frozen_reference-64748b?style=flat-square" alt="V1 frozen reference" /></a>
  <a href="docs/adr/0004-simulation-first.md"><img src="https://img.shields.io/badge/Execution-Shadow_only-65cbb2?style=flat-square" alt="Execution: Shadow only" /></a>
</p>

<p align="center">
  <a href="openspec/project/roadmap.md"><img src="https://img.shields.io/badge/V2_Roadmap-5C_complete-2e8b57?style=flat-square" alt="V2 Roadmap 5C complete" /></a>
  <a href="versions/v2/audits/roadmap-4-review.md"><img src="https://img.shields.io/badge/Roadmap_4-audited-2563eb?style=flat-square" alt="Roadmap 4 audited" /></a>
  <a href="versions/v2/audits/roadmap-5-review.md"><img src="https://img.shields.io/badge/Roadmap_5-audited-2563eb?style=flat-square" alt="Roadmap 5 audited" /></a>
  <a href="versions/v2/audits/roadmap-5b-review.md"><img src="https://img.shields.io/badge/Roadmap_5B-audited-2563eb?style=flat-square" alt="Roadmap 5B audited" /></a>
  <a href="versions/v2/audits/roadmap-5c-review.md"><img src="https://img.shields.io/badge/Roadmap_5C-audited-2563eb?style=flat-square" alt="Roadmap 5C audited" /></a>
</p>

<p align="center">
  <a href="#overview">Overview</a> ·
  <a href="#roadmap">Roadmap</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="#documentation">Documentation</a>
</p>

---

## Contents

1. [Overview](#overview)
2. [Current capabilities](#current-capabilities)
3. [Roadmap](#roadmap)
4. [Quick start](#quick-start)
5. [Operator workflow](#operator-workflow)
6. [Architecture](#architecture)
7. [Technology and repository map](#technology-and-repository-map)
8. [Development and verification](#development-and-verification)
9. [Documentation](#documentation)
10. [Research principles](#research-principles)
11. [Academic bibliography](#academic-bibliography)

## Overview

**Unicorm Market is a local-first quantitative decision workstation** that turns live Binance Futures market data into an explainable market view, independent risk assessments, and simulated trading outcomes. It connects market microstructure research with an auditable runtime: observe the order book and order flow, build evidence, evaluate whether an opportunity is safe and executable, and measure what happens next.

The native desktop application brings market state, evidence, decision explanations, account risk, and Shadow Simulation into one operator interface. Intelligence proposes a market belief; Risk can veto it; execution assessment checks whether the opportunity remains viable. Only a qualified final decision can open a simulated position.

**V1 ends at simulation.** Market inputs are live and public; order management stays local. The application does not submit exchange orders. Implemented mechanisms and literature references do not establish predictive edge or profitability; the current roadmap is focused on collecting the evidence needed to evaluate the system.

**V2 is the active implementation.** It is being rebuilt as a headless,
local-first Rust runtime with a separate snapshot-driven terminal operator
surface. The TUI never calculates or mutates domain state locally, but it does
send typed Settings, session, and public-data lifecycle commands to the runtime.
V1 remains frozen as a reference and may be consulted or reused, but active
changes belong under `versions/v2/`.

## V2 Status — Roadmap 5C Complete

Roadmaps 5/5A establish one operation horizon, policy-derived fast/slow market
contexts, and runtime-owned market observability. Roadmap 5B adds a finite,
point-in-time evidence collection pipeline over real Futures, Spot, and sampled
open-interest public inputs. Roadmap 5C standardizes the quantitative units
carried across every current V2 production module. It does not claim predictive value or complete
Intelligence, Risk, Entry, or Execution; those authorities remain behind later
roadmap gates.

| Boundary | Status | Contract |
| --- | --- | --- |
| Normalized event ingress | Complete | Ordered, validated events with source, timestamps, freshness, and failure state. |
| Public market adapter | Complete | Bounded WebSocket plus public snapshot ingestion with no credentials or orders. |
| Local order book | Complete | Snapshot-plus-delta reconstruction with sequence-gap recovery and L1/L5/L10/L20 views. |
| Canonical admission | Complete | Stale events are rejected before canonical state changes. |
| Derived work | Complete | Publication, persistence, and diagnostics have independent finite queues. |
| Critical path | Complete | Canonical state and supervision never wait for derived consumers or rendering. |
| Runtime telemetry | Complete | Source, receive, canonical, evidence, and persistence clocks remain distinct; bounded source/stage distributions expose readiness, counts, percentiles, skew, queues, deadline misses, and supervision age. |
| Operator surface | Complete | The TUI attaches to the service and renders runtime-provided state; it owns no domain authority. |
| Market evidence | Complete for collection quality | Flow, liquidity, derivatives, partial forced flow, spot/perpetual confirmation, and volatility/activity context retain provenance and limitations. |
| Research datasets | Complete for collection infrastructure | Bounded segmented Parquet recording with checksums and explicit incomplete manifests. |
| Measurement contract | Complete | Versioned microseconds, basis points, fractions/ratios, quote-per-base prices, base quantities, quote amounts, typed unit codes, and guarded conversions. |
| Decision authority | Deferred | Roadmap 6+; no Intelligence, Risk, Entry, Execution, or live-order authority is enabled. |

### V2 Roadmap 4 runtime flow

```mermaid
flowchart LR
    A[Public market adapter] --> B[NormalizedEvent]
    B --> C{Canonical coordinator}
    C --> D[Canonical state]
    C --> E[Position supervision]
    C --> P[Publication queue\ncoalesce latest]
    C --> S[Persistence queue\ndrop when full]
    C --> X[Diagnostics queue\ndrop when full]
    P --> PW[Publication worker]
    S --> SW[Persistence worker]
    X --> XW[Diagnostics worker]
    C --> O[Reusable processed observation]
    O -. capacity-one try_send .-> VP[Secondary visual projector]
    VP --> T[Cached operator snapshot]
    T --> R[Unix socket]
    R --> U[ratatui TUI\nsnapshot view + typed controls]
```

The solid path is the critical in-memory path. The three derived queues are
finite and observable; a slow or blocked consumer cannot stop canonical
admission or supervision. The dotted visual path is also optional: it may drop
display frames when saturated, while canonical data and later decision stages
continue from the reusable processed observation. TUI snapshot reads use the
cache and never lock the canonical runtime. That operator cache is separate
from the publication, persistence, and diagnostics queues: the TUI observes
their counters but does not drain them. Concurrent TUI reads cannot discard a
newer complete cache snapshot.

### V2 bounded queue policy

```mermaid
flowchart TD
    E[Accepted canonical envelope] --> Q{Derived queue has capacity?}
    Q -- Yes --> H[Enqueue]
    Q -- No / publication --> C[Remove older publication\ncoalesce latest]
    Q -- No / persistence --> D[Drop persistence item\nincrement drops]
    Q -- No / diagnostics --> X[Drop diagnostic item\nincrement drops]
    H --> M[Update depth, high-water, oldest age]
    C --> M
    D --> M
    X --> M
    M --> O[Expose HEALTHY / DEGRADED / SATURATED]
```

### V2 Roadmap 5 context flow

```mermaid
flowchart LR
    S[Immutable Settings snapshot<br/>one operation horizon] --> P[ContextWindowPolicy v1]
    P --> F[FastContext<br/>spread · depth · microprice · imbalance]
    P --> L[SlowContext<br/>volatility · persistence · regime]
    M[Canonical local order book] --> F
    M --> L
    F --> E[Readiness · coverage · signal life]
    L --> E
    E --> A[OperationProfile authority]
    A --> U{Target / stop / timeout available?}
    U -- No --> N[UNAVAILABLE / no entry authority]
    U -- Yes --> D[Future opportunity + Risk stages]
```

The slow context is retained only if this evidence can later be shown to add
value after costs and uncertainty; it is not a second trading strategy.

### V2 Roadmap 5B evidence flow

```mermaid
flowchart TD
    F[Binance Futures public streams] --> N[Normalized point-in-time events]
    S[Binance Spot public streams] --> N
    O[Bounded open-interest poller] --> N
    N --> C[Canonical market acceptance]
    C --> B[Sequence-valid book and context]
    C -. bounded try_send .-> E[Market Evidence stage]
    B -. reusable snapshots .-> E
    A[Exact shared SettingsSnapshot] --> C
    A --> E
    E --> V[Versioned EvidenceSnapshot]
    V -. observer snapshot .-> T[Ratatui Market workspace]
    V -. bounded try_send .-> P[Segmented Parquet recorder]
    P --> M[Checksummed completeness manifest]
    V --> H[Roadmap 6.0a holdout and ablation gate]
```

Both dotted lanes are secondary. If evidence projection or dataset recording
falls behind, it drops work and reports incomplete coverage instead of slowing
canonical market processing or supervision. Every internal module sees the
same immutable Settings snapshot; reduced DTOs exist only at the external
Binance boundary and retain the originating revision and fingerprint.

Runtime health receives complete bounded distributions for Futures public,
Futures market, Spot, sampled Open Interest, canonical work, end-to-end age,
Market Evidence, and the dataset recorder. Empty or thin windows are labeled
`NO_SAMPLES` or `WARMING`; remote clock reversal is `CLOCK_SKEW`. The console
does not replace absent measurements with zero or compute its own percentiles.

### V2 non-blocking supervision sequence

```mermaid
sequenceDiagram
    participant I as Ingress
    participant C as Coordinator
    participant V as Canonical state
    participant R as Position supervision
    participant Q as Derived queues
    participant T as Runtime snapshot
    participant U as TUI

    I->>C: NormalizedEvent
    C->>C: Validate revision and clocks
    C->>V: Accept canonical revision
    C->>R: Keep supervision tick available
    C-)Q: Offer publication/persistence/diagnostics
    Q-->>C: Enqueued, coalesced, or dropped
    C->>T: Refresh lag and queue telemetry
    T-->>U: Snapshot over Unix socket
    Note over V,R: Never wait for storage, diagnostics, or rendering
```

Roadmap 5 derives a 120-second fast context and 3,600-second slow context
from the default 600-second operation horizon. The TUI exposes measured
coverage, warm-up, signal life, explicit cost/uncertainty, and unavailable
target/stop/timeout authority. The slow window is evidence for regime and
persistence analysis, not a claimed predictive edge. Evidence is recorded in
the [Roadmap 3 auditor review](versions/v2/audits/roadmap-3-review.md),
[Roadmap 4 auditor review](versions/v2/audits/roadmap-4-review.md), and
[Roadmap 5 auditor review](versions/v2/audits/roadmap-5-review.md). Roadmap 5B
collection quality is documented in the
[evidence registry](versions/v2/theory/institutional-market-evidence-registry.md),
[collection-quality report](versions/v2/audits/roadmap-5b-collection-quality.md),
and [auditor review](versions/v2/audits/roadmap-5b-review.md); executable
requirements remain in the [OpenSpec change](openspec/changes/rebuild-headless-market-workstation/).

### V2 Roadmap 5C measurement flow

```mermaid
flowchart LR
    X[Exchange units] -->|checked adapter conversion| M[measurement-contract-v1]
    I[Operator input units] -->|normalize once| M
    M --> S[Canonical immutable Settings snapshot]
    S --> R[Canonical runtime and evidence]
    R --> W[Versioned wire]
    R --> D[Parquet + manifests]
    W --> T[Read-only TUI labels]
```

The canonical definitions are in the
[measurement contract](versions/v2/contracts/measurements.md), with the
architecture decision in
[ADR 0005](versions/v2/adr/0005-canonical-internal-measurements.md) and the
validation verdict in the
[Roadmap 5C auditor review](versions/v2/audits/roadmap-5c-review.md).

## Current Capabilities

The following mechanisms are present in the repository. Their availability depends on configuration, input readiness, and the applicable safety gates; implementation does not imply that every capability has completed forward validation.

| Area | What the workstation provides | Detailed reference |
| --- | --- | --- |
| **Market data** | Public streams, normalized events, sequence-safe book reconstruction, freshness checks, and bounded snapshot recovery. | [Data flow](docs/architecture/realtime-analysis-flow.md) · [Recovery](docs/operations/nonblocking-external-work.md) · [Liquidation-source limits](docs/market-data/liquidation-events.md) |
| **Microstructure and market state** | Queue imbalance, microprice, flow and price-response evidence, liquidity and volatility context, reusable horizons, and explainable state transitions. | [Feature formulas and provenance](docs/theory/realtime-features.md) · [Model/proxy governance](docs/theory/online-model-governance.md) |
| **Intelligence** | Versioned beliefs with agreement, conflict, freshness, directional context, and invalidation conditions. | [Scoring and directional assessment](docs/intelligence/externalized-scoring-and-directional-assessment.md) |
| **Independent Risk** | Account-margin safety, session and per-trade limits, cost and data-quality vetoes, recovery supervision, and residual risk memory. | [Account safety](docs/theory/account-margin-safety.md) · [Execution safety](docs/risk/rtr-021-023-execution-safety.md) · [Risk memory](docs/risk/risk-memory-governor.md) |
| **Entry and execution** | Risk-owned parent plans, bounded schedules, tactical expiry, and explicit `NO_TRADE`. Thesis confirmation is implemented with diagnostic comparisons; governing use requires a passing exact validation slice. | [Contracts](docs/entry-timing-contracts.md) · [Parent authority](docs/entry-timing-theory.md) · [Confirmation gate](docs/theory/thesis-timing-confirmation.md) |
| **Shadow Simulation** | Local fill and cost modeling, stop/target/timeout lifecycle, protective actions, PnL, MAE/MFE, and execution-quality observations. Current campaign outcome coverage remains open. | [Fill assumptions](docs/simulation/fill-model-assumptions.md) · [Execution quality](docs/simulation/execution-quality.md) · [Economic governance](docs/economic-trade-governance.md) |
| **Persistence and replay** | Operational audit, versioned inputs, configuration/history restoration, dataset recording infrastructure, and bounded evidence diagnostics. | [Retention and lineage](docs/storage/raw-event-retention.md) · [Trade audit](docs/operations/shadow-trade-auditability.md) · [Evidence review](docs/operations/shadow-evidence-baseline.md) |
| **Desktop and diagnostics** | Operate, Analyze, Positions, and Settings views; shared decision summaries; local read-only current-state diagnostics. | [Presentation system](docs/operations/desktop-presentation-system.md) · [Diagnostic MCP](docs/operator/live-diagnostic-mcp.md) |
| **Research foundations** | Dataset assembly, forward labels, temporal validation, baseline evaluation, and versioned model contracts, subject to roadmap deferrals. | [Research pipeline](versions/v1/research/README.md) · [Theory and validation catalog](docs/README.md#features-intelligence-and-model-governance) |

## Roadmap (V2 active; V1 historical)

> **V2 frontier: Roadmap 5C measurement standardization is complete; Roadmap 6.0 is next.** The [V2 roadmap](openspec/project/roadmap.md) and [OpenSpec change](openspec/changes/rebuild-headless-market-workstation/) are the canonical sources for active work. The older operating roadmap and capability reports describe the frozen V1 evidence campaign and must not be read as authorization to modify V1.

The table below is retained as historical V1 product evidence. It is not the active V2 implementation plan.

| Phase | Status | Objective | Exit gate |
| --- | --- | --- | --- |
| **1 · Safe, durable Shadow operation** | Complete | Enforce account-margin and liquidation safety; restore configuration and historical records across restarts. | Unsafe entries are blocked, protective supervision remains active, and account-health evidence is auditable. Old simulated positions are not resumed after restart. |
| **2 · Honest timing under the existing thesis** | Complete | Separate the principal thesis from short-horizon adversity, tactical expiry, and entry confirmation. | Timing paths are reproducible, stale tactical plans expire, and runtime freshness budgets remain satisfied. |
| **3 · Shadow evidence baseline** | **In progress** | Collect clean public-input evidence and review decisions, vetoes, timing, replay, costs, and outcomes. | Reproducible evidence across available market sides and slices, complete lifecycle/outcome/cost coverage, and bounded non-blocking operation. |
| **4 · One optional online diagnostic** | Deferred until Phase 3 passes | Evaluate one causal, fixed-configuration BOCPD/changepoint deterioration diagnostic. | A frozen candidate receives an immutable pass, rejection, or inconclusive verdict under temporal, safety, value, and runtime gates. |
| **5 · V1 product review** | Pending Phase 4 verdict | Assess operator usefulness, explainability, safety, and reproducibility from captured evidence. | A written V1 report states demonstrated behavior, limitations, and the next proven product gap. Live execution remains disabled. |

### Where Phase 3 Stands

The latest selected campaign contains **43,486 decisions** across BTCUSDT, ETHUSDT, and SOLUSDT: **42,420 directional decisions** and **1,066 neutral decisions**. The current diagnostic classifies the directional population as contract-consistent entry scarcity; every directional decision reproduces the same safe `NO_TRADE` in replay. These figures come from the [reconciled campaign report](openspec/changes/archive/2026-09-08-collect-phase3-reconciled-lifecycle-evidence/evidence/phase3-reconciled-campaign-operator-report.md), [no-trade replay report](openspec/changes/archive/2026-09-08-restore-phase3-no-trade-replay-evidence/evidence/no-trade-replay-operator-report.md), and [latest eligibility-scarcity verdict](openspec/changes/archive/2026-09-08-diagnose-phase3-entry-eligibility-scarcity/evidence/phase3-entry-eligibility-operator-report.md).

| Evidence axis | Current result |
| --- | --- |
| Formula consistency and causal Risk | Passed for the applicable selected population. |
| Causal timing audit | Passed for preserving the causal record; timing remains explicitly unavailable, with no entry authority created. |
| Natural market sides and capture health | Passed for selected sources, with both natural `LONG` and `SHORT` observations. |
| Deterministic replay | Passed for all 42,420 directional `NO_TRADE` decisions; neutral decisions remain ineligible. |
| Completed Shadow lifecycles, outcomes, and explicit costs | **Open.** No Shadow position was opened in the selected campaign. |

**Next dependency:** `define-phase3-entry-opportunity-evidence-objective` — specify one finite opportunity-evidence objective with independent rationale, preserving validated `NO_TRADE`, existing thresholds, and Risk authority. The exhausted campaign must not be repeated automatically. This is the next specification objective named in the roadmap, not a completed implementation.

The [current change map and evidence lineage](openspec/project/operating-roadmap.md#current-change-map) record the full campaign and diagnostic history. Completing those changes has **not** closed the Phase 3 product gate.

### Documents Behind the Current Work

| Workstream in the operating sequence | Read together | Meaning for the current phase |
| --- | --- | --- |
| Phase 1 safety foundation | [Margin parity ADR](docs/adr/0015-shadow-margin-decision-parity.md), [account safety](docs/theory/account-margin-safety.md), and [advisory fixture review](docs/research/account-margin-advisory-rollout.md) | Documents the shared safety contract and deterministic fixture evidence; fixture coverage is distinct from a forward trade population. |
| Phase 2 timing foundation | [Confirmation theory](docs/theory/thesis-timing-confirmation.md), [validation report](docs/reports/thesis-timing-confirmation-validation-2026-09-06.md), and [rollout/rollback guide](docs/operations/soft-timeout-entry-timing-rollout.md) | Implementation is closed in diagnostic Shadow mode; no real market slice is promoted by that closure. |
| Phase 3 capture integrity | [Evidence-review guide](docs/operations/shadow-evidence-baseline.md), [non-blocking recovery acceptance](docs/reports/nonblocking-depth-recovery-acceptance-2026-09-06.md), and [durable shutdown acceptance](docs/reports/bounded-shadow-capture-shutdown-acceptance-2026-09-06.md) | Explains the collection framework and corrections that made bounded captures reviewable. |
| Phase 3 economic and replay evidence | [Parent-plan diagnostic guide](docs/operations/parent-plan-economics-diagnostic.md), [economic contract](docs/economic-trade-governance.md), and [evidence lineage](docs/README.md#current-phase-3-evidence-lineage) | Separates the initial insufficient-evidence report from later formula reconciliation, safe no-trade replay, and entry-scarcity diagnosis. |
| Next Phase 3 objective | [Canonical next dependency](openspec/project/operating-roadmap.md#current-change-map), [parent authority](docs/entry-timing-theory.md), and [runtime guardrails](docs/performance/runtime-stabilization-contract.md) | Specify one finite opportunity-evidence objective while preserving thresholds, Risk authority, and bounded operation. |

The [complete documentation index](docs/README.md) connects all guides, theory notes, ADRs, dated reports, and design artifacts. Historical report instructions and model-promotion proposals must be read against the current operating roadmap before selecting new work.

### Explicitly Deferred

- Live execution, exchange credentials, and account order submission.
- Model promotion or automatic expansion of decision authority before evidence gates pass.
- Offline-trained ML, historical parameter fitting, and profit-driven hyperparameter search.
- Additional predictive families such as queue-reactive models, Hawkes processes, flow toxicity, or thesis-survival models before the initial diagnostic receives a verdict.

## Quick Start

Run commands from the repository root. Local development requires:

- Rust with Cargo, `rustfmt`, and Clippy, supporting the workspace's **2024 edition**.
- Node.js and npm for the desktop frontend and Tauri CLI.
- Native build tools and platform dependencies for Tauri 2; on macOS, this includes Xcode Command Line Tools.
- Python 3 for research tests and the complete verification command.
- Network access for dependency installation and Binance public market inputs.

### V2 headless runtime and TUI

Roadmap 3 is exercised as two independent processes. The runtime owns state;
the console attaches to it and can be closed without stopping the service.

```bash
# Terminal 1: headless runtime authority with public market data
V2_MARKET_LIVE=1 cargo run --offline --manifest-path versions/v2/Cargo.toml -p v2-runtime-service

# Terminal 2: snapshot-driven operator surface
cargo run --offline --manifest-path versions/v2/Cargo.toml -p v2-console
```

Without `V2_MARKET_LIVE=1`, the service runs with market ingestion disabled for
offline/runtime-contract testing. With it enabled, the runtime connects to
public Binance Futures streams and publishes a local Unix-socket snapshot at
`versions/v2/.runtime/runtime.sock`. The snapshot contains canonical
revision, supervision age, queue depth/capacity, queue degradation counters,
latency summaries, deadline misses, and the bounded real-market visualization
read model. Press `2` in the console to open Market: it shows the observed
last trade/mark, change with its explicit reference interval, a primary bid/ask
ladder, cumulative quote-depth bars, and adjacent context metrics with source,
freshness, sequence, and validity. The previous observed-price chart was
retired because it consumed space without adding authority; future downstream
module evidence may use that region only after it exists in a versioned runtime
snapshot. No live exchange order is submitted.

The Settings panel can also toggle the public Binance feed at runtime with
`Ctrl+P`. The toggle is rejected while the session is `OPEN`; it affects market
ingestion only, is not persisted in the Settings snapshot, and never enables
live orders.

Settings uses one auditable authority chain: editable candidate -> persisted
snapshot -> runtime-applied snapshot -> OPEN-pinned snapshot. The panel shows
selected and runtime values plus saved/applied revision and fingerprint, and
marks future Risk/Execution consumers as deferred instead of claiming that a
persisted value is already enforced.

Overview groups session authority, market readiness, pipeline readiness, and
the next safe action. Settings separates lifecycle identity, market input,
operation/context, costs/policy, and controls. Both views switch to a
deterministic compact layout instead of wrapping dense mixed columns.

The chart and ladder are runtime-owned evidence, not a trading signal. When
the book is stale, unavailable, or recovering from a gap, the Market workspace
labels retained values `LAST KNOWN · NON-AUTHORITATIVE` and shows the runtime
reason instead of inventing a neutral replacement.

### Frozen V1 desktop reference

Install the locked frontend dependencies and launch the native desktop application:

```bash
./scripts/unicorm.sh setup-ui
./scripts/unicorm.sh ui
```

The native app starts the public-market runtime with `BTCUSDT` as the default symbol and runs Shadow Simulation only. The launcher also installs frontend dependencies automatically when `node_modules` is missing.

For a browser UI preview:

```bash
./scripts/unicorm.sh web
```

The preview is served at `http://localhost:4173`. The public-market runtime runs inside the **native Tauri shell**; the browser preview alone does not start it.

Build the native application:

```bash
./scripts/unicorm.sh build-desktop
```

On macOS, the application bundle is written under `versions/v1/apps/desktop/src-tauri/target/release/bundle/macos/`.

## Operator Workflow

1. **Configure the session.** Review the symbol, principal and supporting horizons, capital, risk budget, and applied cost policy. The [economic governance note](docs/economic-trade-governance.md) distinguishes fixed fee/slippage baselines from observed costs; displaying a cost does not make it operator-editable. Configuration forms part of the audit record.
2. **Check readiness.** Observe connectivity, book validity, freshness, and horizon warm-up. Missing or degraded inputs remain explicit.
3. **Inspect the explanation.** Read market state, supporting and conflicting evidence, Risk vetoes, and execution assessment together.
4. **Observe the decision.** `Enter`, `Watch`, and `Reject` express the decision path; an authoritative `NO_TRADE` is a valid outcome. A favorable thesis alone does not authorize entry.
5. **Review Shadow behavior.** Qualified entries are evaluated against subsequent public prices. Risk remains active and can hold, reduce, take partial profit, or exit a simulated position.
6. **Audit the evidence.** Review persisted configuration, decision inputs, action reasons, and available outcomes. The current evidence gap is documented in the [roadmap](#roadmap).

## Architecture

The workstation uses **hexagonal architecture with typed domain events**. V2 is the active headless runtime; exchange connectivity, storage, model integrations, and operator presentation sit behind ports and adapters. The older product-flow diagram is retained below as a frozen V1 reference.

### Historical V1 product flow

```mermaid
flowchart LR
    A[Binance public data] --> B[Normalized events and book state]
    B --> C[Features and market state]
    C --> D[Evidence and MarketBelief]
    D --> E[Independent Risk]
    E --> F[Execution assessment]
    F --> G[Final decision]
    G --> H[Local Shadow Simulation]
    H --> E
    G -. Bounded audit handoff .-> I[(SQLite)]
    H -. Lifecycle audit .-> I
    B -. Dataset recording .-> J[(Parquet)]
    G -. Publication .-> K[Desktop UI]
    H -. Publication .-> K
```

> **Intelligence may propose. Risk may veto. Execution may reject. Only the final decision may open a Shadow trade.**

Market processing is incremental and bounded. Snapshot requests, metadata work, persistence, and UI publication use asynchronous handoffs so canonical ingestion, control, Risk, and position supervision do not wait for external work. See [runtime flow](docs/architecture/realtime-analysis-flow.md) and [non-blocking external work](docs/operations/nonblocking-external-work.md).

Simulation and any future live adapter must use the same decision pipeline and execution port. Live execution remains outside V1.

## Technology and Repository Map

| Layer | Technology | Location |
| --- | --- | --- |
| **Active V2 runtime** | Rust, Cargo workspace, typed events, bounded coordinator, Unix socket service | [versions/v2/crates/runtime-core/](versions/v2/crates/runtime-core/) · [versions/v2/crates/runtime-service/](versions/v2/crates/runtime-service/) |
| **Active V2 operator surface** | Rust, ratatui, crossterm, snapshot-only rendering plus typed runtime controls | [versions/v2/crates/console/](versions/v2/crates/console/) |
| Frozen V1 domain/runtime | Rust, typed events and ports | [versions/v1/crates/](versions/v1/crates/) |
| Frozen V1 desktop | Tauri 2, SolidJS, TypeScript, Vite, Tailwind CSS, uPlot | [versions/v1/apps/desktop/](versions/v1/apps/desktop/) |
| Operational persistence | SQLite, WAL, versioned migrations | [versions/v1/crates/sqlite-adapter/](versions/v1/crates/sqlite-adapter/), [migrations/](migrations/) |
| Dataset recording | Parquet adapter and dataset contracts | [versions/v1/crates/parquet-adapter/](versions/v1/crates/parquet-adapter/) |
| Offline research | Python standard-library pipeline and tests | [versions/v1/research/](versions/v1/research/) |
| Model contracts | Optional model boundary and artifact metadata | [versions/v1/crates/models/](versions/v1/crates/models/), [versions/v1/models/](versions/v1/models/) |
| Local diagnostics | Operator diagnostics and MCP adapter | [docs/operator/live-diagnostic-mcp.md](docs/operator/live-diagnostic-mcp.md) |
| Planning and governance | OpenSpec requirements, changes, and operating roadmap | [openspec/](openspec/) |
| Engineering reference | ADRs, theory, operations, and validation reports | [docs/](docs/) |
| Development tooling | Launchers, checks, and Zed tasks | [scripts/](scripts/), [.zed/tasks.json](.zed/tasks.json) |

## Development and Verification

| Command | Purpose |
| --- | --- |
| `cargo test --offline --manifest-path versions/v2/Cargo.toml --workspace` | Run the complete V2 runtime, service, and TUI test suite. |
| `./scripts/check-v2-architecture.sh` | Verify V2 dependency and V1 isolation boundaries. |
| `openspec validate rebuild-headless-market-workstation --type change --strict` | Validate the active V2 change artifacts. |
| `./scripts/unicorm.sh status` | Show available runtime capabilities and execution boundary. |
| `./scripts/unicorm.sh setup-ui` | Install desktop dependencies with `npm ci`. |
| `./scripts/unicorm.sh check-rust` | Check source length, formatting, Clippy, builds, and Rust tests. |
| `./scripts/unicorm.sh test-rust` | Run Rust tests. |
| `./scripts/unicorm.sh test-ui` | Run desktop UI tests with Vitest. |
| `./scripts/unicorm.sh check-desktop` | Compile-check the native Tauri shell. |
| `./scripts/unicorm.sh build-ui` | Type-check and build the frontend. |
| `./scripts/unicorm.sh test-research` | Run Python research pipeline tests. |
| `./scripts/unicorm.sh verify` | Run the combined Rust, desktop, UI, and research checks. |
| `./scripts/unicorm.sh help` | Show the complete launcher command reference. |

For performance-sensitive runtime changes, also use the dedicated [runtime stabilization validation](scripts/run-runtime-stabilization-validation.sh) and [boundary checks](scripts/check-runtime-stabilization-boundaries.sh). Validation reports belong in [docs/reports/](docs/reports/); a passing local check does not close a product evidence gate by itself.

In Zed, open the command palette, choose `task: spawn`, and select an **Unicorm:** task. Project tasks use the current worktree as their working directory.

Contributions follow [AGENTS.md](AGENTS.md): English source and documentation, independently testable Risk rules, quantitative feature provenance, documented public interfaces, and production files below 300 lines where practical. Plan work through OpenSpec and align it with the current operating phase before implementation.

## Documentation

**[Open the complete documentation index →](docs/README.md)**

The index covers every Markdown document under `docs/`, plus the visual-design archive and supporting assets. Each area explains how its contracts, theory, or evidence support the current work. Start with the route that matches your question:

| Question | Reading route | Connection to current work |
| --- | --- | --- |
| What is being worked on now? | [Operating Roadmap](openspec/project/operating-roadmap.md) → [current evidence lineage](docs/README.md#current-phase-3-evidence-lineage) | Phase 3 remains open on lifecycles, outcomes, and costs; the next step is a finite opportunity-evidence specification. |
| How does the system reach a decision? | [Architecture and ADRs](docs/README.md#architecture-and-decisions) → [features and Intelligence](docs/README.md#features-intelligence-and-model-governance) | Connect observable inputs, evidence, module ownership, and final decision authority. |
| Why does the system refuse or delay entry? | [Economics and timing](docs/README.md#economics-entry-timing-and-confirmation) → [Risk and recovery](docs/README.md#risk-account-safety-and-recovery) | Explain parent-plan blockers, readiness, expiry, uncertainty, and independent vetoes. |
| What makes Shadow evidence trustworthy? | [Capture, storage, and replay](docs/README.md#capture-storage-and-replay) → [simulation assumptions](docs/README.md#simulation-and-outcome-measurement) | Review source lineage, immutable reports, close attribution, explicit costs, and missing outcomes. |
| What must stay responsive during collection? | [Runtime performance and telemetry](docs/README.md#runtime-performance-and-telemetry) | Preserve bounded ingestion, Risk, control, and supervision while external work is delayed. |
| How should an operator read the desktop? | [Desktop and local diagnostics](docs/README.md#desktop-and-local-diagnostics) | Separate current published state from historical SQLite audit; interpret the actual page responsibilities. |
| Which validation results are historical? | [Dated validation reports](docs/README.md#dated-validation-reports) | Keep each verdict attached to its original population, configuration, and evidence scope. |
| Where are the presentation concepts? | [Visual design archive and assets](docs/README.md#visual-design-archive-and-assets) | Reference decks, atlases, renders, and build provenance; these are design artifacts rather than current runtime evidence. |

Planning authority remains in [Product Strategy](openspec/project/strategy.md), the [Operating Roadmap](openspec/project/operating-roadmap.md), and [canonical specifications](openspec/specs/). The [capability inventory](openspec/project/roadmap.md), [execution status](openspec/project/status.md), and [workstream guide](openspec/project/workstreams.md) provide detail and history. Dated notes may retain an earlier “next step”; use the operating roadmap to resolve work order and deferral status.

## Research Principles

Every quantitative feature needs a definition, formula, theoretical source, assumptions, and validation method. Public data limitations remain explicit, including unknown causes of visible book changes. Heuristics, literature-inspired proxies, and formally estimated models must be identified separately.

Research infrastructure already includes dataset assembly, forward labels, temporal splits, walk-forward validation, explicit cost assumptions, and a deterministic baseline. Its presence does not authorize model training or promotion under the current roadmap. Test partitions remain isolated from development and parameter selection, and model artifacts require versions and manifests.

The bibliography below preserves the repository's existing publication references and implementation mappings, including pending research and provenance gaps.

## Academic Bibliography

This bibliography consolidates the identifiable academic references already used in the theory notes, feature provenance, and active or archived OpenSpec designs, reviewed on September 7, 2026. Each entry links to the publication or an author manuscript, the repository document that records its use, and a concrete implementation or explicit pending-work location. Repeated citations and preprint variants are consolidated into one entry per work.

These works motivate hypotheses, constraints, and validation methods. Their inclusion does not imply that the workstation reproduces the published model, has calibrated its parameters, or has demonstrated predictive value. The [online-model governance audit](docs/theory/online-model-governance.md) distinguishes heuristics, literature-inspired proxies, and formally estimated models; research-only references are identified below.

The **Where we use it** paragraph under each reference describes code present in this checkout. “Implemented” means the mechanism exists, not that the original paper has been reproduced or its predictive claims validated. Shared use sites reflect several references motivating the same local policy; they are not separate implementations. Enabling a path still depends on runtime configuration, data readiness, Risk, and any applicable validation gates.

<details>
<summary><strong>Expand the full bibliography and implementation mappings</strong></summary>

### Market Microstructure, Order Flow, and Liquidity

1. **Cont, R., Kukanov, A., and Stoikov, S. (2014).** [The Price Impact of Order Book Events](https://doi.org/10.1093/jjfinec/nbt003). *Journal of Financial Econometrics*, 12(1), 47–88. [Author manuscript](https://arxiv.org/abs/1011.6402). Basis for order-flow imbalance, depth-conditioned price response, and microstructure context in [real-time features](docs/theory/realtime-features.md) and [pre-trade risk budgeting](docs/theory/pretrade-risk-budgeting.md).

    **Where we use it — Implemented adaptation.** [OrderFlowImbalanceFeature::calculate](versions/v1/crates/market-features/src/order_flow.rs) turns consecutive bid/ask depth changes into signed pressure and an Evidence output for Intelligence. It uses normalized aggregate depth changes, rather than reproducing the paper’s full event-level estimator.

2. **Cont, R., Stoikov, S., and Talreja, R. (2010).** [A Stochastic Model for Order Book Dynamics](https://doi.org/10.1287/opre.1090.0780). *Operations Research*, 58(3), 549–563. Basis for observable queue dynamics, replenishment, withdrawal, and displayed-book fragility in [real-time features](docs/theory/realtime-features.md) and the [online-dynamics design](openspec/changes/archive/2026-08-27-align-online-dynamics-with-literature/design.md).

    **Where we use it — Implemented proxy.** [queue_dynamics::update](versions/v1/crates/market-features/src/dynamics/queue_dynamics.rs) calculates visible replenishment and withdrawal ratios; [BookFragilityFeature](versions/v1/crates/market-features/src/book_fragility.rs) combines depth, spread, persistence, and recovery stress. These feed market context; there is no fitted order-arrival queueing model here.

3. **Cont, R., and de Larrard, A. (2013).** [Price Dynamics in a Markovian Limit Order Market](https://doi.org/10.1137/110856605). *SIAM Journal on Financial Mathematics*, 4(1), 1–25. [Author manuscript](https://arxiv.org/abs/1104.4596). Identifies the author-and-topic reference behind the explanatory transition-pressure proxy in the [feature-wave design](openspec/changes/archive/2026-08-27-define-theory-backed-feature-wave/design.md); also anchors [planned transition research](openspec/changes/validate-early-trend-transition-signals/design.md).

    **Where we use it — Implemented heuristic.** [refine_assessment_with_feature_wave](versions/v1/crates/market-state/src/feature_wave_overlay.rs) uses persistence, fragility, and response to calculate continuation, exhaustion, and failed-move pressure. This refines Market State; it does not estimate a Markov transition matrix.

4. **Bouchaud, J.-P., Gefen, Y., Potters, M., and Wyart, M. (2004).** [Fluctuations and Response in Financial Markets: The Subtle Nature of “Random” Price Changes](https://arxiv.org/abs/cond-mat/0307332). *Quantitative Finance*, 4(2), 176–190; preprint first submitted in 2003. Identifies the author-and-topic reference for correlated order flow and signed-flow persistence in [real-time features](docs/theory/realtime-features.md). The local feature is a bounded observable proxy, not an estimate of hidden meta-orders.

    **Where we use it — Implemented proxy.** [SignedFlowPersistenceFeature::observe / calculate](versions/v1/crates/market-features/src/signed_flow_persistence.rs) maintains a bounded history of signed flow/depth pressure and emits persistence evidence. [Market State](versions/v1/crates/market-state/src/feature_wave_overlay.rs) consumes it when interpreting continuation and deterioration. Long-memory exponents and latent meta-orders are not estimated.

5. **Huang, W., Lehalle, C.-A., and Rosenbaum, M. (2015).** [Simulating and Analyzing Order Book Data: The Queue-Reactive Model](https://arxiv.org/abs/1312.0563). *Journal of the American Statistical Association*, 110(509), 107–122; preprint first submitted in 2013. Queue-state and event-intensity rationale in the [entry-scheduler design](openspec/changes/archive/2026-08-27-harden-entry-timing-scheduler/design.md).

    **Where we use it — Design rationale; full model pending.** The related implementation is the observable [queue-dynamics proxy](versions/v1/crates/market-features/src/dynamics/queue_dynamics.rs), and [build_tranche](versions/v1/crates/risk/src/entry_timing/staged/builder.rs) consumes supplied hit/survival forecasts. Neither implements the paper’s calibrated queue-reactive simulator. That research family remains pending in [transition-research tasks, section 5](openspec/changes/validate-early-trend-transition-signals/tasks.md).

6. **Glosten, L. R., and Milgrom, P. R. (1985).** [Bid, Ask and Transaction Prices in a Specialist Market with Heterogeneously Informed Traders](https://doi.org/10.1016/0304-405X%2885%2990044-3). *Journal of Financial Economics*, 14(1), 71–100. Adverse-selection rationale for [endogenous footprint costs](docs/theory/endogenous-footprint-costs.md), including costs that can arise before visible depth is exhausted.

    **Where we use it — Implemented cost proxy.** [estimate_endogenous_footprint](versions/v1/crates/domain/src/footprint.rs) computes adverse_selection_bps from microprice tilt, flow persistence, participation, and fragility. [ExecutionEligibilityEvaluator](versions/v1/crates/execution/src/eligibility.rs) consumes the footprint when assessing executable edge. This is a local penalty model, not estimation of informed-trader probabilities.

7. **Easley, D., López de Prado, M. M., and O’Hara, M. (2012).** [Flow Toxicity and Liquidity in a High-Frequency World](https://doi.org/10.1093/rfs/hhs053). *The Review of Financial Studies*, 25(5), 1457–1493. [Author manuscript](https://www.stern.nyu.edu/sites/default/files/assets/documents/con_035928.pdf). Identifies the flow-toxicity literature anchor in [planned early-transition research](openspec/changes/validate-early-trend-transition-signals/design.md). This is a research hypothesis for deterioration and risk, not evidence of a validated directional VPIN signal in the runtime.

    **Where we use it — Research only; not implemented as VPIN.** [Transition-research tasks, section 5.3](openspec/changes/validate-early-trend-transition-signals/tasks.md) defer flow-toxicity candidates. The toxicity_score inside [estimate_endogenous_footprint](versions/v1/crates/domain/src/footprint.rs) is a separate local weighted score; it does not calculate the paper’s volume-bucket VPIN measure.

### Execution Costs, Order Placement, and Entry Scheduling

8. **Perold, A. F. (1988).** [The Implementation Shortfall: Paper versus Reality](https://doi.org/10.3905/jpm.1988.409150). *The Journal of Portfolio Management*, 14(3), 4–9. Basis for comparing executable outcomes against the original decision benchmark, including missed opportunity, in [execution quality](docs/simulation/execution-quality.md) and [staged-entry scheduling](docs/theory/staged-entry-scheduling.md).

    **Where we use it — Implemented measurement.** [implementation_shortfall_bps / ExecutionQuality::from_path](versions/v1/crates/simulation/src/execution_quality.rs) measures the direction-adjusted difference between decision and simulated fill prices, plus the entry fee. [delayed_value](versions/v1/crates/risk/src/entry_timing/delayed.rs) separately penalizes missed opportunity when valuing delayed deployment.

9. **Bertsimas, D., and Lo, A. W. (1998).** [Optimal Control of Execution Costs](https://web.mit.edu/Alo/www/Papers/bertlo98.html). *Journal of Financial Markets*, 1, 1–50. Basis for dynamic execution over a fixed parent quantity and horizon in [entry-timing theory](docs/entry-timing-theory.md) and [staged-entry scheduling](docs/theory/staged-entry-scheduling.md).

    **Where we use it — Implemented scheduling adaptation.** [EntryTimingOptimizer::evaluate](versions/v1/crates/risk/src/entry_timing/optimizer.rs) compares NO_TRADE, immediate, and staged alternatives using a common parent budget. [staged_schedule_alternatives](versions/v1/crates/risk/src/entry_timing/staged.rs) performs a bounded discrete search; this is not the paper’s exact dynamic-programming solution.

10. **Almgren, R., and Chriss, N. (2001).** [Optimal Execution of Portfolio Transactions](https://doi.org/10.21314/JOR.2001.041). *Journal of Risk*, 3(2), 5–39. Cost-versus-risk framing for [simulation assumptions](docs/simulation/fill-model-assumptions.md), [risk budgeting](docs/theory/pretrade-risk-budgeting.md), [barriers](docs/theory/dynamic-barriers.md), and [staged entry](docs/theory/staged-entry-scheduling.md). Earlier repository citations use 2000 or refer to the earlier *Optimal Liquidation* working-paper lineage; these are consolidated here.

    **Where we use it — Implemented cost/risk adaptation.** [estimate_entry_impact / solve_impact_envelope](versions/v1/crates/domain/src/impact.rs) estimate quantity-dependent cost and constrain executable size; [candidate_utility](versions/v1/crates/risk/src/dynamic_barrier.rs) includes costs when comparing stop/target/timeout plans; [staged scheduling](versions/v1/crates/risk/src/entry_timing/staged.rs) scores deployment alternatives. No Almgren–Chriss efficient-frontier solver is claimed.

11. **Obizhaeva, A. A., and Wang, J. (2013).** [Optimal Trading Strategy and Supply/Demand Dynamics](https://www.mit.edu/~wangj/pap/ObizhaevaWang13.pdf). *Journal of Financial Markets*, 16(1), 1–32. Liquidity resilience and transient supply/demand rationale for [book fragility](docs/theory/realtime-features.md), [footprint costs](docs/theory/endogenous-footprint-costs.md), and [staged scheduling](docs/theory/staged-entry-scheduling.md). The 2005 working-paper citation in [entry-timing theory](docs/entry-timing-theory.md) refers to the same work.

    **Where we use it — Implemented liquidity proxies and scheduling rationale.** [LiquidityResiliencyFeature](versions/v1/crates/market-features/src/liquidity_resiliency.rs) observes depth/spread recovery; [estimate_endogenous_footprint](versions/v1/crates/domain/src/footprint.rs) adds replenishment-risk costs. [candidate_weight_curves](versions/v1/crates/risk/src/entry_timing/staged/curves.rs) generates equal and front-loaded schedules for comparison, without fitting the paper’s supply/demand dynamics.

12. **Cont, R., and Kukanov, A. (2012; revised 2014).** [Optimal Order Placement in Limit Order Markets](https://arxiv.org/abs/1210.1625). Working paper, arXiv:1210.1625. Queue conditions, fees, rebates, and the market/limit split motivate [delayed and passive entry](docs/theory/soft-timeout-entry-timing.md). The repository cites several later publication years; this entry identifies the linked manuscript and its actual revision history.

    **Where we use it — Implemented placement adaptation.** [delayed_value](versions/v1/crates/risk/src/entry_timing/delayed.rs) combines hit probability, thesis survival, conditional value, fallback, and costs. [build_tranche](versions/v1/crates/risk/src/entry_timing/staged/builder.rs) attaches quantity, trigger price, role, and forecast authority. The code does not solve the paper’s multi-exchange convex routing problem.

13. **Lehalle, C.-A., and Mounjid, O. (2016; revised 2018).** [Limit Order Strategic Placement with Adverse Selection Risk and the Role of Latency](https://arxiv.org/abs/1610.00261). Working paper, arXiv:1610.00261. Adverse selection, latency, and conditional fill quality motivate [soft-timeout and entry-timing policy](docs/theory/soft-timeout-entry-timing.md) and [staged entry](docs/theory/staged-entry-scheduling.md). Repository references using 2017 refer to this work’s publication lineage.

    **Where we use it — Implemented adverse-selection adaptation.** [delayed_value](versions/v1/crates/risk/src/entry_timing/delayed.rs) subtracts adverse-selection, replenishment, and uncertainty penalties; [build_tranche](versions/v1/crates/risk/src/entry_timing/staged/builder.rs) retains hit/survival forecasts and expiry. The framework requires latency-aware validation slices, but this code is not a fitted latency/queue-control model from the paper.

14. **Avellaneda, M., and Stoikov, S. (2008).** [High-Frequency Trading in a Limit Order Book](https://doi.org/10.1080/14697680701381228). *Quantitative Finance*, 8(3), 217–224. [Author manuscript](https://math.nyu.edu/inmemoriam/avellaneda/HighFrequencyTrading.pdf). Inventory, fill uncertainty, and placement rationale in [entry-timing policy](docs/theory/soft-timeout-entry-timing.md) and [risk budgeting](docs/theory/pretrade-risk-budgeting.md).

    **Where we use it — Design rationale applied to entry costs.** [build_tranche](versions/v1/crates/risk/src/entry_timing/staged/builder.rs) distinguishes taker and delayed deployment; [estimate_endogenous_footprint](versions/v1/crates/domain/src/footprint.rs) supplies microstructure cost penalties. There is no Avellaneda–Stoikov market maker computing inventory-dependent reservation prices and bid/ask quotes.

15. **Easley, D., López de Prado, M., and O’Hara, M. (2015).** [Optimal Execution Horizon](https://doi.org/10.1111/mafi.12045). *Mathematical Finance*, 25(3), 640–672. [2012 author manuscript](https://easley.economics.cornell.edu/docs/Optimal%20Execution%20Horizon.pdf). Side-, imbalance-, and liquidity-dependent horizon rationale in [delayed-entry policy](docs/theory/soft-timeout-entry-timing.md).

    **Where we use it — Implemented horizon-aware policy adaptation.** [build_tranche](versions/v1/crates/risk/src/entry_timing/staged/builder.rs) carries expires_at and thesis-survival forecasts; [delayed_value](versions/v1/crates/risk/src/entry_timing/delayed.rs) values the wait after costs. Expiry and forecasts are inputs: this is not the paper’s OEH horizon estimator.

16. **Labadie, M., and Lehalle, C.-A. (2012).** [Optimal Starting Times, Stopping Times and Risk Measures for Algorithmic Trading: Target Close and Implementation Shortfall](https://arxiv.org/abs/1205.3482). Working paper, arXiv:1205.3482; also archived as HAL-00705056. Starting/stopping times and participation constraints motivate the [bounded entry scheduler](openspec/changes/archive/2026-08-27-harden-entry-timing-scheduler/design.md).

    **Where we use it — Implemented bounded scheduling constraints.** [staged_schedule_alternatives](versions/v1/crates/risk/src/entry_timing/staged.rs) bounds tranche count, [candidate_weight_curves](versions/v1/crates/risk/src/entry_timing/staged/curves.rs) applies a minimum tranche ratio, and [build_tranche](versions/v1/crates/risk/src/entry_timing/staged/builder.rs) preserves expiry. Target Close / Implementation Shortfall recursive curves and p-variation optimization are not implemented.

17. **Guéant, O., Lehalle, C.-A., and Fernandez-Tapia, J. (2011; revised 2012).** [Optimal Portfolio Liquidation with Limit Orders](https://arxiv.org/abs/1106.3279). Working paper, arXiv:1106.3279; [journal version](https://doi.org/10.1137/110850475). Joint scheduling and limit-price selection rationale in the [entry-scheduler design](openspec/changes/archive/2026-08-27-harden-entry-timing-scheduler/design.md).

    **Where we use it — Implemented joint schedule/price representation.** [build_tranche](versions/v1/crates/risk/src/entry_timing/staged/builder.rs) builds quantity, trigger price, execution role, and hit probability together. [EntryTimingOptimizer](versions/v1/crates/risk/src/entry_timing/optimizer.rs) compares those alternatives. It uses a finite candidate family, not the paper’s HJB liquidation solution.

18. **Donnelly, R., and Gan, L. (2018).** [Optimal Decisions in a Time Priority Queue](https://kclpure.kcl.ac.uk/ws/files/115267487/Optimal_Decisions_DONNELLY_Accepted_20_Jul_18_GREEN_AAM.pdf). *Applied Mathematical Finance*, 25(1–2), 107–147. Queue-position and cancellation rationale in the [entry-scheduler design](openspec/changes/archive/2026-08-27-harden-entry-timing-scheduler/design.md), which cites the 2017 working paper (SSRN 2911540). This does not establish that public aggregate depth reveals an individual order’s queue position.

    **Where we use it — Design reference; queue-position model not implemented.** [build_tranche](versions/v1/crates/risk/src/entry_timing/staged/builder.rs) stores hit probability and delayed state, but no individual queue rank or cancellation-position estimator. The [simulation boundary](docs/simulation/fill-model-assumptions.md) explicitly excludes queue position and cancellation-ahead mechanics; the paper motivates that limitation and future placement work.

### Risk, Transaction-Cost Inaction Regions, and Volatility

19. **Davis, M. H. A., and Norman, A. R. (1990).** [Portfolio Selection with Transaction Costs](https://doi.org/10.1287/moor.15.4.676). *Mathematics of Operations Research*, 15(4), 676–713. Basis for inaction regions and materiality bands in [economic trade governance](docs/economic-trade-governance.md), [dynamic barriers](docs/theory/dynamic-barriers.md), and [soft-timeout policy](docs/theory/soft-timeout-entry-timing.md).

    **Where we use it — Implemented inaction adaptation.** [EconomicActionOptimizer::optimize / optimize_posterior](versions/v1/crates/risk/src/economic_optimizer.rs) compares holding with closing, requires material improvement after costs, and applies a quadratic action penalty. Small changes return HOLD; the paper’s free-boundary portfolio solution is not reproduced.

20. **Shreve, S. E., and Soner, H. M. (1994).** [Optimal Investment and Consumption with Transaction Costs](https://doi.org/10.1214/aoap/1177004966). *The Annals of Applied Probability*, 4(3), 609–692. Transaction-cost control and inaction-region rationale in [economic trade governance](docs/economic-trade-governance.md) and its [OpenSpec design](openspec/changes/archive/2026-08-27-optimize-net-economic-entry-and-exit/design.md).

    **Where we use it — Shared control rationale.** [EconomicActionOptimizer](versions/v1/crates/risk/src/economic_optimizer.rs) is the concrete use site: closure fractions must improve utility after execution costs, materiality, and regularization. There is no separate Shreve–Soner solver or infinite-horizon consumption model.

21. **Dai, M., Xu, Z. Q., and Zhou, X. Y. (2010).** [Continuous-Time Markowitz’s Model with Transaction Costs](https://doi.org/10.1137/080742889). *SIAM Journal on Financial Mathematics*, 1(1), 96–125. Buy, sell, and no-trade regions motivate the inaction interpretation in [delayed-entry policy](docs/theory/soft-timeout-entry-timing.md).

    **Where we use it — Shared inaction rationale.** [select_best](versions/v1/crates/risk/src/entry_timing/optimizer.rs) retains NO_TRADE when no governing alternative clears the required utility; [EconomicActionOptimizer](versions/v1/crates/risk/src/economic_optimizer.rs) suppresses immaterial exposure changes. This is not a continuous-time Markowitz optimizer.

22. **Muhle-Karbe, J., Reppen, M., and Soner, H. M. (2017).** [A Primer on Portfolio Choice with Small Transaction Costs](https://doi.org/10.1146/annurev-financial-110716-032445). *Annual Review of Financial Economics*, 9, 301–331. [Author manuscript](https://arxiv.org/abs/1612.01302). Survey supporting transaction-cost bands and restrained turnover in the [economic entry/exit design](openspec/changes/archive/2026-08-27-optimize-net-economic-entry-and-exit/design.md).

    **Where we use it — Shared design/control rationale.** [EconomicActionOptimizer](versions/v1/crates/risk/src/economic_optimizer.rs) implements the local cost and materiality band that avoids unnecessary turnover. The survey explains the choice; its small-cost asymptotic portfolio formulas are not a separate implemented algorithm.

23. **Gârleanu, N., and Pedersen, L. H. (2013).** [Dynamic Trading with Predictable Returns and Transaction Costs](https://www.nber.org/papers/w15205). *The Journal of Finance*, 68(6), 2309–2340; NBER Working Paper 15205 first issued in 2009. Predictability, signal decay, and trading frictions inform the [net-economic entry/exit design](openspec/changes/archive/2026-08-27-optimize-net-economic-entry-and-exit/design.md).

    **Where we use it — Implemented partial-adjustment adaptation.** [EconomicActionOptimizer::optimize_posterior](versions/v1/crates/risk/src/economic_optimizer.rs) calculates a continuous reduction fraction from hold/exit utility and regularization, including opportunity and execution costs. It does not estimate the paper’s predictor dynamics or compute its closed-form aim portfolio.

24. **Bollerslev, T. (1986).** [Generalized Autoregressive Conditional Heteroskedasticity](https://doi.org/10.1016/0304-4076%2886%2990063-1). *Journal of Econometrics*, 31(3), 307–327. Conditional-volatility rationale in [dynamic barriers](docs/theory/dynamic-barriers.md) and [risk budgeting](docs/theory/pretrade-risk-budgeting.md). This citation does not imply that the runtime’s rolling realized-volatility proxy is a fitted GARCH model.

    **Where we use it — Volatility rationale; GARCH not implemented.** [RealizedVolatilityFeature](versions/v1/crates/market-features/src/volatility.rs) uses observed log returns. [DynamicBarrierPlanner::baseline_forecast / plan](versions/v1/crates/risk/src/dynamic_barrier.rs) uses volatility context and a horizon scale in barrier construction. These are rolling measurements and a conservative baseline, not GARCH estimation or conditional-variance forecasting.

25. **Kelly, J. L., Jr. (1956).** [A New Interpretation of Information Rate](https://doi.org/10.1002/j.1538-7305.1956.tb03809.x). *The Bell System Technical Journal*, 35(4), 917–926. Comparative growth-optimal sizing reference in the [pre-trade sizing design](openspec/changes/archive/2026-08-27-formalize-pretrade-risk-budget-sizing/design.md); the design explicitly prioritizes conservative loss budgeting over Kelly-style aggressiveness.

    **Where we use it — Comparison only; Kelly sizing not used.** [EntryRiskPlan::from_market](versions/v1/crates/risk/src/entry_plan.rs) derives quantity from account loss budget and stop distance; [DynamicBarrierPlanner::plan](versions/v1/crates/risk/src/dynamic_barrier.rs) adds cost-aware dynamic sizing. Kelly is cited to explain the alternative that was not adopted; neither function computes a Kelly fraction.

### Online State Estimation, Regimes, and Sequential Decisions

26. **Kalman, R. E. (1960).** [A New Approach to Linear Filtering and Prediction Problems](https://doi.org/10.1115/1.3662552). *Journal of Basic Engineering*, 82(1), 35–45. State-space estimation anchor in the [online-dynamics design](openspec/changes/archive/2026-08-27-align-online-dynamics-with-literature/design.md), subject to the explicit proxy limits in [model governance](docs/theory/online-model-governance.md).

    **Where we use it — Implemented Kalman-style proxy.** [kalman::update](versions/v1/crates/market-features/src/dynamics/kalman.rs) updates filtered price, variance, and innovation; pressure uses fixed-gain smoothing. [OnlineDynamicsEngine](versions/v1/crates/market-features/src/dynamics/engine.rs) includes the result in online context. Noise constants are fixed; the code does not provide a fitted state-space model with validated innovations.

27. **Hamilton, J. D. (1989).** [A New Approach to the Economic Analysis of Nonstationary Time Series and the Business Cycle](https://doi.org/10.2307/1912559). *Econometrica*, 57(2), 357–384. Regime-transition anchor in the [online-dynamics design](openspec/changes/archive/2026-08-27-align-online-dynamics-with-literature/design.md). The local transition heuristic is not, by itself, an estimated Hamilton model.

    **Where we use it — Implemented regime heuristic.** [probabilistic::summarize](versions/v1/crates/intelligence/src/probabilistic.rs) constructs continuation, deterioration, and reversal scores and a MarkovStateLabel. [strength_adjustment](versions/v1/crates/intelligence/src/probabilistic.rs) restricts heuristic context to caution. No Hamilton likelihood, fitted transition matrix, or parameter estimation is present in this implementation.

28. **Rabiner, L. R. (1989).** [A Tutorial on Hidden Markov Models and Selected Applications in Speech Recognition](https://doi.org/10.1109/5.18626). *Proceedings of the IEEE*, 77(2), 257–286. Filtering, decoding, and training semantics used to define the HMM promotion requirements in the [online-dynamics design](openspec/changes/archive/2026-08-27-align-online-dynamics-with-literature/design.md).

    **Where we use it — Implemented interpretation heuristic.** [probabilistic::summarize](versions/v1/crates/intelligence/src/probabilistic.rs) assigns HiddenRegimeLabel values such as Stress, Trend, Reversal, and Balanced from thresholds. [OnlineModelGovernance::hidden_markov](versions/v1/crates/domain/src/model_governance.rs) records its limited status. It does not run forward–backward, Viterbi, or Baum–Welch.

29. **Hawkes, A. G. (1971).** [Spectra of Some Self-Exciting and Mutually Exciting Point Processes](https://doi.org/10.1093/biomet/58.1.83). *Biometrika*, 58(1), 83–90. Self-exciting intensity anchor for the [online-dynamics design](openspec/changes/archive/2026-08-27-align-online-dynamics-with-literature/design.md); decayed burstiness remains a proxy until kernel estimation and diagnostics justify stronger semantics.

    **Where we use it — Implemented excitation proxy.** [hawkes::update](versions/v1/crates/market-features/src/dynamics/hawkes.rs) combines exponentially decayed intensity with event impulses and emits excitation/readiness. Decay and impulse coefficients are fixed. Kernel fitting, likelihood estimation, and branching diagnostics are not implemented there.

30. **Bacry, E., Mastromatteo, I., and Muzy, J.-F. (2015).** [Hawkes Processes in Finance](https://arxiv.org/abs/1502.04592). *Market Microstructure and Liquidity*, 1(1), 1550005. Financial point-process and diagnostic context in the [online-dynamics design](openspec/changes/archive/2026-08-27-align-online-dynamics-with-literature/design.md).

    **Where we use it — Shared model-governance rationale.** The related use site is the same [hawkes::update](versions/v1/crates/market-features/src/dynamics/hawkes.rs), classified by [OnlineModelGovernance::hawkes](versions/v1/crates/domain/src/model_governance.rs). The survey informs the distinction between that proxy and a calibrated financial point process; multivariate Hawkes research is still pending in [section 5.3](openspec/changes/validate-early-trend-transition-signals/tasks.md).

31. **Cox, D. R. (1972).** [Regression Models and Life-Tables](https://doi.org/10.1111/j.2517-6161.1972.tb00899.x). *Journal of the Royal Statistical Society, Series B*, 34(2), 187–202. Survival, censoring, and hazard semantics inform the [online-dynamics design](openspec/changes/archive/2026-08-27-align-online-dynamics-with-literature/design.md); the protective deterioration score is not a fitted Cox hazard.

    **Where we use it — Implemented protective heuristic.** [hazard_assessment](versions/v1/crates/risk/src/position_monitor.rs) blends time in trade, adverse flow, execution deterioration, and local regime into a safety score used by open-position Risk. It does not estimate Cox coefficients, a baseline hazard, censored survival data, or event-time survival probabilities.

32. **Wald, A. (1945).** [Sequential Tests of Statistical Hypotheses](https://doi.org/10.1214/aoms/1177731118). *The Annals of Mathematical Statistics*, 16(2), 117–186. Continue-observing regions and evidence-dependent action motivate [dynamic barriers](docs/theory/dynamic-barriers.md) and the [economic entry/exit design](openspec/changes/archive/2026-08-27-optimize-net-economic-entry-and-exit/design.md).

    **Where we use it — Implemented sequential-decision adaptation.** [SequentialEvidenceState::observe](versions/v1/crates/domain/src/reversal.rs) accumulates bounded log-odds updates and maps them to HOLD, CONTINUE_OBSERVING, or ACT. [build_reversal_forecast](versions/v1/crates/risk/src/position_monitor.rs) supplies the evidence; [optimize_posterior](versions/v1/crates/risk/src/economic_optimizer.rs) also requires calibration before acting. This is not a validated Wald SPRT with specified error guarantees.

33. **Adams, R. P., and MacKay, D. J. C. (2007).** [Bayesian Online Changepoint Detection](https://arxiv.org/abs/0710.3742). Working paper, arXiv:0710.3742. Causal run-length and structural-change rationale in the [economic entry/exit design](openspec/changes/archive/2026-08-27-optimize-net-economic-entry-and-exit/design.md) and [planned transition research](openspec/changes/validate-early-trend-transition-signals/design.md). The latter requires offline evaluation and explicit promotion before any governing authority.

    **Where we use it — Research candidate pending.** The actual BOCPD implementation remains unchecked in [transition-research task 2.1](openspec/changes/validate-early-trend-transition-signals/tasks.md). [SequentialEvidenceState](versions/v1/crates/domain/src/reversal.rs) currently maintains log-odds and an elapsed run_length_ms counter; it does not maintain the posterior distribution over possible run lengths required by Adams–MacKay.

### Evidence Aggregation, Probability Calibration, and Validation

34. **Clemen, R. T., and Winkler, R. L. (1999).** [Combining Probability Distributions from Experts in Risk Analysis](https://doi.org/10.1111/j.1539-6924.1999.tb00399.x). *Risk Analysis*, 19(2), 187–203. Identifies the author-and-topic reference for opinion pooling and explainable evidence-family agreement in [real-time features](docs/theory/realtime-features.md) and the [feature-wave design](openspec/changes/archive/2026-08-27-define-theory-backed-feature-wave/design.md).

    **Where we use it — Implemented aggregation adaptation.** [EvidenceAggregate::from_evidence / summarize_families](versions/v1/crates/intelligence/src/aggregate.rs) groups evidence into book, flow, response, liquidity, and derivatives families and exposes agreement/conflict. It is an explainable score aggregation, not fitted probability pooling with calibrated expert distributions.

35. **Gneiting, T., and Raftery, A. E. (2007).** [Strictly Proper Scoring Rules, Prediction, and Estimation](https://doi.org/10.1198/016214506000001437). *Journal of the American Statistical Association*, 102(477), 359–378. Proper scoring of continuation and fill probabilities motivates the validation rules in [soft-timeout and entry timing](docs/theory/soft-timeout-entry-timing.md) and [simulation validation](versions/v1/crates/simulation/src/validation.rs).

    **Where we use it — Implemented validation metrics.** [evaluate_walk_forward](versions/v1/crates/risk/src/calibration.rs) computes Brier score and log loss from forecast/outcome pairs; [simulation validation](versions/v1/crates/simulation/src/validation.rs) also scores fills by slice. [forecast_calibration_report](versions/v1/crates/sqlite-adapter/src/runtime_rollout_forecast_calibration.rs) applies the evaluation to persisted observations.

36. **Gneiting, T., Balabdaoui, F., and Raftery, A. E. (2007).** [Probabilistic Forecasts, Calibration and Sharpness](https://doi.org/10.1111/j.1467-9868.2007.00587.x). *Journal of the Royal Statistical Society, Series B*, 69(2), 243–268. Calibration and sharpness diagnostics inform the [theory-backed delayed-entry design](openspec/changes/archive/2026-08-27-formalize-theory-backed-delayed-entry-policy/design.md).

    **Where we use it — Partially implemented validation rationale.** [evaluate_barrier_quantiles](versions/v1/crates/risk/src/calibration.rs) reports favorable/adverse coverage, absolute error, and drift; evaluate_walk_forward reports probability reliability. This module does not implement the paper’s full PIT-histogram and sharpness-diagnostic suite.

37. **Guo, C., Pleiss, G., Sun, Y., and Weinberger, K. Q. (2017).** [On Calibration of Modern Neural Networks](https://proceedings.mlr.press/v70/guo17a.html). *Proceedings of the 34th International Conference on Machine Learning*, PMLR 70, 1321–1330. Calibration rationale for [delayed-entry forecast coverage and authority](docs/theory/soft-timeout-entry-timing.md); cited for probability evaluation, not as evidence that the workstation uses a neural network.

    **Where we use it — Implemented calibration diagnostic.** [evaluate_walk_forward](versions/v1/crates/risk/src/calibration.rs) computes expected calibration error using ten probability bins and includes it in the reliability gate. The use is ECE-style evaluation; neural-network temperature scaling is not implemented.

### Books and Professional References Also Used

These are retained separately because the design also relies on books and practitioner material. They are not counted as academic articles. Where the repository does not identify an edition, that omission is preserved rather than assigning an edition retrospectively.

- **Peskir, G., and Shiryaev, A. (2006).** [Optimal Stopping and Free-Boundary Problems](https://doi.org/10.1007/978-3-7643-7390-0). Birkhäuser. Optimal stopping, continuation, and barrier rationale in [dynamic barriers](docs/theory/dynamic-barriers.md) and [soft-timeout policy](docs/theory/soft-timeout-entry-timing.md).

  **Where we use it — Implemented optimal-stopping adaptation.** [DynamicBarrierPlanner::plan](versions/v1/crates/risk/src/dynamic_barrier.rs) searches bounded stop, target, and timeout candidates by expected utility; [EconomicActionOptimizer](versions/v1/crates/risk/src/economic_optimizer.rs) compares hold and exit value. Neither solves the book’s general free-boundary equations.

- **López de Prado, M. (2018).** [Advances in Financial Machine Learning](https://www.wiley.com/en-us/Advances+in+Financial+Machine+Learning-p-9781119482086). Wiley. Triple-barrier labels and temporal validation rationale in [dynamic barriers](docs/theory/dynamic-barriers.md) and the [economic entry/exit design](openspec/changes/archive/2026-08-27-optimize-net-economic-entry-and-exit/design.md).

  **Where we use it — Implemented labeling adaptation.** [label_trade](versions/v1/research/research_pipeline/labeling.py) assigns take-profit, stop-loss, time, ambiguous, or insufficient-data outcomes from future bars. This is offline research labeling; [DynamicBarrierPlanner](versions/v1/crates/risk/src/dynamic_barrier.rs) separately constructs the runtime barrier plan.

- **Øksendal, B. (2003).** [Stochastic Differential Equations: An Introduction with Applications](https://doi.org/10.1007/978-3-642-14394-6). Sixth edition, Springer. Stochastic-process assumptions and drift/diffusion semantics in the [online-dynamics design](openspec/changes/archive/2026-08-27-align-online-dynamics-with-literature/design.md).

  **Where we use it — Implemented drift/diffusion proxy.** [sde_state::update](versions/v1/crates/market-features/src/dynamics/sde_state.rs) maintains EWMA return, absolute return, velocity, and acceleration summaries. It provides bounded online context, not a fitted or numerically solved stochastic differential equation.

- **Daley, D. J., and Vere-Jones, D.** [An Introduction to the Theory of Point Processes](https://doi.org/10.1007/978-1-4757-2001-3). Springer; edition/year not specified in the repository. Counting-process and intensity-model reference in the [online-dynamics design](openspec/changes/archive/2026-08-27-align-online-dynamics-with-literature/design.md).

  **Where we use it — Implemented event-rate proxy.** [poisson::update](versions/v1/crates/market-features/src/dynamics/poisson.rs) smooths reciprocal inter-event time and flow per second. It provides cadence context, without fitting a Poisson likelihood or testing a point-process observation model.

- **Hull, J. C.** *Options, Futures, and Other Derivatives*. Pearson; edition/year not specified in the repository. Initial and maintenance margin rationale in [account-margin safety](docs/theory/account-margin-safety.md).

  **Where we use it — Implemented conservative margin adaptation.** [AccountRiskEngine::evaluate](versions/v1/crates/risk/src/account_margin.rs) calculates account reserves and maximum safe quantity; [account_margin_liquidation](versions/v1/crates/risk/src/account_margin_liquidation.rs) estimates linear-contract liquidation boundaries; [AccountMarginRiskRule](versions/v1/crates/risk/src/account_margin_rule.rs) can veto or reduce exposure. These are versioned local assumptions, not a universal exchange liquidation formula.

- **Tharp, V. K.** *Trade Your Way to Financial Freedom*. McGraw-Hill; edition/year not specified in the repository. Practitioner position-sizing rationale in [pre-trade risk budgeting](docs/theory/pretrade-risk-budgeting.md).

  **Where we use it — Implemented practitioner sizing principle.** [EntryRiskPlan::from_market](versions/v1/crates/risk/src/entry_plan.rs) divides the tolerated account loss by stop distance and clips quantity to capital/depth limits; [DynamicBarrierPlanner::plan](versions/v1/crates/risk/src/dynamic_barrier.rs) supplies the cost-aware dynamic path. No book-specific trading system is reproduced.

- **Vince, R.** *The Mathematics of Money Management*. Wiley; edition/year not specified in the repository. Practitioner money-management rationale in [pre-trade risk budgeting](docs/theory/pretrade-risk-budgeting.md).

  **Where we use it — Implemented practitioner money-management principle.** [EntryRiskPlan](versions/v1/crates/risk/src/entry_plan.rs) and [DynamicBarrierPlanner](versions/v1/crates/risk/src/dynamic_barrier.rs) turn a configured loss budget into bounded quantity. The code does not optimize Vince’s optimal-f or fit a growth-maximizing allocation.

### Citation Scope and Remaining Provenance Gaps

The bibliography follows identifiable author/title/topic references in the repository. When a note names authors and a topic without a title, the matching work is explicitly identified above; this is bibliographic resolution, not proof of which manuscript version was originally consulted.

Some existing notes cite only broad theory or professional practice: microprice and queue-weighted pricing, realized-volatility estimation, aggregate liquidity persistence, absorption, derivatives basis/funding/open interest, and the hysteresis/control rationale for the [risk-memory governor](docs/theory/risk-memory-governor.md). No additional paper is attributed to these topics without a specific repository citation. The [feature catalog](versions/v1/crates/market-features/src/catalog.rs) and [real-time theory notes](docs/theory/realtime-features.md) preserve those limits.

Exchange API documentation, implementation documentation, and internal reports are technical or validation sources rather than academic publications. Public liquidation-stream semantics are documented separately in [liquidation events](docs/market-data/liquidation-events.md).

The canonical references above resolve inconsistent years and identifiers in older notes. In particular, the DOI for Bollerslev’s GARCH article is `10.1016/0304-4076(86)90063-1`; Davis–Norman is `10.1287/moor.15.4.676`; Shreve–Soner is `10.1214/aoap/1177004966`; Almgren–Chriss is `10.21314/JOR.2001.041`; and Peskir–Shiryaev is `10.1007/978-3-7643-7390-0`.

</details>

[Back to top](#unicorm-market)
