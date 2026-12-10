# Operator TUI Observability Specification

## Purpose

Define a lightweight terminal operator surface that observes the headless runtime without embedding domain logic in the interface.

The V2 implementation SHALL use `ratatui` for widgets/layout/rendering and
`crossterm` for terminal input, raw mode, alternate screen, mouse events, and
resize events. A prompt/line-oriented REPL is not an accepted operator surface.

The TUI SHALL be a separate attach/detach process. The headless runtime SHALL
own session state, persistence, supervision, and command authority. The TUI
SHALL consume versioned snapshots through an operator port and SHALL never
instantiate or own the runtime core. Closing the TUI MUST NOT stop the runtime
or close the trading session; reopening it MUST attach to the current runtime
snapshot. If the runtime endpoint is unavailable, the TUI MUST show an
explicit unavailable state and MUST NOT create a local fallback runtime.

## ADDED Requirements

### Requirement: Roadmap6 analytical views SHALL remain optional snapshot consumers

After explicit implementation approval, the TUI SHALL render thesis, horizon,
range, expiry, input/model provenance, support/conflict and dominant unavailable
reasons only from the versioned analytical publication. An absent or disabled
analysis layer SHALL preserve current market/Settings/session/Ctrl+P behavior.
It SHALL NOT calculate new features, confidence, targets or model admission.

#### Scenario: A technically correct estimator has no predictive admission
- **WHEN** an analytical publication is advisory or unavailable pending later-outcome validation
- **THEN** the view SHALL distinguish descriptive context from a validated forecast
- **AND** it SHALL NOT display agreement or missing values as a numeric probability

#### Scenario: Analysis is absent or slow
- **WHEN** its optional publication is absent, expired or delayed
- **THEN** existing market views and operator controls SHALL remain usable
- **AND** the analytical view SHALL show the explicit local state without blocking acquisition

### Requirement: Book-analysis views SHALL render the same computed publication

The TUI SHALL render precomputed band depth/imbalance, concentration/interior
gap, sampled persistence/coverage and recovery status from the optional versioned
BookAnalysisSnapshot. Bid/ask columns/rows SHALL align in wide and narrow layouts.
Bars SHALL be used only for supplied meaningful ratios; missing/unsupported
values SHALL show their reason rather than a healthy empty bar. Settings identity,
represented region, age and sampling limitations SHALL remain inspectable.
The surface SHALL NOT recalculate these features or impose display depth on them.

#### Scenario: A band or temporal estimate is unsupported
- **WHEN** coverage is insufficient, sampling is warming, or recovery is censored
- **THEN** the view SHALL show that explicit section state alongside independent
  valid values, without zero-filling or claiming a trading signal

#### Scenario: Book analysis is disabled, absent or delayed
- **WHEN** the optional analytical section cannot be rendered as current
- **THEN** current market/Settings/session/Ctrl+P controls SHALL stay usable
- **AND** detaching the TUI SHALL NOT stop calculation or acquisition

### Requirement: The TUI SHALL expose lag and degradation honestly

The TUI SHALL show ingress lag, canonical lag, stage percentiles, queue saturation, freshness, audit lag, and degraded capabilities from runtime snapshots without deriving replacement values.

#### Scenario: Canonical processing is healthy but persistence is delayed

- **WHEN** audit lag grows while canonical lag remains within budget
- **THEN** the TUI SHALL show those as separate conditions and SHALL NOT label canonical processing as slow

#### Scenario: A latency distribution is empty or warming

- **WHEN** the runtime reports `NO_SAMPLES` or `WARMING` for a source or stage
- **THEN** the TUI SHALL show that readiness plus sample count/window capacity
- **AND** it SHALL NOT render zero as a measured current value or percentile

#### Scenario: Source and local latency differ

- **WHEN** source-receive lag, canonical-processing latency, evidence latency,
  or recorder lag have different values or authority
- **THEN** the Runtime health workspace SHALL keep them in separately labeled
  aligned rows with current, p50, p95, p99, maximum, samples, and readiness
- **AND** the TUI SHALL copy those values from the versioned snapshot without
  calculating percentiles or hardcoding a current value

### Requirement: The TUI SHALL be read-only with respect to trading decisions

The terminal surface SHALL consume versioned snapshots, events, and commands exposed by a runtime port and SHALL not calculate features, targets, utility, Risk, or execution decisions.

#### Scenario: The runtime is unavailable

- **WHEN** no fresh snapshot is available
- **THEN** the TUI SHALL show stale/unavailable status rather than infer state from old values

### Requirement: The TUI SHALL expose operationally useful views

The initial surface SHALL provide overview, market/book state, horizon thesis/opportunity, Risk/gates, shadow positions, event freshness, audit health, and configuration identity.

#### Scenario: A candidate is rejected

- **WHEN** an operator opens the decision view
- **THEN** the surface SHALL show the gate result, authority, dominant blocker, costs, horizons, and timestamps from the snapshot

### Requirement: TUI publication SHALL be decoupled from the hot path

The runtime SHALL publish coalesced human-rate snapshots through a bounded channel without delaying canonical ingestion, Risk, or protective simulation actions.

#### Scenario: Rendering falls behind

- **WHEN** the terminal cannot render every intermediate snapshot
- **THEN** the TUI MAY display the latest complete snapshot and its age while canonical events remain intact

#### Scenario: A snapshot reader overlaps cache publication

- **WHEN** the TUI holds a short-lived read guard while the operator publisher
  has a newer complete snapshot
- **THEN** the operator-only publisher SHALL wait for that cache guard and
  publish the newer snapshot instead of silently discarding it
- **AND** it SHALL release canonical runtime state before waiting on the cache

#### Scenario: Derived runtime queues are saturated

- **WHEN** publication, persistence, or diagnostics queues reach capacity
- **THEN** the independently cached operator snapshot SHALL continue to refresh
  and expose their current counters
- **AND** reading the TUI SHALL NOT be described or implemented as consuming or
  draining those runtime-owned queues

### Requirement: The TUI SHALL behave as a persistent panel workstation

The TUI SHALL render a persistent multi-panel layout with a navigation/focus
model, a main detail panel, a status/event panel, keyboard navigation, resize
handling, and optional mouse interaction. Panels SHALL be redrawable from a
versioned snapshot without reconstructing domain decisions.

#### Scenario: The operator changes focus

- **WHEN** the operator presses Tab or a navigation key
- **THEN** the focused panel SHALL change visibly without changing runtime authority

#### Scenario: The terminal is resized

- **WHEN** a Crossterm resize event arrives
- **THEN** Ratatui SHALL recompute the bounded layout and preserve the selected panel/state

#### Scenario: The operator invokes a Settings action

- **WHEN** the operator uses a bound action key
- **THEN** the TUI SHALL send a typed command to the SettingsPort and render the resulting staged, saved, locked, or rejected state

#### Scenario: Settings identities differ

- **WHEN** the editable candidate, saved snapshot, and runtime-applied snapshot are not identical
- **THEN** the TUI SHALL show selected versus runtime values and saved versus
  applied revision/fingerprint identities
- **AND** it SHALL label the full candidate `PENDING APPLY`, `IN SYNC`, or
  `PINNED / IN SYNC` without inferring authority from pair/depth alone
- **AND** settings whose downstream module is not built SHALL be labeled deferred

#### Scenario: Overview and Settings are rendered at normal width

- **WHEN** the operator opens Overview or Settings
- **THEN** Overview SHALL group session authority, market readiness, pipeline
  readiness, and the next safe operator action
- **AND** Settings SHALL group lifecycle identity, market input, operation
  profile, costs, and deferred policy without repeating one dense settings dump
- **AND** selected, saved, and runtime-applied values SHALL occupy stable,
  aligned columns
- **AND** each authority header SHALL start at the same terminal column as all
  values beneath it; property labels SHALL occupy a separate leading column
- **AND** data cells SHALL contain values only rather than repeating
  `selected`, `saved`, or `runtime` inside the cell

#### Scenario: Overview or Settings is rendered in a narrow terminal

- **WHEN** the available workspace is below the preferred width or height
- **THEN** the panel SHALL switch to a deterministic compact layout that keeps
  authority, state, and the next safe action visible without mixed columns

### Requirement: The TUI SHALL be tested independently of a real terminal

The console SHALL expose deterministic rendering/state logic testable with a
Ratatui `TestBackend`; terminal event handling SHALL be tested separately from
runtime/domain tests.

#### Scenario: A snapshot is rendered in a headless test

- **WHEN** a versioned Settings snapshot is passed to the console renderer using `TestBackend`
- **THEN** the expected panel labels, lock state, revision, and failure reason SHALL be present without opening a real terminal

### Requirement: The Market workspace SHALL display runtime-owned real-market evidence

The Market workspace SHALL render current trade, mark, mid, microprice, price
direction with an explicit reference interval, spread, depth imbalance,
realized-volatility context, and a bounded bid/ask ladder from one versioned
runtime snapshot. It SHALL NOT allocate screen space to an observed-price chart;
the order book SHALL be the primary market detail and runtime-calculated context
SHALL remain visibly adjacent. Bid and ask depth bars MAY be normalized to the
available terminal width, but all market values and health classifications
SHALL come from the runtime.

#### Scenario: A valid live public snapshot is rendered

- **WHEN** the runtime publishes a valid Binance public-data market snapshot
- **THEN** the Market workspace SHALL identify the source and reference period
- **AND** it SHALL render current prices, ordered ask/bid levels, cumulative quote depth, and context metrics
- **AND** it SHALL NOT label any visual movement as a prediction or entry signal

#### Scenario: The observed-price chart is retired

- **WHEN** the Market workspace renders at its preferred width
- **THEN** it SHALL give the primary detail region to the book and adjacent runtime context
- **AND** it SHALL NOT render an observed-price chart or fabricate unavailable downstream module values
- **AND** later Thesis, Opportunity, or Risk evidence SHALL enter only through versioned runtime snapshots

#### Scenario: The market snapshot is stale or contains a sequence gap

- **WHEN** the runtime marks the market snapshot stale, recovering, invalid, or unavailable
- **THEN** the Market workspace SHALL show that state, age, sequence, and reason distinctly
- **AND** any retained last-known price or depth SHALL be labeled as non-authoritative

### Requirement: Market rendering SHALL remain bounded and deterministic

The runtime SHALL bound and coalesce the visual price series and depth ladder.
The console SHALL clip or compact the depth ladder deterministically for the
current area and SHALL not retain or render an independent market history. The
existing bounded series remains a transport-compatible runtime field until a
separate versioned snapshot migration changes that contract.

Spread, microprice, imbalance, volatility, and validity SHALL be copied from a
reusable processed market observation. The operator projection SHALL run on a
secondary bounded worker, and snapshot socket reads SHALL use a published cache
without acquiring the canonical runtime lock.

#### Scenario: The console detaches and reattaches

- **WHEN** a console process closes and later attaches to the same runtime
- **THEN** it SHALL receive the current runtime-owned ladder and context rather than starting a conflicting local history

#### Scenario: The terminal is narrow

- **WHEN** the Market workspace is rendered below its preferred width
- **THEN** it SHALL use a deterministic compact layout without panicking, overlapping columns, or silently hiding market validity

#### Scenario: Selected depth differs from runtime-applied depth

- **WHEN** the operator stages a new depth before applying it, or the runtime is
  waiting for a fresh book after application
- **THEN** Settings SHALL show selected and runtime-applied pair/depth as
  distinct values with an applied or pending state
- **AND** Market SHALL identify the applied depth plus received and displayed
  row counts, preserving a balanced bid/ask viewport when all levels cannot fit

#### Scenario: The visual projection queue is full

- **WHEN** the operator worker cannot consume the latest processed observation
- **THEN** publication SHALL drop or coalesce the visual frame without blocking canonical processing
- **AND** the displayed reason SHALL expose the visual bypass drop count

### Requirement: The Market workspace SHALL expose evidence quality without becoming an indicator dashboard

The Market workspace SHALL expose the runtime-provided status of executed
flow, liquidity dynamics, derivatives pressure, and spot/perpetual confirmation
using aligned values, freshness, coverage, source limitation, and availability.
It SHALL NOT calculate those values, imply prediction, or display an unbounded
catalog of technical indicators.

#### Scenario: All initial evidence families are available

- **WHEN** the runtime publishes fresh versioned Market Evidence
- **THEN** the Market workspace SHALL distinguish flow, liquidity, derivatives,
  and cross-market evidence with their units, age, coverage, and source
- **AND** the primary order-book region SHALL remain identifiable rather than being replaced by decorative charts

#### Scenario: An evidence family is partial or unavailable

- **WHEN** open interest is late, forced-liquidation coverage is partial, spot
  confirmation is missing, or a source exceeds its join-skew budget
- **THEN** the workspace SHALL show the affected family as partial, stale, or unavailable with the runtime reason
- **AND** it SHALL NOT substitute zero, neutral, or a directional conclusion

### Requirement: The console SHALL present runtime-owned measurement semantics

The operator snapshot SHALL carry closed unit identifiers and canonical values.
The console MAY format microseconds as milliseconds/seconds and fractions as
percentages for readability, but SHALL use shared presentation helpers and
SHALL NOT infer, relabel, or convert domain units independently in individual
panels.

Settings comparison values, operation/context windows, signal life, and market
reference windows SHALL arrive in canonical microseconds. Human-readable
minutes/seconds are presentation-only and SHALL never be sent back as an
applied runtime snapshot without validation and normalization at the command
boundary.

#### Scenario: A typed metric is rendered

- **WHEN** Market Evidence supplies a value and unit identifier
- **THEN** normal and compact layouts SHALL render the stable human label for that unit
- **AND** aligned rows SHALL show unavailable values without manufacturing zero

#### Scenario: An unknown wire unit is received

- **WHEN** the snapshot decoder receives a unit code it does not support
- **THEN** decoding SHALL fail explicitly as an incompatible snapshot
- **AND** the console SHALL not guess a label from the metric name


### Requirement: Adaptive lifecycle uses the existing analytical channel

The service SHALL project optional SHADOW lifecycle telemetry within existing
ANALYSIS1 assessment metrics. The TUI SHALL only render those versioned facts and
send typed CLOSED Settings edits; it SHALL NOT train, infer or mutate domain state.

#### Scenario: Optional lifecycle and typed settings remain compatible
- **WHEN** Settings F11 or the Analysis learning page is opened
- **THEN** aligned selected/runtime values, content IDs, reasons, counts and clocks
  are rendered from the service response, with explicit SHADOW status
- **AND** missing optional fields remain readable, mixed Settings/clock identity
  is refused, and ordinary F10/Ctrl+P/session controls remain available
- **AND** an OPEN session refuses adaptive edits at the service boundary.
