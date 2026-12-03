# V2 Construction Guide

Current checkpoint: **Roadmap5E CLOSED,115/115 accepted**. Original9.5 load is
accepted656,9.13 release approved664 and whole9.17 audit approved672. Final675
reconciles all requirements/scenarios/tasks;674 removes owned artifacts. No prediction or order execution is enabled.

The implemented product is the existing asynchronous pipeline, extended through
stable ownership seams. Active windows remain in RAM. Fresh optional recording
is OFF; Settings persistence remains small and required. Every internal consumer
uses the complete immutable Settings Arc. The TUI consumes versioned snapshots
and sends only typed runtime-owned controls, including Ctrl+P.

```mermaid
flowchart LR
  External[Existing Binance public sources] --> Canonical[Canonical normal L1000 owner]
  External --> Independent[Independent RPI and sampled owners]
  Canonical --> Evidence[Existing evidence and bounded context]
  Independent --> Facts[Typed facts / descriptive metrics / quality]
  Evidence --> Snapshot[Immutable versioned publication]
  Facts --> Snapshot
  Snapshot --> Console[Detachable Ratatui TUI]
  Canonical -. optional OFF .-> Recording[Independent bounded recording]
  Independent -. optional OFF .-> Recording
  Recording --> Replay[Causal offline replay]
```

[Release assessment](audits/release-ring-closure.md) maps the original ring to
source-bound results. [Final audit](audits/foundation-independent-audit.md)
retains architecture, semantics, compatibility, isolation and lifecycle evidence.
The full combined test passes original limits, with11.8MB final and60.5MB high
accounted memory including producer stacks. A short real-source proof observes
3s and retires its ordinary owner/depth channel in4.1s within20s. Legacy workers
remain process-reaped; their individual joins are not claimed.

[Public acquisition](audits/public-observation-live.md) retains its completed330s
and explicit RPI/Funding availability limits; it is not repeated. Source-specific
unavailability is separate from internal failure. F2/F3 live credentials remain
opt-in; fixture-default acceptance568 is reused. Historical failed executions
and their unknown causes remain evidence, never silently overwritten.

[Validation](audits/roadmap-5e-validation.md), [contracts](contracts/market-observation-foundation.md),
[source ledger](contracts/observation-source-delivery-ledger.md),
[operator guide](operator-guide.md) and [continuation](audits/RESUME.md) identify
implemented behavior, actual controls, accepted cohorts and deferred scope.

## Current operator entry point — task9.9 accepted314

Use [operator-guide.md](operator-guide.md) for the source-verified current key map,
startup, configuration/refresh limitations, memory-only policy, rollback and
verification commands. Older milestone sections below are historical component
notes, not current instructions or proof of full5E readiness.

## Historical gate: lifecycle composition accepted

Original9.4 is complete: **101/115 tasks closed**. Six new cases prove Settings
reapplication, coherent provenance without unnecessary source restart, pair change
during an admitted send, rejection of late/foreign inputs, isolated cadence/OFF-ON
transitions, and original/replacement capture attribution through native cleanup.
Accepted component cancellation and physical-crash proofs were reused.

```mermaid
flowchart LR
  A["A source / admitted input"] --> Hold["Settings B installed: Pending while A is held"]
  Hold --> Release["Actual A ownership released"] --> B["Only B inputs enter B snapshot"]
  Late["Late A / foreign pair"] --> Refused["Refused before B admission"]
  Capture["A capture lease"] --> Retire["Retirement acknowledged, no early handoff"] --> New["Separate B capture"]
```

[Lifecycle acceptance and limits](audits/combined-lifecycle.md):6 new passing cases,
9 focused quality checks, zero approved test repeats and no production behavior
rewrite. Generated target/temporaries are removed after independent acceptance.
Next is original9.5 combined saturation; see [RESUME](audits/RESUME.md) and the
[canonical roadmap](../../openspec/project/roadmap.md).


## Historical gate: combined semantic replay accepted

Original9.3 is complete: **100/115 tasks closed**. Runtime publications retain
optional same-pass quality gates; offline verification separately recomputes
basis, premium, relative OI, marked OI and RPI quantity/share from selected facts.
Owner assessment and root availability remain distinct. A loss degrades only its
selected dependants; missing evidence stays explicitly unverified.

```mermaid
flowchart LR
  Owners["Existing pure owners"] --> Publication["Existing qualification + copied gates"]
  Publication --> Snapshot["One immutable snapshot"]
  Captured["Selected facts + full Settings"] --> Verify["Independent metric comparisons"]
  Snapshot --> Verify
  Loss["Scoped dependency losses"] --> Verify
```

[Acceptance and limits](audits/observed-publication.md):59 passing focused cases,
25 new,9 quality checks and independent review. Earlier accepted campaigns were
reused. Generated build/test artifacts are removed after acceptance. Roadmap5E
remains open; original9.4 lifecycle/Settings tests are next. See
[RESUME](audits/RESUME.md) and the [canonical roadmap](../../openspec/project/roadmap.md).


## Historical gate: credential isolation accepted

Task8.12 is independently accepted:97/115 tasks complete; all18 combined9 gates
remain. Seven fixture scenarios prove that missing/rejected F2/F3 credentials
leave fresh F1/public facts, independent normal/RPI L1000, supervision, actual
persistence and operator publication intact. Seven separate post-reap readers
verify exact persisted facts and the real operator frame against the healthy
baseline. This is fixture qualification; sustained public Binance proof remains9.14.

```mermaid
flowchart LR
  Inputs["Actual parser/acceptance paths"] --> Book["Canonical L1000"]
  Book --> Facts["Independent observation families"]
  F2F3["F2/F3 missing or rejected"] --> Local["Only affected family unavailable"]
  Facts --> View["Immutable operator snapshot"]
  Facts --> Capture["Actual base + companion capture"]
  Capture --> Verify["Process reap -> separate exact readback"]
```

See [the isolation report](audits/joint-credential-isolation.md),
[the resumption point](audits/RESUME.md) and the canonical
[roadmap](../../openspec/project/roadmap.md). Generated target and owned temporary
captures are cleaned after validation; accepted tests are not repeated for a
removed cache. Historical notes below do not supersede this current status.


V2 is built as small, composable modules around explicit ports and typed
assessment envelopes. Each module must have one responsibility, an English
public contract, unit tests, replay or characterization coverage, and an
explicit failure policy.

## F2 top-trader-account integration (tasks8.7/8.8 complete)

Progress is95/115;8.7, fullF2exit8.8, F3contract8.9 and F3runtime8.10 are
independently accepted. F2 follows the same complete
Settings snapshot, preserves provider account-population values, calculates the
bounded two-period change, and publishes explicit access/quality beside passive
TUI rows. RAM windows work with recording OFF. Optional recording retains inputs
and actual application context for explicit observed-publication replay.

```mermaid
flowchart LR
    S[Full Settings Arc] --> F[Dedicated F2 source and bound custody]
    K[Separate process credential] --> F
    F --> O[Owner and two-period change]
    O --> P[Actual ingress gate and access veto]
    P --> T[ta1 passive TUI]
    O -. optional .-> R[Inputs and T1 context]
    R --> V[Conditional publication replay]
    P --> V
```

Settings panel2: u toggles F2, U poll, I maximum age, a applies while CLOSED.
Ctrl+P capture and F1 g/J/K remain. No key in Settings/TUI; default missing access
is explicit. A rejected process capability remains unavailable across Settings
or capture toggles. See [the runtime contract](contracts/top-account-runtime.md)
and [implementation evidence](audits/top-account-runtime.md).
F2 measured saturation/actual60s async/recording isolation/enabled wire budgets
and current six-section OFF equivalence pass. See [the F2 exit map](audits/top-account-f2-exit.md).
Real-key live remains opt-in; deterministic fixtures are the accepted default.

## F3 top-trader-position runtime integration

F3 now connects its independent source/custody/controller, full-Settings owner,
qualified publication, optional P1 recording/replay and passive tp1 row. It shows
**position-weighted** provider ratio/fractions; these are different from F2 account
counts. The cached two-period relative change is descriptive, not a forecast.
53 new pure cases and actual OFF/ON/access integration passed. Original8.10 is independently accepted;8.11 measured exits,8.12 isolation and
combined9 remain required.

```mermaid
flowchart LR
    S[Full Settings Arc] --> F[Dedicated F3 source and custody]
    K[Process-only credential] --> F
    F --> O[Positions owner and cached change]
    O --> P[Actual ingress gate plus access veto]
    P --> T[tp1 passive TUI]
    O -. optional .-> R[Inputs and P1 causal context]
    R --> V[Observed publication replay]
    P --> V
```

Settings2: v enables F3, V changes poll cadence, Y changes maximum data age,
and a applies while CLOSED. Ctrl+P and F1/F2 controls remain. The runtime-owned
PP1 view distinguishes selected configuration from applied configuration and live
source health. MissingCredential is the default; no zero ratio is invented.
Explicit --top-position-credential-stdin reads a bounded private input record.
With both credential flags, supply F2 then F3 records. No credential edit or query
exists in Settings/TUI. A rejected capability remains blocked across Settings and
capture rotations, retaining the original request identity. Recording is optional
and fresh OFF; online active windows do not wait for persistence.

See [the runtime contract](contracts/top-position-runtime.md),
[implementation evidence](audits/top-position-runtime.md),
[adapter proof](audits/top-position-worker.md) and
[descriptive series](audits/top-position-domain.md). No real-key receipt, measured
F3 exit or whole-foundation acceptance is claimed by these integration fixtures.

## Open-interest operator view

The observation view separates current provider quantity (`compat.base`), V2
relative change (`ratio`), and V2 marked quote amount. Each metric shows its
supplied availability, age and named limitations. `Provider unit not explicit`
explains the compatibility interpretation; a missing reference price remains
visible beside an unavailable marked amount. Source and combined dataset-readiness
limitations are displayed separately. Source generation is labelled explicitly.

The linked dataset key is the actual base capture ID, Settings revision/fingerprint
and HistoricalOpenInterest family. `Capture recorder` displays that recorder's
own persisted/dropped counts and observed lifecycle. `History summary` retains
the existing owner/source summary counters; it does not assign them to the linked
capture. A ready writer with zero persisted rows still shows zero. Recording OFF
shows no attached capture while online observations and metrics keep working.

To use these observation panels, run both processes with the observation feature
and open the TUI's Audit / replay workspace (key `5`):

```sh
cargo run --offline --manifest-path versions/v2/Cargo.toml -p v2-runtime-service --features roadmap-5e
cargo run --offline --manifest-path versions/v2/Cargo.toml -p v2-console --features roadmap-5e
```

Run the commands in separate terminals. Apply the collection settings while the
session is CLOSED and use `Ctrl+P` to control the public feed. Source availability
comes from the runtime; compiling the feature does not enable every optional
source setting or start recording.

Runtime publication pairs the dataset metadata and observation snapshot under
one nonblocking cache commit. The TUI consumes versioned `oi1` schema3, retaining
schema1/2 support; legacy frames explicitly show identity unavailable.

```mermaid
flowchart LR
    O[Observation owner snapshot] --> C[Same cache commit and activation epoch]
    R[Retained recorder: capture key and scoped counts] --> C
    S[Same full applied Settings Arc] --> O
    S --> R
    C --> W[Versioned oi1 schema3]
    W --> T[TUI: values, reasons, linked capture and scoped counts]
```

## Active windows and optional recording

F1 capture control, same-Settings ownership, optional recording/replay and the
ga1/GC1 operator projection are implemented and independently accepted through
task8.5. At F1 completion, progress was90/115. F1 now has real public Binance receipt,
60-second asynchronous stress, recording isolation, original release checks and
compatibility evidence. [Full F1 exit](audits/positioning-f1-exit.md) maps every
gate; F2 is complete while F3 exits and combined9 remain open.

The public receipt preserves actual provider ratio/fractions, clocks and identity.
One provider period makes raw data Authoritative while its two-period change is
correctly Warming. Recording is not required. The separate60-second stress uses
652 synthetic facts/60canonical peers with zero loss and original bounded state.
Typed pre-binding deferral handles temporary contention; genuine assessment time
is acquired after dequeue. First failures, limitations and actual shutdown are
retained in [the clock/load proof](audits/positioning-receive-clock.md),
[recording isolation](audits/positioning-recording-isolation.md),
[public receipt](audits/positioning-public-receipt.md) and
[release validation](audits/positioning-release-ring.md).

The ga1 section uses runtime-owned values and shows provider age, receipt
age and assessment age separately, plus reported ratio/fractions, receipt and
accepted-period counts, generation, request watermark and quality limitations.
The TUI does not calculate these values. Recording is not required for this path.
GC1 separately shows qualified descriptive change, readiness/reason and retained
previous/current periods. Missing/stale/lost/incompatible inputs expose no numeric
change. The runtime computes it once; the TUI only validates and formats the
supplied snapshot. See [the integration audit](audits/positioning-change-integration.md)
and [failure controls](audits/positioning-failure-controls.md) for exact proof and limits.

The RPI TLS deadline correction is independently accepted with local protocol,
certificate, cancellation and concurrency proofs. RPI uses an explicit strict
Rustls connector; normal connections retain native TLS. See the
[transport policy](contracts/rpi-tls.md) and [validation report](audits/positioning-rpi-tls-fix.md).
The task8.5 F1 exits are accepted; sustained all-source proof and combined9 remain open.

The current product keeps current source state and bounded operation/fast/slow
contexts in memory. A cold start bootstraps current market sources and warms
the windows again. Old-session recovery is deferred to Roadmap9; existing
datasets/readers and diagnostic work remain preserved.

Fresh runtime bootstrap stages base/companion recording OFF. Existing saved
snapshots retain their exact preferences. In the updated TUI's Settings panel,
close the session, press `m` to stage recording OFF, then `a` to save. The usual
revision/fingerprint shows the accepted identity; saving unchanged settings does
not create another revision. Opening a session pins the same complete snapshot.
`Ctrl+P` continues to control the public feed independently of recording.

Settings displays the applied recording policy from the runtime snapshot;
staging `m` alone does not change that policy before Apply. Settings persistence
and compact operational metadata are separate from recording market history.
Restart the headless service and TUI with the updated binaries to use the command.

```mermaid
flowchart LR
    S[Current normalized sources] --> W[Bounded active-window state]
    W --> M[Incremental metrics]
    M --> P[Immutable runtime snapshot]
    P --> T[Detached TUI and future consumers]
    W --> X[Expired contributions removed]
    P -. Optional recording .-> D[Compatible datasets]
    D -. Deferred Roadmap9 .-> R[Old-session recovery]
```

Implementation/proof: [active-window mode report](audits/active-window-mode.md).

## Build loop

```text
RED test
  -> GREEN minimal implementation
  -> REFACTOR ownership and boundaries
  -> replay/contract test
  -> sustained-load and lag test
  -> deterministic console snapshot test
  -> manual operator usability pass
  -> auditor review
```

## Module expectations

The settings contract is defined in [contracts/settings.md](contracts/settings.md)
and must be frozen before implementing V2 runtime, Risk, Entry, or opportunity
modules.

The first implementation slice is the Settings editor. It persists explicit
operator inputs, restores the accepted snapshot into runtime memory, uses a
currency-pair selector, and permits edits only while the session is closed.
The backend control plane is authoritative: the UI lock explains the state,
but an open session rejects updates before persistence. The former Tauri
surface is frozen V1 reference material, not a V2 implementation boundary.
The accepted snapshot is passed through a V2 settings port to the headless
core and observed by the console surface. The Settings panel distinguishes the
editable candidate, persisted identity, runtime-applied identity, and
OPEN-pinned identity. It reports a full-candidate sync state; it does not infer
that all settings are active merely because pair or depth matches. Risk and
Execution fields are persisted and fingerprinted now, but remain visibly
deferred until those roadmap modules exist.

One accepted revision is also one shared in-memory object. `SessionRuntime`,
`MarketRuntime`, and `ContextAggregator` retain clones of the same
`Arc<SettingsSnapshot>`; the handle is cloned, never the candidate or a reduced
internal config. Each module reads only the fields it owns. Applying another
closed-session revision replaces all three handles before another event can be
processed through that runtime owner.

```mermaid
flowchart TD
    E[Editable candidate] -->|validate + persist| A[Accepted Arc SettingsSnapshot]
    A --> R[SessionRuntime]
    R --> M[MarketRuntime<br/>reads pair · depth · freshness]
    R --> C[ContextAggregator<br/>reads horizon · fees · spread reserve]
    R --> F[Future settings-aware modules<br/>read owned fields]
    R --> X[External adapter boundary]
    X --> B[Binance DTO<br/>source revision + fingerprint]
```

The Binance DTO is intentionally reduced because it is outside the domain
boundary. Its source revision and fingerprint remain attached for audit, while
the adapter restarts only when a consumed value such as pair, subscription,
depth, reconnect limit, or backoff changes. An unrelated leverage revision
therefore updates provenance without interrupting market ingestion. Before the
first Apply there is no Binance DTO and no connection is started from a hidden
fallback. This
decision is recorded in
[ADR 0004](adr/0004-shared-settings-snapshot.md).

Roadmap 5 adds one explicit canonical `operation_horizon_us` to that snapshot.
An operator surface may present it in minutes or seconds, but normalization
happens before the accepted snapshot is constructed. The
runtime derives `FastContext` and `SlowContext` through the versioned
`ContextWindowPolicy` documented in
[the context theory note](theory/context-windows.md). A 10-minute operation
therefore shows 120 seconds of fast context and 3,600 seconds of slow context;
those windows are evidence/readiness inputs, not independent trading profiles.
The TUI shows coverage, warm-up, signal life, candidate observations, and the
fact that target/stop/timeout payoff authority is still unavailable at this
phase.

Roadmap 5A adds a dedicated read-only Market workspace over a bounded
`MarketVisualSnapshot`. A secondary headless-service worker owns the price
series and cumulative display depth; the console only maps those values to
Ratatui widgets. This preserves
the same series across detach/reattach and prevents presentation from becoming
a second feature engine.

```mermaid
flowchart TD
    A[Binance public streams] --> B[Adapter normalization]
    B --> C[Canonical market state]
    C --> D[Sequence-valid local book]
    C --> E[Fast and slow context]
    D --> F[Reusable MarketObservationSnapshot]
    E --> F
    F --> I[Future decision modules]
    F -. non-blocking capacity-one bypass .-> G[Secondary visual projector]
    G --> H[Cached operator snapshot]
    H --> J[Ratatui Market workspace]
```

The solid path is product processing and has priority. The dotted path is an
optional observer bypass: it uses `try_send`, may drop visual frames, and never
blocks canonical data, supervision, or later decision modules. Snapshot clients
read the cache rather than locking the runtime. Spread, microprice, imbalance,
volatility, and validity are reused from `MarketObservationSnapshot`; only
human-rate sampling, cumulative display depth, and terminal geometry are
specific to visualization.

Press `2` to inspect current trade/mark, referenced price change, a primary
ordered ask/bid ladder, cumulative quote depth, mid, microprice, spread,
imbalance, volatility context, source age, sequence, and failure reason. The
console intentionally does not render the bounded observed-price series: it
keeps the current operational evidence visible and reserves the space for
versioned downstream-module snapshots when those modules exist. Stale, gap,
and unavailable books retain diagnostic values only with a visible `LAST KNOWN
· NON-AUTHORITATIVE` label.

The first executable usability surface is the Settings TUI, implemented with
Ratatui and Crossterm. The TUI is an attach/detach operator client; it does not
own the runtime, session, persistence, or trading authority. Start the
headless service first:

```sh
cargo run --manifest-path versions/v2/Cargo.toml -p v2-runtime-service
```

Then attach the console in another terminal:

```sh
cargo run --manifest-path versions/v2/Cargo.toml -p v2-console
```

Closing the console leaves the service and its session alive. Reopening the
console reconnects to the same Unix socket and receives a fresh runtime
snapshot. If the service is unavailable, the console shows `UNAVAILABLE` and
must not invent state or start a second runtime.

Overview groups session authority, market readiness, pipeline readiness, and
operator guidance. Settings groups lifecycle identity, market input,
operation/context, costs/policy, and controls, with stable selected/saved/
runtime columns and compact narrow-terminal fallbacks. The snapshot cache is a
separate observer lane: the console displays publication, persistence, and
diagnostics queue pressure but does not consume those queues. Cache publication
waits only for short-lived cache readers after releasing runtime state, so a
reader collision cannot silently discard the next complete snapshot.

With the service started using `V2_MARKET_LIVE=1`, the Settings panel can
toggle the public Binance feed with `Ctrl+P`. The control is available only
while the session is `CLOSED`; it is an operational capture control rather
than a persisted Settings field, and it does not enable live execution.
Settings controls send typed commands through `OperatorPort`; the runtime
validates and owns every change, and the TUI updates only from the complete
snapshot returned by that command or a later refresh.

- `runtime`: coordinates events; it does not own business formulas.
- `market`: owns book, state, features, readiness, and provenance.
- `intelligence`: owns thesis and online opportunity evidence; it cannot trade.
- `risk`: owns independent vetoes and position supervision; it cannot depend on
  persistence or UI.
- `entry`: owns candidate scheduling and entry eligibility; it cannot rewrite
  the principal thesis.
- `execution`: owns cost, spread, slippage, impact, and fill assessment.
- `simulation`: owns Shadow lifecycle and shares the decision pipeline boundary.
- `telemetry`: measures lag, latency, queues, freshness, drops, and degradation.
- `tui`: renders snapshots only and has no domain calculations.

Roadmap 5 implementation evidence is recorded in
[the auditor review](audits/roadmap-5-review.md). The slow window is retained
only as a testable source of regime/persistence evidence; it is not assumed to
provide predictive profitability.

Roadmap 5A market-visualization evidence is recorded in
[its auditor review](audits/roadmap-5a-review.md). The credential-free live
proof confirms the source and book values reach the operator snapshot; it does
not claim predictive edge or authorize an order path.

## Roadmap 5B institutional market evidence

Roadmap 5B extends collection without starting prediction. Binance Futures
depth uses its dedicated `/public/stream` route, while aggregate trades,
mark/index/funding, and partial liquidation snapshots use the independent
`/market/stream` route required by Binance's 2026 migration. Sampled open
interest and the Binance Spot reference retain their own bounded workers. The
sequence-valid Futures book remains the only liquidity-state authority.

```mermaid
flowchart TD
    FP[Binance Futures /public<br/>depth and book] --> N[Normalized point-in-time events]
    FM[Binance Futures /market<br/>aggTrade, mark and forceOrder] --> N
    OI[Bounded OI poller] --> N
    SP[Binance Spot streams] --> N
    N --> C[Canonical market acceptance]
    C --> B[Sequence-valid book and context]
    C -. bounded try_send .-> Q[Market Evidence queue]
    B -. reusable snapshots .-> Q
    S[Exact Arc SettingsSnapshot] --> C
    S --> Q
    Q --> E[Independent evidence calculators]
    E --> ES[Versioned EvidenceSnapshot]
    ES -. observer cache .-> T[Ratatui Market workspace]
    ES -. bounded try_send .-> P[Segmented Parquet recorder]
    P --> M[Checksum and completeness manifests]
    ES --> X[Future Intelligence only after holdout and ablation]
```

The dotted lanes are secondary and bounded. A saturated Evidence or recorder
queue records drops/incomplete coverage; neither queue can delay canonical
book processing or supervision. Every internal settings-aware owner receives
the same immutable `Arc<SettingsSnapshot>`. Reduced Futures, Spot, and OI DTOs
exist only at the external Binance boundary and retain source revision and
fingerprint.

Latency is also runtime-owned evidence. The source event clock is never reused
as a local processing clock, and missing observations are never rendered as a
measured zero.

```mermaid
flowchart TD
    SE[Source event time] -->|source-receive| LR[Local receive time]
    LR -->|canonical processing| CA[Canonical accepted]
    SE -. usable remote clock .->|end-to-end age| CA
    CA -. bounded handoff .-> ER[Evidence ready]
    ER -. bounded handoff .-> PS[Parquet segment persisted]
    FP[Futures public] --> D[Per-source bounded distributions]
    FM[Futures market] --> D
    SP[Spot] --> D
    OI[Open Interest HTTP] --> D
    D --> OS[Versioned OperatorSnapshot]
    CA --> OS
    ER --> OS
    PS --> OS
    OS --> T[Ratatui Runtime health]
```

Each distribution carries current, count, capacity, p50, p95, p99, maximum,
and `NO_SAMPLES`, `WARMING`, `READY`, or `CLOCK_SKEW`. Evidence and recorder
ages include bounded queue residence from their local handoff. The TUI only
aligns and colors those runtime values; it does not calculate percentiles.

The Market workspace renders aligned Flow, Liquidity, Derivatives/forced-flow,
and Spot/perpetual panels directly from the runtime snapshot. `PARTIAL`,
`STALE`, and `UNAVAILABLE` are visible states. Futures market route health is
published independently from book health, and compact layouts preserve the
runtime-provided unavailable reason. The console performs no feature
calculation and displays no long/short signal. Formal definitions and
limitations are frozen in the
[institutional evidence registry](theory/institutional-market-evidence-registry.md).
The collection verdict and explicit non-predictive boundary are recorded in
the [collection-quality report](audits/roadmap-5b-collection-quality.md) and
[Roadmap 5B auditor review](audits/roadmap-5b-review.md).

## Roadmap 5C canonical measurements

Before Thesis, Risk, or Execution add more numbers, V2 freezes one internal
measurement vocabulary in
[the measurement contract](contracts/measurements.md) and
[ADR 0005](adr/0005-canonical-internal-measurements.md).

```mermaid
flowchart TD
    BP[Binance provider units] -->|checked once| M[measurement-contract-v1]
    UI[Operator input units] -->|normalize before snapshot| M
    M --> ST[Canonical persisted Settings snapshot]
    ST --> RT[Canonical runtime and evidence]
    RT --> W[Versioned operator wire]
    RT --> D[Parquet rows and manifests]
    W --> T[Read-only TUI formatting]
    G[Architecture guard] -. prevents drift .-> M
```

Internally, time is microseconds, relative economics are basis points,
fractions and signed ratios remain distinct, price is quote per base, quantity
is base, and notional/depth is quote. Evidence no longer accepts free-form unit
strings. Every internal module reads the same complete immutable Settings
snapshot without converting it. The console renders the stable runtime unit
label and may change only human presentation, never the stored meaning. The
[Roadmap 5C auditor review](audits/roadmap-5c-review.md) records the inventory,
compatibility rules, and validation evidence.

## Roadmap 5D market-data integrity

Roadmap 5D closes the factual chain before predictive work. The governing
[market-data integrity contract](contracts/market-data-integrity.md) separates
source truth, canonical retention, derived views, time sampling, evidence
quality, durable lineage, and presentation.

```mermaid
flowchart LR
    B[Binance WS + REST<br/>U · u · pu · grid] --> A[Loss-aware adapter<br/>generation + bounded admission]
    A --> C[Exact canonical book<br/>up to L1000 per side]
    C --> V[Rank/distance views<br/>L1 ... L1000 + coverage]
    C --> T[Cadence context<br/>expected · observed · missing]
    V --> E[Evidence quality<br/>freshness + span + coverage]
    T --> E
    E -. bounded handoff .-> D[Typed capture run<br/>Parquet + manifest + checksum]
    E -. cached snapshot .-> O[Read-only TUI<br/>recovery · sequence · depth · quality]
    D --> R[Replay integrity gate]
    R --> I[Roadmap 6 remains gated]
```

The first buffered delta bridges the REST snapshot with
`U <= lastUpdateId <= u`; only subsequent deltas require
`pu == previous u`. Any hidden depth loss is therefore converted into an
explicit invalid generation and asynchronous resnapshot. Operator depth is a
view setting: changing L5 to L1000 does not reconnect Binance or discard the
canonical book, reset context, or reduce evidence depth. Analysis always reads
the deepest actual source-backed coverage; the selector changes terminal rows
only. The Market workspace shows source generation, `U/u/pu`,
retained versus selected depth, per-side coverage, checksum, recovery reason,
cadence progress, and evidence quality from runtime-owned snapshots.

An adapter replaced by Settings, disable, deep refresh, or canonical rejection
enters bounded asynchronous retirement. Its obsolete events are discarded, but
its exact loss channel is drained through worker disconnect before release; an
overfull retirement set publishes explicit lineage overflow.

Datasets use typed schema 3 payloads in collision-free capture-run namespaces.
The current writer persists the exact per-row feature identity and loss-aware
typed payload. Explicit readers accept schema 2 only when its manifest proves
one unambiguous feature version; schema 1 remains diagnostic-only and can never
grant replay authority.
Continuity is tracked across rows and segment boundaries per source,
instrument, family, and generation according to the source protocol: depth
persists `pu` and uses snapshot overlap followed by `pu == previous u`, never
the false assumption that every `U` or timestamp must increment by one.
Existing final files are never replaced;
Settings changes that preserve market state rotate an attributed segment inside
the same run instead of creating an independently unreplayable history. A
versioned completion marker binds capture identity, final segment count, and an
ordered-manifest SHA-256 root; it is published by synchronized temporary write
and atomic rename. A durable `run.active` sentinel is removed only after the
completion directory sync succeeds. Active, abandoned, malformed, incomplete, root-mismatched,
or loss-bearing captures fail replay verification and are ineligible for
retention. Evidence rows also persist
whether market input or cadence context triggered the calculation, so semantic
replay executes the same owner transition. Pair changes reset replay context
and evidence owners exactly as production does, while view-only changes preserve
them. Adapter and evidence loss handoffs use independent fixed-capacity
channels; recorder loss uses typed commands with reserved headroom in its one
bounded physical channel. Each admitted boundary remains exact, and overflow
is an explicit fail-closed fact rather than a fabricated aggregate range. A
transient recorder-start or exact-loss-admission failure keeps every individual
attributed loss and aggregate overflow pending and retries it before later evidence work. Authority and
persistence watermarks are separate, so retry cannot double-count or silently
consume the loss. Active and retiring depth adapters share one atomic source-
generation clock. Deep coverage is research evidence
only and does not grant a trade signal or live-order path.

## Non-blocking rule

No V2 module may synchronously wait for SQLite, Parquet, exchange recovery,
MCP, model loading, or UI rendering on the canonical event path. Bounded queues,
explicit timeouts, coalescing, and fail-closed entry behavior are mandatory.
Open-position protection continues from in-memory state when audit publication
is degraded.

## Auditor evidence required

Every module submission includes the failing test, passing test, replay proof,
latency percentiles, queue/memory behavior, dependency boundary result, and a
statement of what remains unavailable. A module is not complete because it
produces more candidates; it is complete when its behavior is explainable,
bounded, and independently testable.

### Global-account policy in Settings

With the session CLOSED, use `g` to stage the public global-account sampler,
`J` for poll cadence, `K` for maximum provider-data age, and `a` to save/apply.
`Ctrl+P` still starts/stops public capture. Editing alone does not start a source.
The separate policy card shows SELECTED and RUNTIME, applied revision/hash,
CLOSED/OPEN lock and capture policy. ON is green, OFF red, absent values gray.
CONFIGURED describes configuration; live observations/quality remain in Audit.
Older peers, busy readers and mismatched identities show unavailable/refreshing.

```mermaid
flowchart LR
    Keys["Settings g / J / K"] --> Stage["Backend: CLOSED candidate"]
    Stage --> Apply["a: existing full Settings transaction"]
    Apply --> Arc["Same complete applied Arc"]
    Arc --> Sources["Independent source owners"]
    Stage -. "PS1 scalar view" .-> TUI["One policy card"]
    Arc -. "revision + hash" .-> TUI
```

The operator component and task8.4 integration are accepted; task8.5 is active.
This does not close F1 or the observation foundation. Active windows remain in memory; cold startup
refills current sources. Old-session recovery remains deferred.


## Roadmap6 book attachment (24/24 book tasks)

Five descriptive book modules now publish above the base through ONE optional
worker/cache, one typed same-Arc consumer port and one ANALYSIS1 envelope on the
existing runtime.sock. Build service AND console with `--features roadmap-6-analysis`.
Settings3/F10/e stages analysis, existing `a` applies while CLOSED, Ctrl+P controls
capture; panel6 and `[`/`]` show five pages. Default disabled. No second collector,
per-module socket or domain calculation in the TUI. The complete Settings Arc
is shared by every internal owner; view DTOs exist only at the operator boundary.

[Attachment audit](audits/roadmap-6-book-attachment.md),
[channel standard](contracts/analysis-channel.md) and
[predictor/study contract](contracts/book-predictor-extension.md) record exact
proofs, hypotheses and limitations. Broader Roadmap6 and statistical6.0c remain
open. No model fit, forecast or trading authority is enabled.


6.1.1–6.1.3 are now complete: [native baseline input/model contracts](contracts/baseline-input-selection.md),
causal admission and exact B0/B1/C1 selection. [Acceptance](audits/baseline-input-selection.md)
records the20 new checks and owner-lineage limits. Algorithms6.1.4 are NEXT;
no trained model or predictive activation is implied by contract completion.
