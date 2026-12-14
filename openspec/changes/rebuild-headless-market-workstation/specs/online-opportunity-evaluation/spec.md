# Online Opportunity Evaluation Specification

## Purpose

Define a causal online estimate of actionable opportunity that is separate from structural thesis direction and does not use a fixed fallback target as if it were a forecast.

## ADDED Requirements

### Requirement: Roadmap6 SHALL require research and an implementation decision

The phase SHALL first deliver primary-source research, a finite candidate/input
inventory and a reviewable independent-layer/TDD plan. Papers SHALL retain their
actual market, forecast horizon and limitations; institutional commentary SHALL
not be represented as disclosure of a private profitable strategy. Project
acceptance proposals SHALL be distinguished from published empirical findings.
All code, model fitting and campaigns SHALL wait for explicit operator approval.

#### Scenario: Planning artifacts are complete
- **WHEN** the research report and revised planning artifacts exist
- **THEN** that status SHALL NOT authorize implementation, a campaign or a predictor
- **AND** the operator SHALL decide whether to implement named slices first

### Requirement: Analysis SHALL remain a replaceable consumer of the foundation

Analysis SHALL use independent versioned contracts and an interchangeable pure
implementation composed only by the outer runtime service. Base crates SHALL
NOT import the concrete analysis implementation. Roadmap6.0 SHALL audit existing
seams read-only rather than order runtime locking/queue/owner replacement.
Existing measurements SHALL be reused; full internal Settings Arc and canonical
units SHALL remain authoritative. TUI wire/visible rows SHALL NOT be its data API.

#### Scenario: A new analysis implementation is selected
- **WHEN** a compatible implementation is substituted or disabled at a safe boundary
- **THEN** acquisition, reconstruction, existing evidence and Settings ownership
  SHALL remain unchanged and previous operator readers SHALL remain compatible

#### Scenario: Exact event OFI has no suitable input
- **WHEN** only coalesced snapshots or a different quote-change formula are available
- **THEN** exact event OFI SHALL remain conditional/unavailable
- **AND** analysis SHALL NOT reconstruct a second book or silently reinterpret the formula

### Requirement: Every selected metric SHALL have an explicit semantic interface

Each selected input SHALL declare its native namespace/ID, formula and schema
version, canonical unit/domain, required source/scope/population, clock/window,
single owner, actual supplied input/publication identity, quality and missing/
failure behavior. The per-metric registry is
versions/v2/contracts/analysis-metric-interfaces.md. Existing native publications
SHALL remain unchanged until a separately approved compatible slice needs them;
the registry SHALL NOT be treated as an already implemented universal API.
Required and optional consumer/model inputs SHALL be explicit. Consumers SHALL
NOT upgrade quality, recompute published metrics or silently impute absent data.

#### Scenario: Related metrics use different units or populations
- **WHEN** a consumer declares observation OI-change Ratio but receives legacy
  OI-change bps, or a top-position series in place of global accounts
- **THEN** compatibility SHALL be rejected despite superficially similar names
- **AND** no local scale conversion or population substitution SHALL hide the mismatch

#### Scenario: A value is present without required authority
- **WHEN** an input is finite but its selected-source quality is stale, missing,
  warming or incompatible with the consumer's declared requirements
- **THEN** its dependent assessment SHALL remain explicitly ineligible/unavailable
- **AND** independent supported metrics SHALL remain usable without fabricated zeros

#### Scenario: A pair difference is offered as a rolling total
- **WHEN** a metric's promised clock/aggregation differs from its native latest-pair value
- **THEN** the contract SHALL reject the substitution or require a distinct
  reviewed definition/version, not silently rename the scalar

### Requirement: Lower-layer substitution SHALL preserve upper-layer contracts

Analysis and later decision consumers SHALL depend on versioned normalized
interfaces, not provider payloads or collector internals. Future alternative
market/provider work SHALL remain deferred until separately activated. Replacing
the lower implementation SHALL preserve semantic units, clocks, identity,
continuity, capability and failure contracts; breaking meanings require explicit
versioning/migration, not a same-name reinterpretation. A future adapter SHALL
pass common conformance and applicable upper-output compatibility checks before use.

#### Scenario: A future adapter supplies equivalent supported observations
- **WHEN** a separately authorized adapter satisfies the same normalized contract
- **THEN** existing upper algorithms SHALL consume it without provider-specific rewrites
- **AND** provenance SHALL identify the real provider and any model admission
  SHALL still be checked for that market/instrument/horizon

#### Scenario: A source does not have a crypto-specific capability
- **WHEN** a future instrument has no funding or RPI equivalent
- **THEN** capability metadata SHALL distinguish non-applicability from source failure
- **AND** independent supported analysis SHALL remain usable while a missing
  required input makes only its dependent assessment unavailable, never zero-filled

#### Scenario: A connector changes units without changing field names
- **WHEN** native values would alter a normalized field's promised meaning
- **THEN** compatibility SHALL be rejected until an explicit normalization or
  reviewed contract-version migration preserves the upper-layer assumptions

### Requirement: Five book-analysis modules SHALL have separate semantic contracts

Roadmap6 SHALL include distance profile, band imbalance, concentrations/interior
gaps, sampled absolute-price persistence and fixed-region depletion/recovery.
versions/v2/contracts/order-book-analysis-plan.md SHALL define their exact
formulas/units/coverage/numerics, theory hypotheses/limits, finite TDD cases,
Settings, dependency order and publication/predictor interfaces. They SHALL be
implemented one at a time after the input/Settings gate, with accepted compact
RED/GREEN and one affected ring before advancing. Their planned status SHALL
NOT imply current implementation, predictive admission or a source rewrite.

#### Scenario: Distance exceeds supported book coverage
- **WHEN** the deepest source-backed view does not certify a requested outer band
- **THEN** that band's depth SHALL be unavailable/partial rather than zero
- **AND** supported independent near bands SHALL remain usable, regardless of TUI L5/L20

#### Scenario: A fully observed band is empty on both sides
- **WHEN** both complete side-depth totals are zero
- **THEN** depth SHALL be measured zero but band imbalance SHALL be absent with
  an explicit empty-region reason, not a fabricated neutral Ratio

#### Scenario: Structure has insufficient interior observations
- **WHEN** a certified band has fewer than two occupied levels
- **THEN** interior gap SHALL be unavailable with its reason
- **AND** a single level's visible concentration SHALL NOT claim guaranteed support

#### Scenario: Concentration changes rank or sampling is interrupted
- **WHEN** a candidate moves in rank, changes price, or has unknown intervals
- **THEN** tracking SHALL use actual source/generation/side/absolute-price identity
- **AND** age SHALL NOT transfer to another price or bridge missing observations
- **AND** occupancy SHALL be labeled a sampling proxy, not continuous order survival

#### Scenario: Price moves while fixed-region quantities do not
- **WHEN** the reference midpoint moves but compared absolute price levels do not change
- **THEN** sampled additions/reductions SHALL NOT be manufactured by re-banding
- **AND** depletion/recovery SHALL retain frozen region/baseline and report
  first-observed recovery sampling bounds or censored/unknown outcomes

### Requirement: Book analysis SHALL remain independently reusable by prediction

The five modules SHALL publish once through an optional immutable versioned
BookAnalysisSnapshot. Later prediction SHALL select fields through a causal
feature contract with formula/region/window/units/quality, full Settings identity
and explicit required/optional inputs. Existing B0/B1/C1 SHALL retain six inputs.
Each later book-family study SHALL be preregistered sequentially against a frozen
comparator with a finite total trial/time/memory budget and fresh held-out data
for any outcome-selected candidate. Collected/descriptive metrics SHALL NOT
gain predictive authority merely by existing or agreeing.

#### Scenario: A book calculator passes its deterministic tests
- **WHEN** a formula and its bounded publication are technically accepted
- **THEN** its qualified descriptive outputs MAY be displayed/consumed
- **AND** adding it to an active predictor SHALL still require its named schema
  and separate horizon-specific incremental admission

#### Scenario: A later family comparison is rejected or inconclusive
- **WHEN** incremental predictive information is not demonstrated
- **THEN** the descriptive calculation SHALL remain independently usable
- **AND** the accepted predictor schema SHALL remain unchanged without zero
  imputation, automatic retrials or reused-holdout validation of a selected winner

### Requirement: Roadmap6 SHALL use one analytical publication channel

All Roadmap6 operator sections SHALL extend the versioned ANALYSIS1 envelope
on the existing runtime.sock. There SHALL NOT be one socket/request feed per
calculator. The complete Settings Arc and immutable typed in-process publication
port SHALL remain the predictor authority, independently of operator JSON.
The explicit protocol is versions/v2/contracts/analysis-channel.md.

#### Scenario: An older reader sees a later optional analytical section
- **WHEN** a compatible envelope includes an unknown optional section
- **THEN** the reader SHALL ignore that section and retain supported sections
- **AND** an incompatible protocol/unit version or mixed Settings identity SHALL reject the analytical response
- **AND** existing SNAPSHOT/settings/session/public-capture commands SHALL remain unchanged

#### Scenario: The analytical observer is blocked or calculation misses its deadline
- **WHEN** the cache is busy, an analytical output is late or memory exceeds its cap
- **THEN** the canonical runtime and supervision SHALL continue without waiting
- **AND** bounded reads SHALL report an explicit unavailable/failure reason
- **AND** a late revision SHALL NOT later revive as a duplicate
- **AND** resource rejection SHALL release its owner before handling a simultaneous deadline

#### Scenario: A future predictor selects book fields
- **WHEN** a named feature schema requests current compatible book readings
- **THEN** selection SHALL retain the SAME cached Arc and exact native unit/region/window
- **AND** required absent or unready inputs SHALL reject admission while optional slots preserve missing reasons
- **AND** the selection SHALL NOT imply statistical/model/Risk admission

### Requirement: Native baseline selection SHALL preserve source-local admission

The6.1.1–6.1.3 contract SHALL reuse the exact six native readings and the existing
book selector. Actual source-specific generation/pair metadata absent from legacy
snapshots SHALL remain MissingProvenance until supplied by an owner-bound outer
read. Models SHALL retain exact Settings/input/model/admission identities.

#### Scenario: C1 evidence is missing but B1 context remains valid
- **WHEN** only a C1-required family fails quality, provenance or freshness
- **THEN** its slot SHALL retain a specific absent reason and B1 inputs SHALL remain usable
- **AND** the consumer SHALL NOT select a fallback model automatically

#### Scenario: Individually valid joins exceed combined skew
- **WHEN** the earliest and latest model-required source receipts exceed the configured skew
- **THEN** the model vector SHALL be rejected even if each pair with context passed

#### Scenario: A result attempts to substitute a compatible input vector
- **WHEN** a result attaches another vector with matching values or Settings
- **THEN** validation against the original estimator request SHALL reject the different Arc
- **AND** an estimate-bearing Advisory state SHALL still require matching accepted admission

### Requirement: Prepared baselines SHALL preserve exact artifact and origin identity

B0/B1/C1 SHALL implement the existing EstimatorPort with the SAME complete
Settings Arc and original input Arc. Parameters/calibration SHALL be immutable,
finite, versioned and causally earlier than the input origin. Quantile offsets
SHALL be prepared once using ordered ceil ranks, without online fit or sorting.
A model version SHALL bind the content/fit/calibration/validity identity.

#### Scenario: A model is executed later against an earlier input
- **WHEN** its fit, calibration, admission or validity starts after the input origin
- **THEN** it SHALL reject retroactive use even if the later execution clock would pass

#### Scenario: Artifact loading is blocked or a finished result is not consumed
- **WHEN** optional I/O blocks, times out, is cancelled or waits for its consumer
- **THEN** one bounded worker/result reservation SHALL remain enforced without canonical waiting
- **AND** replacement workers or unbounded completed results SHALL NOT accumulate
- **AND** public decoding SHALL reserve peak bytes before parsing within the same analysis cap

#### Scenario: An artifact attempts to supply its own predictive admission
- **WHEN** a file includes an admission claim or fails the trusted content/scope pin
- **THEN** loading SHALL reject it without numeric prediction or automatic fallback
- **AND** only a matching trusted accepted report MAY authorize a numerical result

### Requirement: The first predictive experiment SHALL have a closed calculation inventory

Layer-plan section 2A SHALL define the first predictive experiment. B1 SHALL reuse fast spread,
latest depth imbalance and fast/slow realized-volatility proxies. The sole C1
challenger SHALL add existing executed buy/sell imbalance and latest-pair quote
liquidity change. Native owner/unit/window/quality semantics SHALL be preserved.
New calculations SHALL be causal admission, descriptive sign agreement/conflict,
regularized linear return center with separate earlier residual calibration,
q10/q50/q90 for the operation horizon, explanations and delayed proper scoring.
Nominal interval coverage SHALL NOT be described as a per-case chance of profit.
No other collected source, derivative or research candidate SHALL silently enter
this first predictor schema. Broader structural thesis/regime models remain future
scope; initial descriptive output SHALL NOT claim their implementation.

#### Scenario: A published source is outside the initial model schema
- **WHEN** funding, OI, RPI, ratios, basis or liquidation data are available
- **THEN** collection/display SHALL continue under existing contracts
- **AND** those sources SHALL NOT become initial predictive inputs or directional votes

#### Scenario: A challenger input is unavailable
- **WHEN** required executed-flow or liquidity input fails its declared quality gate
- **THEN** C1 SHALL remain unavailable without zero-filling or changing its schema
- **AND** independently usable B1 diagnostics MAY remain, without an unregistered
  production-model switch

#### Scenario: Only an endpoint return distribution is estimated
- **WHEN** the admitted model publishes q10/q50/q90 for H
- **THEN** the result SHALL describe the terminal return and its calibration scope
- **AND** target/stop first-passage chances, net profit and order decisions SHALL
  remain outside the calculation

### Requirement: Technical acceptance SHALL be separate from predictive admission

Technical TDD SHALL prove causal semantics, bounded execution and failure isolation.
Predictive admission SHALL separately compare preregistered B0/B1/C1 candidates,
fit/calibration cutoffs, later chronological evaluation, overlapping-label purge,
dependence-aware scores, calibration/width and matched-origin ablation. The initial
numeric proposals and budgets are specified in
versions/v2/contracts/roadmap-6-analysis-plan.md and its research report; they are
review proposals, not results already achieved. Data insufficiency SHALL end a
bounded evaluation INCONCLUSIVE, without tuning or recapture until it passes.

#### Scenario: Semantic tests pass but later-outcome evidence is insufficient
- **WHEN** the implementation passes tests without meeting its horizon-specific study gate
- **THEN** descriptions MAY remain advisory but predictive ranges/confidence SHALL
  remain unavailable and no active strategy authority SHALL follow

#### Scenario: A terminal-return interval exists
- **WHEN** an admitted estimator predicts the return at the operational horizon
- **THEN** the interval SHALL NOT be presented as target-before-stop probability
  or timeout payoff without separately justified path/first-passage evidence

### Requirement: Opportunity SHALL be computed from current causal evidence

The active predictive opportunity assessment SHALL use only evidence families that have passed
the prior institutional-evidence admission gate. Eligible inputs MAY include
the current order book, executed aggressor flow, liquidity dynamics,
derivatives pressure, synchronized spot/perpetual confirmation, volatility,
market state, configured operation profile, and fast/slow context, each with
explicit freshness, point-in-time availability, coverage, version, and source
limitations.

#### Scenario: Current microstructure is aligned

- **WHEN** an admitted horizon-specific estimator and usable book/flow/liquidity
  evidence support a ready profile
- **THEN** the assessment SHALL publish a directional scenario range, confidence, evidence families, and expiry
- **AND** agreement alone SHALL NOT be interpreted as a calibrated probability

#### Scenario: Evidence families disagree

- **WHEN** current evidence is materially conflicting or stale
- **THEN** the assessment SHALL preserve disagreement and reduce confidence or mark the opportunity unavailable

#### Scenario: A collected feature has not shown incremental information

- **WHEN** a collected evidence family has not passed point-in-time temporal
  validation and ablation against the simpler baseline
- **THEN** Opportunity SHALL NOT consume it as active predictive evidence
- **AND** the family SHALL remain collected-only or rejected with its validation status recorded
- **AND** approved non-authoritative research MAY examine that family without
  changing its admission or strategy-activation status

### Requirement: Opportunity SHALL distinguish estimate authority

Every target, stop, timeout, and expected-move value SHALL identify whether it is exact, online-estimated, advisory, fallback, or unavailable.

#### Scenario: No horizon-consistent estimate exists

- **WHEN** the runtime cannot justify a target distribution for the selected profile
- **THEN** it SHALL not substitute a constant micro-target; it SHALL emit unavailable and block new entry

### Requirement: Opportunity SHALL separate operation authority from context scales

The runtime SHALL evaluate one `OperationProfile` as the only source of target,
stop, timeout, and holding authority. It MAY consume `FastContext` and
`SlowContext` observations for timing, deterioration, volatility, liquidity,
and structural regime, but those contexts SHALL NOT create competing entry
profiles or payoff barriers.

#### Scenario: Slow context is supportive and fast context deteriorates

- **WHEN** the slow context remains supportive but the fast context detects
  adverse pressure, spread expansion, or liquidity withdrawal
- **THEN** the system SHALL retain the context evidence, delay or reject entry,
  and expose the fast-context reason without rewriting the operation barriers

### Requirement: Context windows SHALL be derived from the operation horizon

The runtime SHALL accept one operator-selected operation horizon and derive the
fast and slow context windows through a versioned `ContextWindowPolicy`. The
policy identity, derived windows, aggregation basis, warm-up, and expiry SHALL
be visible in runtime snapshots. Fast and slow windows SHALL NOT be separate
operator-editable horizons.

#### Scenario: The operator changes the operation horizon

- **WHEN** a new closed-session Settings snapshot selects a different operation
  horizon
- **THEN** the runtime SHALL rebuild the derived context configuration from the
  policy, publish the new identity and windows, and discard stale context state
  that belongs to the previous configuration

#### Scenario: No policy-derived context is ready

- **WHEN** the selected operation horizon has insufficient warm-up, coverage,
  or policy-supported aggregation evidence
- **THEN** the context SHALL be marked unavailable and the operation SHALL not
  manufacture a target, stop, timeout, or entry authority

### Requirement: Opportunity SHALL distinguish window semantics

The runtime SHALL represent `lookback window`, `forecast horizon`, `holding
limit`, and `decision cadence` as distinct values with explicit provenance.
It SHALL NOT infer a target or timeout solely from a lookback window.

#### Scenario: A fixed clock window has weak evidence

- **WHEN** replay evidence shows that signal life or candidate coverage does not
  support the configured operational horizon
- **THEN** the opportunity SHALL remain unavailable or inactive and expose the
  coverage reason rather than loosening costs or inventing a target

### Requirement: Strategy activation SHALL depend on observed net candidates

The runtime SHALL expose the distribution of candidates, targets, stops,
timeouts, costs, expected utility, signal-life evidence, and coverage for the
operation profile and context states. It SHALL not enable a strategy unless
enough operation candidates exceed its configured net-value and safety
requirements.

#### Scenario: A profile produces only sub-cost opportunities

- **WHEN** all current candidates are below fees, spread, slippage, impact, and safety margin
- **THEN** the strategy SHALL remain inactive with an explicit coverage reason rather than loosening costs automatically

### Requirement: Descriptive thesis SHALL preserve independent evidence and current authority

The descriptive thesis SHALL use only the closed section 2A book/flow sign pair
for agreement or conflict. Measured zero SHALL differ from absent/rejected data.
Spread, liquidity pair change and fast/slow volatility SHALL remain native context,
not additional directional votes or a structural classifier. Output SHALL be
versioned, retain the original input and complete applied Settings Arcs, expose
per-input reasons/expiry and have at most ADVISORY authority without probability.

#### Scenario: One joint member is unavailable while independent context qualifies
- **WHEN** book or executed flow fails its native admission or is superseded
- **THEN** joint agreement SHALL be unavailable, never zero-filled
- **AND** independently valid members/context SHALL remain visible with their meanings

#### Scenario: A source advances between captured input and current assessment
- **WHEN** supplied input has an older owner watermark than current authority
- **THEN** construction and reuse SHALL apply the SAME qualification
- **AND** the affected slot SHALL be OutOfOrder without a value or directional sign
- **AND** a newly constructed partial snapshot SHALL validate against that same context

#### Scenario: A previously published thesis loses authority
- **WHEN** original request identity, applied Settings, horizon, source validity,
  generation, watermark, native scope or expiry no longer matches
- **THEN** reuse SHALL reject the old result with an explicit reason/affected metric
- **AND** invalidation SHALL NOT mutate old slow context, restart sources or issue orders

### Requirement: Horizon opportunity SHALL preserve estimate scope and numeric-free failure

A checked opportunity contract SHALL distinguish elapsed operation H from
NextTick and other horizon scopes, retain the exact original request/result and
complete applied Settings Arcs, and preserve finite ordered q10/q50/q90 with
native units, nominal uncertainty, causal endpoint and original expiry. Only a
matching accepted Available estimate MAY supply a numerical payload. The
contract SHALL NOT itself connect or select an estimator, admit a study, produce
an order, or infer profit/target-before-stop probability from a terminal interval.

#### Scenario: A result answers a different horizon question
- **WHEN** the supplied horizon is NextTick or does not equal the Settings/model H
- **THEN** the contract SHALL be Unavailable with WrongHorizon
- **AND** no numeric range, relabeling or fallback target SHALL be supplied

#### Scenario: A candidate is missing, unadmitted or invalid
- **WHEN** the result fails admission, scope, units, ordered finite ranges, identity,
  causality, source validity/freshness or the shared remaining budget
- **THEN** construction SHALL produce a named numeric-free Unavailable result
- **AND** that result SHALL NOT retain the rejected model result or market-history lease
- **AND** if even the small failure result cannot fit, the read SHALL return Capacity

#### Scenario: Delayed assembly or reuse occurs
- **WHEN** an accepted result is assembled later or a cached contract is reused
- **THEN** endpoint SHALL remain original input origin + H and expiry SHALL NOT renew
- **AND** construction/reuse SHALL apply the SAME actual current-owner checks
- **AND** later fit/calibration/admission SHALL NOT be applied to an earlier origin

#### Scenario: A valid interval contains zero or negative returns
- **WHEN** ordered finite admitted quantiles are equal or negative
- **THEN** they SHALL remain actual available estimates, distinct from absence
- **AND** availability SHALL NOT imply favorable economics, Risk approval or execution

### Requirement: Explanation SHALL preserve original evidence without calculating confidence

The explanation SHALL map already qualified thesis/opportunity references to
stable supporting/conflicting/context/missing codes and English text. It SHALL
retain the exact original input/model/complete Settings identity and native
values/units/windows/regions/source clocks. Model-input membership SHALL NOT be
causal attribution, and agreement SHALL NOT become a probability or decision.

#### Scenario: Thesis conflicts while a range is unavailable
- **WHEN** valid book/flow evidence conflicts and predictive admission is absent
- **THEN** the explanation SHALL preserve BOTH the conflict and the unavailable reason
- **AND** no fabricated model identity, neutral value or confidence SHALL replace them

#### Scenario: A retained section loses current authority
- **WHEN** required source, Settings, input identity, scope or time no longer qualifies
- **THEN** cached reuse SHALL reject that authority and fresh explanation SHALL name it
- **AND** independently qualified sections SHALL remain visible without recalculating upstream metrics
- **AND** explanation assessment SHALL NOT precede its input or retained section assessments

#### Scenario: Explanation is projected to the optional operator representation
- **WHEN** schema-compatible explanation is encoded and decoded within fixed bounds
- **THEN** contradiction, absence, exact values/closed units and model/source/scope references SHALL survive
- **AND** supplied joint agreement SHALL match directional row relations
- **AND** an Available forecast SHALL NOT carry unavailable required model inputs
- **AND** the external DTO SHALL NOT reconstruct internal Settings or analytical authority


### Requirement: Bounded shadow adaptation with delayed outcomes

The system SHALL optionally train one frozen rolling-ridge candidate in a
separate consumer of the existing analysis cache, sharing the complete immutable
Settings snapshot. It SHALL retain at most4096 compact rows and enforce the16MiB
whole learner bound. Earlier128fit labels SHALL be purged against128strictly later
calibration origins; inference/calibration SHALL share ordered native arithmetic.
Required lineage SHALL be exactly current; labels SHALL mature only from endpoints
observed by their deadline. Late predictions SHALL NOT be backdated. Literature
and project-specific parameters SHALL be distinguished in theory/adaptive-models.md.

#### Scenario: Candidate waits for genuine subsequent comparison
- **WHEN** a candidate is sealed and another30min tick becomes due
- **THEN** it remains frozen until common future nonoverlapping outcomes complete
- **AND** ticks coalesce without replacing the candidate or blocking online work
- **AND** missing/generation-invalid intervals do not become fabricated labels.

#### Scenario: Whole snapshot publication preserves current authority
- **WHEN** future paired screening passes and original parent/Settings are current
- **THEN** publication atomically replaces the complete SHADOW active snapshot
- **AND** each existing evaluation retains its exact original model/vector
- **AND** stale completion and excessive outer/inner model leases cannot publish
- **AND** screening never creates statistical admission or trading authority.

#### Scenario: Real predictive admission is still absent
- **WHEN** only synthetic technical lifecycle proofs have passed
- **THEN** opportunity remains unavailable with no admitted numerical forecast
- **AND** original6.2.2 and dependent Risk/execution gates remain open.


### Requirement: A short real pilot SHALL distinguish operational and predictive evidence

A selected15min real pilot SHALL freeze its time/memory/sample/disk and Settings
identity limits before capture. It SHALL observe the existing service through
bounded typed operator telemetry without introducing source/domain logic or
using UI wire as predictor input. It SHALL stop once and preserve actual results.

#### Scenario: Real operational observations exist but predictive outcomes do not
- **WHEN** a bounded pilot receives real public market data while context is warming
- **THEN** it SHALL report actual source, identity, lag, memory and readiness facts
- **AND** predictive scores, confidence intervals and admission SHALL remain absent
- **AND**6.2.2 SHALL stay open with an explicit INCONCLUSIVE predictive result.

#### Scenario: External access or resource limits prevent the pilot
- **WHEN** source access, Settings identity, time, process, memory or disk limits fail
- **THEN** the attempt SHALL stop with the actual classified reason and owned cleanup
- **AND** it SHALL NOT rerun prior algorithm tests, backdate data or extend until PASS.


### Requirement: Causal real procedure admission
The system SHALL evaluate the registered adaptive procedure against a fixed B1
reference with truthful native origins, separately identified scheduled slots,
future endpoints and immutable original forecasts. It SHALL preserve the SAME
full Settings and original500-outcome/count/numeric acceptance requirements.

#### Scenario: Real acquisition through a finite live-clock protocol
- **WHEN** the operator requests the real6.2.2 attempt
- **THEN** the system applies the fixed4h bootstrap,60s seal gap and three36h test
  blocks in contracts/manifests/live-procedure-study.md, with a112h absolute cap
- **AND** unavailable bootstrap, interrupted ownership or unsupported evidence
  ends explicitly rather than restarting or extending until scores pass

#### Scenario: Procedure authority differs from static model authority
- **WHEN** a completed real report admits the exact adaptive procedure
- **THEN** only matching policy/Settings/schema/horizon instances can use that
  authority through the existing Opportunity boundary
- **AND** a later model fit is identified as a procedure instance, not falsely
  represented as an individually held-out static model
- **AND** absent, rejected, inconclusive or foreign authority stays unavailable

### Requirement: Corrected sampled procedure validation

A corrected sampled Context population SHALL use its own frozen protocol and
private report-derived admission. It SHALL NOT inherit legacy model approval.
The full applied Settings snapshot and original numerical acceptance criteria
SHALL remain unchanged. Exact scope: versions/v2/contracts/manifests/
sampled-procedure-study.md.

#### Scenario: Endpoint identity and scheduled origin differ

- **WHEN** a genuine native publication is first observed just before its scheduled origin
- **THEN** the study SHALL observe that endpoint publication once and MAY freeze a new actual-clock origin from the same still-fresh exact reference inside the original lateness allowance
- **AND** registering that origin SHALL NOT renew any pending endpoint observation or backfill an expired outcome.

#### Scenario: A finite v2 real attempt cannot meet dependence support

- **WHEN** a v2 common mature pair irreversibly closes a matched run shorter than ten through an intended-slot gap, block or any of the three source epochs
- **THEN** the attempt SHALL terminate INCONCLUSIVE without dropping that fragment, selecting a replacement cohort or waiting for the remaining campaign limit
- **AND** an open short run alone SHALL NOT trigger early refusal.

### Requirement: Reconstruction-aware v3 dependence inference

V3 SHALL retain actual per-observation native epochs and validity, while deriving
uncertainty from original calendar times through the distinct protocol in
versions/v2/contracts/manifests/calendar-procedure-study-v3.md. Legacy protocols
and their private report identities SHALL remain unchanged.

#### Scenario: A valid future case follows genuine book reconstruction

- **WHEN** the next origin and its outcome independently pass the original native and causal guards
- **THEN** a different raw flow/liquidity generation SHALL NOT alone force a v3 statistical stop
- **AND** the evaluator SHALL retain the real epochs and elapsed calendar distance, without bridging invalid native predecessor pairs or reviving excluded outcomes.

#### Scenario: Dependence support contains gaps or stratum boundaries

- **WHEN** v3 computes paired uncertainty
- **THEN** one Gaussian multiplier field SHALL preserve actual distances across all strata and missing slots
- **AND** mandatory preregistered10/20 bandwidths SHALL both support a positive95% lower improvement bound alongside the original500 and performance gates
- **AND** missingness/selection assumptions, support diagnostics and numerical failure SHALL remain explicit; no IID fallback or favorable-bandwidth search is permitted.

#### Scenario: Only protocol engineering is authorized

- **WHEN** the v3 implementation and new bounded proofs are complete
- **THEN** no source connection, trial, approved-test replay or empirical admission SHALL follow automatically
- **AND**6.2.2 SHALL remain open until separately authorized fresh evidence and actual current handoff pass.

#### Scenario: Startup and resource authority remain bounded

- **WHEN** the explicitly selected sampled protocol starts
- **THEN** its first valid actual native reference SHALL anchor T within the original30s startup limit, without waiting for C1 eligibility or backdating clocks
- **AND** absent bootstrap support SHALL stop before4h; total protocol time SHALL NOT exceed112h, research requested memory16MiB, service/supervisor sampled RSS512/64MiB and compact/source disk16+4MiB
- **AND** raw recording, automatic restart and downstream trading authority SHALL remain disabled.

### Requirement: Nonwaiting native reference acceptance

The optional sampled study SHALL distinguish unread current authority from
confirmed source loss, while keeping Settings and real-loss guards mandatory.

#### Scenario: Native publication waits without a source loss

- **WHEN** preparation is deferred while persistent loss and overflow watermarks remain current
- **THEN** native metadata SHALL be unavailable without clearing raw source lineage or advancing its generation
- **AND** resumption SHALL retain original source clocks and the exact full Settings Arc.

#### Scenario: A real native reconstruction remains pending

- **WHEN** the same loss boundary is processed repeatedly before acknowledgement
- **THEN** raw lineages SHALL remain cleared without repeated generation advances for that boundary
- **AND** a distinct loss or later actual calculator-reset receipt SHALL still revoke lineage even after loss acknowledgement
- **AND** genuine raw-book generations and the existing statistical dependence gate SHALL remain unchanged.

#### Scenario: Current state is busy

- **WHEN** a current-authority read returns WouldBlock
- **THEN** the observer SHALL defer without advancing labels, refreshing a price or moving a receive floor
- **AND** after contention, current full Settings, canonical validity and persistent producer loss SHALL be rechecked before any maturation-capable advancement.

#### Scenario: An invalid cached publication repeats

- **WHEN** the same immutable invalid or absent Context is observed repeatedly
- **THEN** it SHALL remain inadmissible without creating repeated new receive-floor boundaries
- **AND** each genuinely new invalid publication or producer loss SHALL still revoke endpoint candidates before advancement.

#### Scenario: Acceptance remains diagnosable and bounded

- **WHEN** the optional study reports status or a terminal acceptance failure
- **THEN** bounded rejection counters SHALL distinguish observer contention, invalid publication, producer revocation, capture instability and accepted references through the existing sink
- **AND** only successful new-reference acceptance SHALL update the30s acceptance watchdog; source clocks and all statistical/resource limits SHALL remain unchanged.
