# V2 Construction Guide

V2 is built as small, composable modules around explicit ports and typed
assessment envelopes. Each module must have one responsibility, an English
public contract, unit tests, replay or characterization coverage, and an
explicit failure policy.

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
task8.5. Overall progress is90/115. F1 now has real public Binance receipt,
60-second asynchronous stress, recording isolation, original release checks and
compatibility evidence. [Full F1 exit](audits/positioning-f1-exit.md) maps every
gate; F2/F3 and combined9 remain open.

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
