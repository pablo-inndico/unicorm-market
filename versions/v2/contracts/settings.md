# V2 Runtime Settings Contract

## Purpose

Proposed additive resource-accounting API (Roadmap5E, not a setting): the exact
scope in audits/roadmap-5e-custodied-export-plan.md introduces a pure read-only
SettingsSnapshot::requested_allocation_bytes()->Option<usize>. It measures
requested owned bytes including private metadata/String/Vec capacities, without
serializing, reducing or changing the complete shared snapshot. Callers charge
Arc/allocator/native overhead separately as documented by that API. A consumer
may report its own export UnsupportedBudget; it must not change accepted
Settings, hash/schema, validation, canonical units or other modules' state.
This paragraph is a design proposal until the focused source is approved.

Settings are part of the decision input, not UI preferences. Every accepted
runtime session uses one immutable, versioned settings snapshot. A change creates
a new revision and applies only at a safe session boundary; it never mutates the
inputs of an already evaluated event.

## Three Configuration Layers

### 1. Operator settings

These are explicit, persisted, validated, and shown to the operator.

### 2. Runtime safety settings

These protect the process and cannot be loosened by a normal session update.
They are versioned deployment configuration, reviewed with the runtime contract.

### 3. Derived and observed values

These are calculated from the snapshot or live state and must never be saved as
independent authority: horizon roles, readiness, risk amount in quote currency,
effective notional, lag, queue depth, freshness, gate status, and confidence.

## Operator Settings

### Session and venue

| Setting | Unit | Rule |
| --- | --- | --- |
| `symbol` | symbol | Initial V2 scope is one USDT-margined symbol, normally `BTCUSDT`. |
| `venue` | enum | Binance Futures adapter identity; no live order authority. |
| `market_type` | enum | `usdt_margined_perpetual`. |
| `execution_mode` | enum | `shadow` only in V2; live is not a selectable default. |
| `starting_capital_quote` | USDT | Positive finite value used for simulation sizing. |
| `margin_mode` | enum | `isolated` or `cross` for simulation semantics; must be explicit. |
| `leverage` | x | Simulation input for margin/notional calculations, not a way to bypass Risk. |
| `max_notional_quote` | USDT | Hard notional cap independent of leverage. |
| `max_concurrent_positions` | count | Initial value should be `1` until multi-position evidence exists. |

### Operational profile and context windows

The operator defines one operational profile. Fast and slow windows are
observational context inputs, not independent trading profiles. The runtime
must not infer targets, stops, or timeouts from a lookback window alone.

| Setting | Unit | Rule |
| --- | --- | --- |
| `operation.horizon` | duration/event count | The only operator-selected operation horizon; explicit and versioned. |
| `operation.timeout_policy` | enum/config | `hold`, `close`, or `unavailable`; derived from the operation policy and never hidden. |

The following values are derived from `operation.horizon` and a versioned
`ContextWindowPolicy`; they are not independent operator settings:

| Derived value | Unit | Rule |
| --- | --- | --- |
| `operation.max_holding` | duration/event count | Hard holding cap derived by the operation policy. |
| `operation.decision_cadence` | duration/event count | New-entry cadence derived by policy; not event arrival frequency. |
| `operation.profile_expiry` | duration/event count | Validity duration derived by policy. |
| `operation.warmup_policy` | duration/count | Required evidence derived by policy. |
| `context.fast_window` | duration/event/volume | Microstructure timing, flow, spread, depth, and deterioration context. |
| `context.slow_window` | duration/event/volume | Volatility, persistence, liquidity regime, and structural context. |
| `context.aggregation_policy` | enum/version | Versioned time, event, or volume aggregation policy. |
| `context.window_policy_version` | identifier | Identity required to reproduce all derived context values. |

The active V2 policy is documented in
[`theory/context-windows.md`](../theory/context-windows.md). For example, a
600-second operation horizon derives a 120-second fast context and a
3,600-second slow context. The runtime reports their measured coverage and
warm-up state; it never treats a ready context as a target, stop, or entry
authority.

`lookback window`, `forecast horizon`, `holding limit`, and `decision cadence`
remain distinct concepts, but only `operation.horizon` is selected directly by
the operator. Context readiness does not authorize an entry; only a ready
operation profile can supply payoff barriers.

### Risk budget

| Setting | Unit | Rule |
| --- | --- | --- |
| `per_trade_loss_fraction` | fraction | Maximum planned loss relative to session capital. |
| `max_exposure_fraction` | fraction | Maximum notional/exposure relative to capital. |
| `daily_loss_limit_fraction` | fraction | Session-level stop for new entries. |
| `max_drawdown_fraction` | fraction | Session-level safety stop. |
| `max_stop_distance_bps` | bps | Rejects plans with an excessive invalidation distance. |
| `min_liquidity_depth_quote` | USDT | Minimum executable depth for the configured size. |
| `max_spread_bps` | bps | Entry safety ceiling. |
| `max_volatility_bps` | bps/window | Shock boundary for new entry. |
| `max_signal_age` | duration | Maximum age of thesis/opportunity evidence. |
| `kill_switch` | enum | `armed`, `block_entries`, `exit_only`, `halt_all`; default is safe. |

Position Risk thresholds for `HOLD`, `REDUCE`, `TAKE_PARTIAL_PROFIT`, and
`EXIT` must be explicit as a separate position-supervision profile. They cannot
be silently reused from entry thresholds.

### Execution and economics

| Setting | Unit | Rule |
| --- | --- | --- |
| `entry_fee_bps` | bps | Operator-saved fee assumption with provenance. |
| `exit_fee_bps` | bps | Operator-saved fee assumption with provenance. |
| `entry_slippage_bps` | bps | Entry fill assumption. |
| `exit_slippage_bps` | bps | Exit fill assumption. |
| `fee_profile_source` | enum | Published schedule, account schedule, session config, or conservative simulation. |
| `fill_mode` | enum | `taker` initially; maker requires a separate fill model. |
| `impact_model_version` | identifier | Versioned impact calculation; no untracked formula changes. |
| `funding_policy` | enum | Include, exclude, or unavailable with explicit authority. |
| `minimum_net_edge_bps` | bps | Minimum remaining edge after the complete non-overlapping cost stack. |
| `minimum_expected_utility_bps` | bps | Entry gate; must be positive unless a separately approved policy says otherwise. |
| `cost_safety_margin_bps` | bps | Extra uncertainty reserve, distinct from explicit fees/slippage. |

The stack must remain auditable:

```text
fees + spread + slippage + impact + management/timeout erosion
```

Target, stop, and timeout are scenario outcomes, not costs. A missing target or
timeout authority is `unavailable`, not a constant fallback.

### Market-data and evidence policy

| Setting | Unit | Rule |
| --- | --- | --- |
| `book_depth_levels` | count | Operator-visible L1/L5/L10/L20/L50/L100/L500/L1000 rows only; capture, canonical retention, context, and evidence remain independent at the deepest source-backed coverage. |
| `subscriptions` | enum list | Trades, depth, mark/index, funding, open interest, and reliable forced-flow sources. |
| `feature_set_version` | identifier | Versioned theory-backed feature set. |
| `evidence_policy_version` | identifier | Versioned aggregation and disagreement policy. |
| `missing_data_policy` | enum | `degrade`, `unavailable`, or `block_entry`; never infer neutral evidence. |
| `disagreement_policy` | enum | Preserve conflict, reduce confidence, or block entry. |
| `book_gap_policy` | enum | Invalidate entry authority and recover asynchronously. |

V2 Roadmap 4 persists these values in the immutable snapshot and applies them
only when the session is closed:

| Setting | Unit | Rule |
| --- | --- | --- |
| `subscriptions` | enum list | Public trades, depth, mark price, funding, and open interest streams. |
| `book_depth_levels` | enum | Visual rank projection over one L1000-bounded reconstructed book; changing it cannot reconnect, truncate, or reset analytical state. |
| `stale_after_us` | microseconds | Canonical age after which the local book becomes `STALE`. |
| `missing_data_policy` | enum | `degrade`, `unavailable`, or `block_entry`; never neutral fallback. |
| `disagreement_policy` | enum | Preserve conflict, reduce confidence, or block entry. |
| `book_gap_policy` | enum | Recover and invalidate, or block entry. |
| `reconnect_limit` | count | Bounded adapter reconnect attempts. |
| `recovery_backoff_us` | microseconds | Canonical bounded delay between recovery attempts. |
| `futures_evidence_subscriptions` | enum list | Aggregate aggressor trades, mark/index/funding, sampled open interest, and partial liquidation snapshots. |
| `spot_evidence_subscriptions` | enum list | Binance Spot aggregate trades and book ticker required for same-venue reference alignment. |
| `open_interest_poll_us` | microseconds | Canonical bounded REST sampling cadence; minimum 1,000,000 µs and never represented as an event-complete stream. |
| `futures_freshness_us` | microseconds | Canonical independent age budget for streaming Futures evidence. |
| `spot_freshness_us` | microseconds | Canonical independent age budget for Spot reference evidence. |
| `open_interest_freshness_us` | microseconds | Canonical age budget no shorter than the configured sample cadence. |
| `liquidation_freshness_us` | microseconds | Canonical age budget for explicitly partial forced-flow snapshots. |
| `max_cross_source_skew_us` | microseconds | Canonical maximum point-in-time join skew; larger skew makes cross-market evidence unavailable. |
| `evidence_set_version` | identifier | Frozen finite registry version; not a model or directional signal version. |
| `dataset_policy` | bounded policy | Enable flag, queue capacity, Parquet segment rows, and retained segment count. |

An accepted market-settings revision is the only runtime authority. Applying a
new pair resets incompatible book and price evidence to `UNAVAILABLE`, restarts
an active public-data adapter, and requires a fresh matching exchange snapshot.
Changing display depth only changes the visible rank projection; it does not
reconnect, truncate analytical depth or reset compatible source state. Editable staged values never configure
the adapter or masquerade as runtime-applied values in operator snapshots.

## Roadmap6 book-analysis policy (Settings V10)

The five-module [book analysis plan](order-book-analysis-plan.md) implements one
additive `candidate.book_analysis` policy INSIDE the same complete SettingsSnapshot.
It defines enablement, band edges in bps, cadence in us, concentration threshold,
temporal coverage, depletion trigger and recovery fraction. Nondefault policy
selects append-only schema10; defaults preserve legacy schema selection. Exact
defaults/validation live in that plan and settings/book_analysis.rs. Legacy saved
settings remain unchanged. Runtime/TUI attachment6.B6 is complete and remains default disabled. This policy
does not authorize a predictive study or orders.

All five internal modules and their consumer integration receive clones of the
same full SharedSettingsSnapshot Arc. No BookSettings DTO, per-module copy,
private environment override or conversion accessor is permitted. Pointer
identity, CLOSED Apply, OPEN rejection, no-op save, legacy default OFF and
old-reader compatibility are explicit 6.B0 TDD requirements. Only the external
provider boundary retains its existing translation exception. Display depth
does not configure these analytical bands or reduce canonical depth.

## Runtime Safety Settings

All accepted and persisted settings follow the
[V2 internal measurement contract](measurements.md). A UI, CLI, migration, or
provider boundary may receive seconds or milliseconds for human or external
compatibility, but it converts and validates them before constructing the
immutable snapshot. Every internal consumer receives the same complete shared
snapshot and reads canonical fields directly; settings conversion accessors
are forbidden.

These are not normal operator knobs:

- bounded channel capacities and maximum retained bytes/events;
- maximum event batch size and per-stage work budget;
- ingress, canonical, feature, Risk, execution, and decision deadline budgets;
- freshness thresholds and stale-data escalation levels;
- external recovery timeout, retry cap, generation/epoch validation;
- audit outbox capacity and durability failure policy;
- snapshot publication cadence and coalescing policy;
- maximum memory and worker count for the declared workload;
- live execution hard-disabled flag.

Initial measured targets inherit the V1 contract: feature p95 `< 5 ms`, Risk
p95 `< 1 ms`, decision p95 `< 2 ms`, accepted-event p99 `< 250 ms`, and maximum
accepted-event lag `< 1 s`. These are acceptance budgets, not operator knobs
that may be loosened to create more trades.

## Derived Values

The runtime calculates and exposes, but does not accept as independent input:

- horizon roles and readiness;
- risk amount in quote currency;
- maximum quantity from stop distance, capital, exposure, depth, and venue rules;
- effective notional and margin requirement;
- target/stop/timeout scenario distribution;
- expected utility and its component breakdown;
- five gate states and their blockers;
- ingress/canonical/stage/audit lag;
- queue saturation, coalescing, drops, freshness, and degradation;
- configuration fingerprint and revision identity.

## Snapshot and Update Rules

### Positioning timing policy and schema V9

The Settings-only compatible evolution is scoped by
[`positioning-settings.md`](manifests/positioning-settings.md). It does not
activate a sampler or expose new console controls by itself. Runtime and
operator integration remain separate8.3 stages with full shared Settings.

| ObservationPolicy field | Canonical unit | Compatibility default |
| --- | --- | --- |
| global_account_ratio_poll_us | microseconds | 300000000 |
| global_account_ratio_stale_after_us | microseconds | 600000000 |
| top_trader_account_ratio_poll_us | microseconds | 300000000 |
| top_trader_account_ratio_stale_after_us | microseconds | 600000000 |
| top_trader_position_ratio_poll_us | microseconds | 300000000 |
| top_trader_position_ratio_stale_after_us | microseconds | 600000000 |

The fixed provider period is300000000us, independent of operation windows.
Each poll is between that period and86400000000us inclusive; each stale budget
is at least the checked sum of poll and period, even if its source is disabled.
Consumers read these canonical properties directly without converting units.

Explicit CLOSED Apply selects V9 if any positioning flag is enabled or timing
is nondefault. V9 preserves the V8 wire layout through field66, appends these
six fields at67-72 in table order and uses the settings-v9 canonical hash
domain with fnv1a64-v1. Stored V6/V7/V8 schemas verify their own hash and retain
exact bytes and metadata, including already-enabled reserved flags; loading
does not silently migrate or authorize the new source policy. Explicit Apply
migrates such a legacy candidate even when values match. Repeating the same
candidate AND selected schema reuses the accepted Arc without another save.
Nonpositioning/default Apply retains V6/V7/V8 selection and frozen hashes.

Migration control is private decoded provenance, never user-visible reason
text. Only the V5 decoder marks pending canonical migration; restore clears
the bit locally before saving and publishes only after save succeeds. Current
records carrying the same reason text never trigger a save. This bit is neither
wire nor hash input. Inline layout and owned storage remain charged by
requested_allocation_bytes; original memory/latency budgets are unchanged.

Active-window policy (human decision2026-10-29): fresh runtime bootstrap stages
base/companion recording OFF; existing saved snapshots retain their exact flags.
The typed Settings command DisableDatasetRecording stages both flags=false only
while CLOSED; existing Apply validates/persists the complete candidate and
shares the same accepted Arc. It does not change source enablement, pair,
depth coverage, operation horizon or context-window derivation. Cold restart
warms live context from newly observed inputs; old-session restoration is
deferred to Roadmap9. Settings persistence itself remains required and small.

1. Validate the complete candidate settings object before publishing it.
2. Normalize boundary inputs to canonical units, then persist the accepted
   snapshot with schema version, revision, fingerprint, author, reason, and
   timestamp.
3. Publish it atomically to the runtime.
4. Rebuild dependent horizon state only after the new snapshot is accepted.
5. Do not manufacture missing horizons, costs, targets, or timeouts.
6. Reject mid-event changes; apply updates at an explicit session boundary.
7. Keep live execution disabled even if a future adapter exists.

### Runtime authority pipeline

The four states are deliberately distinct and must never be substituted for
one another:

```text
editable candidate -> persisted/accepted snapshot -> runtime-applied snapshot
                                               OPEN -> pinned session snapshot
```

- `staged` is only an editable candidate. It must not configure any consumer.
- `accepted` is the atomically persisted snapshot and revision authority.
- `applied` is the exact accepted snapshot shared as one immutable in-memory
  instance by every settings-aware internal runtime consumer at the
  closed-session boundary.
- `loaded` is the same immutable snapshot pinned when the session opens.

### Internal sharing and external translation

The optional observation recorder exposes its original complete authority through
`ObservationRecorderSet::settings_snapshot()`. Linked dataset operator metadata
retains that same full Arc. A recorder with another allocation is rejected as a
source of capture identity, even when its numeric revision/fingerprint match.
The paired observation/metadata publication is accepted or delayed as a whole;
the observer cannot discard foreign metadata to pretend it is a legacy frame.

The runtime represents an applied revision as `Arc<SettingsSnapshot>`. Runtime,
Market, Context, Market Evidence, the dataset recorder, and every future
settings-aware domain stage retain clones of
that `Arc`; cloning the handle does not clone or reduce the snapshot. Each
module reads only its owned properties directly from the complete object.

This rule prevents configuration drift such as Market running with a new depth
while Context still carries an old horizon-derived profile. Application of a
new closed-session revision replaces all internal handles before the next
event is accepted. Tests verify both revision/fingerprint equality and shared
allocation identity.

External adapters are the sole exception because their DTOs belong to a
technology boundary. A boundary mapper may build a reduced adapter config, but
it must attach the source settings revision and fingerprint. Those provenance
fields are audit identity, not restart triggers: an adapter restarts only when
one of the values it consumes changes. Before a complete snapshot is applied,
the mapper returns `unavailable`; it must not manufacture a default adapter
configuration or open a connection from staged values.

```mermaid
flowchart TD
    A[Accepted Arc SettingsSnapshot] --> R[SessionRuntime]
    R --> M[MarketRuntime reads pair/depth/stale policy]
    R --> C[ContextAggregator reads operation/cost policy]
    R --> E[Market Evidence reads freshness/join policy]
    E --> P[Dataset recorder reads segmentation/retention policy]
    R --> F[Future Risk/Execution modules read owned fields]
    R --> B[External boundary mapper]
    B --> D[Adapter DTO + source revision/fingerprint]
```

The operator snapshot exposes saved and applied revision/fingerprint identities
plus a full-candidate sync state. Comparing only symbol or depth is insufficient.
Changing one field must preserve every unrelated staged field, and an adapter
may restart only when its own applied projection changes.

| Settings family | Current V2 consumer | Current status |
| --- | --- | --- |
| pair, book depth | canonical market owner | active |
| subscriptions, reconnect limit, recovery backoff | Binance public-data adapter | active |
| stale threshold | market supervision | active |
| operation horizon, entry/exit fees, spread reserve | context and operation-cost profile | active |
| evidence subscriptions, freshness, join skew, evidence version | bounded Market Evidence lane | active |
| dataset enablement, queue, segmentation, retention | asynchronous Parquet recorder | active |
| capital, margin, leverage, notional/position limits | future sizing/Risk/Execution | persisted, deferred |
| loss/exposure budgets, minimum utility, kill switch | future Risk/Decision | persisted, deferred |
| missing-data and disagreement policies | future intelligence/Risk gates | persisted, deferred |
| book-gap entry policy | future Risk gate; recovery already invalidates the book | persisted, deferred |

`persisted, deferred` means the value participates in validation,
serialization, fingerprinting, restart restoration, and audit identity, but no
current module is allowed to claim that it enforces the value. Activation
requires the named roadmap module and independent tests.

The operator lifecycle is explicit: a session is `closed` while Settings are
editable and `open` after the accepted snapshot is loaded into runtime memory.
Opening a session does not stop asynchronous market-data ingestion. It locks
the Settings editor for the lifetime of that session; closing the session turns
off new-entry authority and reopens the editor while supervision can continue.
The backend control plane enforces this boundary before persistence, so a UI
race cannot create a durable profile that was not accepted by the runtime.

### Operator input boundary

The TUI is snapshot-only for every displayed market, metric, health, and domain
value, but it is not interaction-free. It is the minimal local operator client
for two explicit input families:

1. a complete typed Settings candidate, editable and applicable only while the
   session is closed; and
2. typed lifecycle commands to open/close the session and enable/disable the
   public market-data socket.

The TUI never changes an in-memory snapshot, opens a Binance connection, writes
Settings, or decides whether a command is legal. It sends the typed command
through `OperatorPort`; the headless runtime validates the session boundary,
persists or applies authoritative state, starts/stops its adapter when required,
and publishes the outcome in a new versioned operator snapshot. A rejected
command leaves the last complete snapshot intact and returns an explicit reason.

## Auditor Review

The auditor rejects a settings change when it:

- hides a default that changes economics or horizon behavior;
- combines fees, spread, slippage, or impact twice;
- lets leverage bypass notional or loss limits;
- changes Risk authority without independent tests;
- loosens a latency or queue budget to hide a regression;
- uses observed lag or gate state as if it were operator configuration;
- cannot be reproduced from the persisted snapshot.

## Global-account operator policy (PS1)

The optional `OperatorPort::global_account_policy` read returns a scalar,
version1 external view. It is never an internal module configuration. Internal
sources still receive the same complete immutable Settings snapshot Arc. The
legacy OperatorSnapshot and its wire fields are unchanged.

While CLOSED, Settings `g` stages global-account sampling ON/OFF; `J` cycles its
poll cadence; `K` cycles its maximum provider-data age. `a` uses the existing
full-candidate persist/commit transaction; Ctrl+P controls public capture. Staged
edits do not activate a source. OPEN edits are rejected by the backend. Existing
identical-save revision/fingerprint deduplication remains authoritative.

All operational durations remain canonical microseconds. Poll presets are
300000000,600000000,900000000; age presets are600000000,900000000,1800000000,
3600000000. Age must cover poll plus the existing300000000 provider period.
Finite age selection falls back to that checked minimum for valid custom long
cadences; it cannot search an infinite preset cycle. Default remains sampler OFF,
poll300000000 and age600000000. UI duration formatting is presentation only.

`GLOBAL_ACCOUNT_POLICY` returns a separate PS1 frame (at most512bytes). Typed
edit tokens are GLOBAL_ACCOUNT_TOGGLE, GLOBAL_ACCOUNT_POLL_NEXT and
GLOBAL_ACCOUNT_AGE_NEXT. Closed enums/booleans, exact17fields, schema and coherent
optional applied identity/timing groups are checked. Older ports default to an
explicit Unsupported result. Legacy applied schema<9 has no operational timing
values; enabled legacy configuration requires explicit Apply. Unapplied is
UNCONFIGURED. Configured is a policy state, never proof of healthy live data.

The runtime uses try-only state/session reads and copies scalars from its staged
candidate and borrowed applied Arc. It releases guards before encode/I/O; busy
or poisoned reads return delayed/unavailable. SettingsPort::try_session_state
returns None on contention/poison rather than inferring CLOSED. The console reads
only in Settings, stores one result and compares applied revision/fingerprint
and session with its base snapshot before composing the view. Mismatch displays
refreshing. Policy failures do not replace the market snapshot or lifecycle keys.
The Unix policy adapter uses nonblocking Mio1.2.2 connect/read/write and Poll.
One monotonic100ms deadline covers the entire exchange, including partial progress
and interruptions; full-backlog WouldBlock fails promptly. Reply buffering is
bounded to514bytes including framing allowance. There is no blocking fallback
or request thread. This is a transport deadline, not a runtime performance claim.

## Top-trader-position operator policy (PP1)

Settings v/V/Y stages F3 enable/poll/max-age only while CLOSED; a applies through
the existing full-candidate transaction and deduplication. F1 g/J/K, F2 u/U/I and
Ctrl+P remain. TOP_POSITION_POLICY is a bounded PP1 external scalar query, never
internal module configuration. All internal F3 consumers retain the same full
Settings Arc; no conversion accessors. One absolute100ms refresh allowance covers
all F1/F2/F3 policy queries. Credentials are process-only explicit stdin inputs,
not editable/queryable Settings. Both credential flags consume F2 then F3 records.


## Adaptive policy extension — schema11

`SettingsCandidate.adaptive_model` is part of the SAME complete immutable runtime
Settings Arc, never an internal reduced configuration. Canonical fields:
`enabled=false`, `update_interval_us=1800000000`, `retention_us=7200000000`,
`minimum_pairs=10`. Enabled retention must exceed H; all values are validated by
CLOSED Apply. Schema11 appends four fields to schema10; unchanged default policy
preserves prior schema, fingerprint and bytes. Exact no-op Apply is unchanged.

Settings F11 stages typed adaptive edits via existing ANALYSIS_EDIT; `a` applies
while CLOSED. Cadence choices15/30/60min, retention2/4/8h and pairs10/20/30 are
project UI choices, sent in canonical units. An edit does not mutate an applied
snapshot. Model replacement is a separate epoch/snapshot operation and does not
change Settings, reopen a session, reconnect Binance or bypass admission/Risk.
Only external operator wire DTOs may project policy fields. See adaptive-models.md.
