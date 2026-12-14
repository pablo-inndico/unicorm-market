## Why

All implementation for this change is V2-only. V1 is a closed, read-only
reference: it may supply characterization inputs and reusable behavior, but no
V1 file may be changed. New code, tests, contracts, and adapters must be
created under `versions/v2/`.

The current workstation has accumulated tightly coupled runtime, economic, timing, and presentation behavior. This makes a live `NO_TRADE` result difficult to explain, allows weak or unavailable payoff inputs to dominate entry eligibility, and makes each correction increase the surface area of the next correction. The next iteration should rebuild the decision core in small, testable modules while preserving the proven market-data, risk, simulation, and audit capabilities.

## What Changes

- Extend the Roadmap6 plan with ALL five sequential book modules: distance
  profile, band imbalance, concentrations/gaps, sampled persistence and
  fixed-region depletion/recovery. Exact contracts/TDD/Settings and later
  prediction seams: versions/v2/contracts/order-book-analysis-plan.md. This
  supersedes their blanket deferral while preserving separate code/study gates,
  full shared Settings, source ownership and the six-input B0/B1/C1 experiment.

- Close the initial calculation inventory in layer-plan section 2A: six exact
  reused book/context/flow/liquidity predictors; new causal admission,
  descriptive agreement/conflict, B0/B1/C1 return estimates and q10/q50/q90,
  explanations and delayed proper scoring. The five new descriptive book
  families are separate; other candidates stay deferred;
  research completeness neither authorizes code nor establishes predictive skill.

- Define stable per-metric input interfaces for the upper analytical/decision
  boundary, indexed in versions/v2/contracts/analysis-metric-interfaces.md.
  Preserve one owner, native identity/version, units, clocks/windows, scope,
  quality/provenance and explicit absence per metric; no type-name-only aliasing
  or implicit provider-specific input. The existing native publications remain
  unchanged; actual new consumer code is still gated by operator approval.

- Future portability clarification2026-12-03: alternative markets/providers remain
  deferred until the current product boundary is validated and separately
  prioritized. Preserve versioned normalized interfaces between collection and
  analysis/decision consumers now; a later lower-layer adapter must conform
  without rewriting upper algorithms. No new connector or generic framework is
  part of this planning change. Software compatibility never substitutes for
  market-specific model validation.

- Roadmap6 planning revision2026-12-02 is research-first. Deliver a primary-source
  report and reviewable independent-layer/TDD proposal before the operator decides
  whether to implement. It does not authorize production code or a study campaign.
- Preserve the completed base at tagv1.0.0. Replace old6.0 runtime-replacement
  wording with a read-only seam/input audit. Add small analysis contracts and a
  replaceable implementation only after approval; no base crate depends on it.
  Reuse existing snapshots/formulas and the same full Settings Arc. Research and
  module/budget proposals live in versions/v2/research/roadmap-6-analysis-research.md
  and versions/v2/contracts/roadmap-6-analysis-plan.md.

- Establish a headless, event-driven runtime as the primary product surface; keep the existing desktop UI parked rather than making it a dependency.
- Reuse the Binance normalization, local order-book reconstruction, feature, market-state, risk, simulation, storage, replay, and diagnostic foundations where their contracts and tests are sound.
- Separate structural context, current online opportunity, execution cost/impact, continuous open-position Risk, scheduled entry Risk, final decision, and shadow execution.
- Replace a single weak fallback payoff with explicit online opportunity scenarios derived from current observable microstructure, with `unavailable` preserved when evidence cannot support a forecast.
- Make expected value, target, stop, timeout, fees, spread, slippage, and impact auditable without double counting or allowing intelligence to bypass Risk.
- Define one operational horizon and derive fast/slow context windows through a versioned policy; measure signal life, candidate coverage, and net value before enabling a strategy.
- Add a bounded institutional-market-evidence collection phase before
  intelligence. It captures executed aggressor flow, liquidity additions and
  withdrawals, mark/index/funding, sampled open interest, explicitly partial
  forced-liquidation evidence, and synchronized Binance spot/perpetual
  confirmation with point-in-time provenance.
- Reject an open-ended indicator catalog. Every collected or derived evidence
  family must have a hypothesis, source limitation, unit, expected horizon,
  quality metrics, version, and later incremental-value gate before
  Intelligence may consume it.
- Standardize all V2 internal quantitative boundaries before Intelligence:
  microseconds for time, basis points for relative moves/costs, explicit
  fraction/ratio semantics, quote-per-base prices, base quantities, quote
  amounts, and closed versioned unit identifiers in evidence and operator
  snapshots.
- Normalize editable Settings into those canonical units before constructing
  an immutable applied snapshot. Internal modules receive the same complete
  canonical snapshot and never convert operator seconds/milliseconds locally;
  only persistence migration, external adapters, and presentation may
  translate units at their declared boundaries.
- Preserve bounded non-blocking processing, explicit latency budgets, fail-closed entry safety, and live execution disabled by default.
- Add a read-only terminal operator surface inspired by `htop`/`lazydocker`;
  its Roadmap-5A Market workspace consumes a bounded runtime-owned price/book
  snapshot and contains no domain calculations or decision authority.
- Add institutional-style controls: pre-trade limits, error prevention, post-decision auditability, model/evidence status, kill-switch behavior, and adaptive execution assessment.
- Freeze V1 as a closed reference and implement all active work under V2 through tested, reversible ports.
- Make the roadmap itself executable: every phase names reused V1 modules, new V2 modules, tests, lag measurements, and an auditor exit decision.

## Capabilities

### New Capabilities

- `headless-runtime-orchestration`: deterministic event-to-decision
  orchestration, bounded institutional evidence collection, point-in-time
  datasets, and module boundaries for the rebuilt runtime.
- `online-opportunity-evaluation`: causal operational opportunity estimates
  conditioned only by admitted versioned evidence, fast/slow context, and
  explicit uncertainty.
- `institutional-risk-execution-controls`: independent risk vetoes, cost/impact accounting, execution eligibility, and protective controls.
- `operator-tui-observability`: a read-only terminal operator surface and
  snapshot contract for runtime and evidence-quality inspection.
- `v2-migration-governance`: versioned inventories, migration gates, TDD evidence, lag budgets, and auditor sign-off criteria.

### Modified Capabilities

- None. Existing capabilities remain the compatibility baseline; this change introduces a new composition boundary and migrates behavior into it incrementally.

## Impact

- Affected areas: `domain`, `realtime-runtime`, `market-data`, `market-features`, `market-state`, `intelligence`, `risk`, `execution`, `simulation`, storage adapters, replay, and operator diagnostics.
- The former Tauri interface is frozen V1 reference material; the V2 console
  is a read-only snapshot consumer. Market visualization may be delivered
  after the stable market/context contracts without authorizing later thesis,
  Risk, or execution behavior.
- Public Binance Futures and Binance Spot evidence collection is authorized;
  additional venues, proprietary feeds, social/news sentiment, on-chain
  signals, live order submission, and advanced ML remain deferred.
- The first implementation batch is Roadmaps 0–2: close V1, freeze foundation contracts, and complete the persistent Settings/session boundary before any market or Risk integration.
- The design follows institutional practice documented by SEC market-access controls, IOSCO AI/ML governance, and transaction-cost/market-impact research: independent pre-trade controls, real-time monitoring, kill-switches, audit trails, and explicit execution costs.
