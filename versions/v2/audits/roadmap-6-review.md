# Roadmap 6.6 — independent phase review

Started2026-12-03; closed2026-12-04. **6.6 CLOSED; whole Phase6 OPEN.** Scope:
[frozen review manifest and regression-first amendments](../contracts/manifests/roadmap-6-review.md).
The read-only review found two P2 defects. Four narrowly scoped production files
and one new regression target resolve them; no new market cohort or approved
native test body is executed. Pauli independently confirms no actionable residual
finding in the scoped fixes. [Compact source-bound receipts](evidence/roadmap-6-review-2026-12-03/proofs.json)
seal the assessment; no predictive activation follows.

## Decision boundaries

The implemented descriptive layer is distinct from predictive activation. The
real [available-cohort attempt](../research/study-b0-b1-c1-2026-12-03.json) is
INCONCLUSIVE: zero eligible real rows supplied, no real fit/comparison, no scores
or confidence intervals. The bounded inventory was not exhaustive; this is not
a claim that no data exists anywhere. Task6.2.2 remains unimplemented and gated
by authentic statistical evidence and trusted model admission. Whole Phase6
remains OPEN. Neither this review nor technical tests authorize Risk7 or orders.

```mermaid
flowchart LR
  N[Existing native owners / full Settings Arc] --> A[One optional analysis worker]
  A --> C[Current cache / descriptive thesis / reasons]
  C --> U[Existing ANALYSIS1 / snapshot-only TUI]
  C -. available read-only contracts .-> H[Future Economics / Risk consumers]
  N -. pure compact research consumer .-> S[Implemented temporal study]
  S -. real evidence missing .-> G[6.2.2 admission gate / OPEN]
```

Solid arrows describe the attached service path. Dashed arrows describe available
consumer contracts and the unresolved gate, not running research/Risk workers.

## Research, inputs and approved slices

| Slice | Actual boundary and accepted evidence | Limit retained |
| --- | --- | --- |
| 6.0/6.0a/6.0b | [Research](../research/roadmap-6-analysis-research.md), [layer plan](../contracts/roadmap-6-analysis-plan.md), [metric inventory](../contracts/analysis-metric-interfaces.md) and approved narrow manifests | Primary papers/public institutional publications motivate hypotheses; they do not prove BTCUSDT edge or an optimal feature set |
| 6.B0–6.B5 | [Book kernels](roadmap-6-book-kernel.md): distance profile, band imbalance, aggregate concentration/interior spacing, sampled same-price persistence, fixed-region depletion/recovery | Full native depth up to L1000; coverage and sample limitations remain explicit. No individual order intent, exact queue persistence or event-exact OFI |
| 6.B6–6.B7 | [Book attachment](roadmap-6-book-attachment.md): existing optional worker/cache/ANALYSIS1, five descriptive pages and typed predictor selection | Selection is a contract, not predictive admission; default OFF and display depth does not truncate analytical depth |
| 6.1.1–6.1.3 | [Native selection](baseline-input-selection.md): exact version/unit/scope/clocks/owner authority and original full Settings/input identity | Six initial slots only: spread, depth imbalance, fast/slow volatility proxies, executed imbalance, latest-pair quote liquidity change; no missing-to-zero or event-OFI relabeling |
| 6.1.4–6.1.5 | [Baselines/artifacts](baseline-estimators.md), [thesis](descriptive-thesis.md): immutable B0/B1/C1 estimator contracts, bounded loader, descriptive support/conflict/invalidation | Online inference has no fit/I/O; agreement is not profit probability. Model implementation is not an installed admitted model |
| 6.2.1/6.3.1 | [H opportunity contract](horizon-opportunity.md), [explanation](analysis-explanation.md): original input/model/Settings and expiry, unavailable without numbers | Elapsed operational H is distinct from next tick and fast/slow lookbacks. Terminal q10/q50/q90 are not target-before-stop odds |
| 6.3.2–6.3.3 | [Composition](analysis-composition.md), [TUI](analysis-tui-attachment.md): actual native owner lineage, same worker/cache, one optional assessment on existing ANALYSIS1 | Production uses compose_unadmitted: descriptive thesis/explanation and NOT_ADMITTED range. Late/mixed/revoked results are suppressed; no second connection |
| 6.4.1–6.4.2 | [Payoff](payoff-authority.md), [handoff](analysis-handoff.md): checked hypothetical intent and immutable future Economics/Risk port | Contract-only consumer boundary; no active cost/Risk engine. Path/payoff/cost gates remain unavailable; entry permission cannot be expressed |
| 6.5.1/6.0c/6.5.2 | [Forward evaluation](forward-evaluation.md), [study](statistical-study.md): causal frozen origins, bounded chronological fit/calibration/test, scores/ablation/uncertainty | Pure research consumer, no native/deep history retention or automatic runtime campaign. Synthetic correctness is not real predictive evidence |
| 6.5.3/6.6 | [Qualification](analysis-qualification.md), followed by this phase review's six new regressions for generation and exact final-commit contention | Technical acceptance only; changed branches get fresh proofs, while old raw measurements retain their original host/cohort/source scope |

The initial feature set reuses existing native formulas. Fast/slow volatility is
context, not a fitted HAR-RV forecast or directional signal. Quote liquidity
change is a latest-pair scalar, not event-exact OFI/MLOFI or a rolling sum.
The five extra book families remain descriptive and outside the six-slot first
benchmark; collected derivatives, ratios, RPI and liquidation observations do
not silently become alpha inputs. Research protocol/thresholds are project
choices, not numbers established by the cited institutions.

## Independent findings and narrow fixes

| Finding | Resolution / new proof |
| --- | --- |
| P2 liquidity lineage rejects lower new-generation sequences | Qualify the native point, then reset the existing generation state before same-generation ordering. Qualified old100→new1/2 recovers without mixed predecessor; same-generation duplicate/reversal preserves accepted identity |
| Same ordering defect in the existing native liquidity calculator, exposed by the new integration RED | Add only a cold epoch reset of previous/latest/window/loss state before the unchanged formula/order. Actual native owner/reader recovers from old99/100 to new1/2/3; first new sample has no invented difference, window starts in the new generation |
| P2 final try_lock contention loses terminal failure/marker cleanup | Extend the existing single suppression key with status/reason, charging its fixed ownership inside8MiB. The next exact-key attempt publishes failure without work, new latency samples or repeated rejection counts; current Settings/source/fence/enabled/age are rechecked outside the cache guard |
| Recovery must preserve independent payload authority | Lost drafts are not retained or relabeled; unavailable book payload is cleared. A normally committed independent book survives an unchanged failed-job retry. A dropped success expires its Weak lease, then requires fresh computation/current validation. Foreign Settings or disabled authority clears payload/identity |
| Stale current-status text | Reconcile plan/metric-inventory/roadmap/tasks/design/README/continuation without changing definitions, frozen research/protocol or historical receipts |

Six distinct NEW cases pass (0.11s native;724205us including the existing10s
owned-process-group guard). Two initial findings were reproduced; the first
native-generation fixture assumed an unready initial sample was qualified and
was corrected, not treated as sole defect evidence. The corrected direct
metadata test reproduced RED against the exact old lineage SHA. The actual
native integration stayed RED after the metadata fix, identifying the additive
kernel reset. A new preservation RED caught and corrected unconditional clearing
of an independently committed book during terminal replay. Final6GREEN includes
the affected authority/retirement ring; no previous accepted case is rerun.

The native calculator change is one additive reset block; removing it restores
the HEAD source byte-for-byte. No old formula body, Settings, interface, provider,
dependency, connection, queue or active-worker count changes. The extended
suppression state contains fixed metadata only, not a queued result/deep lease.

## Ownership, performance and TDD

Current production uses analysis-contracts and market-analysis above the existing
native owners. Those packages do not depend on Binance, SQLite, Ratatui or an
execution adapter. NativeReader reads actual versioned owner metadata with
try_read and the SAME full Settings Arc; CompositionLane checks current authority
and commits through try_lock. No calculation, consumer or TUI reply is awaited
by acquisition. The existing optional worker is separate from the canonical
path. A deadline rejects late work; it is not preemptive cancellation of arbitrary
code and is not a universal scheduling guarantee.

The TUI projects cached output, units, reasons, revision/hash and telemetry from
the existing response; it owns no market calculation. Settings/F10 and the
runtime-owned Apply/session/Ctrl+P controls remain intact. Accepted 80/160-column
fixture frames and stale/identity proofs establish the tested presentation,
not a new live Binance/usability session during this review.

Accepted per-slice RED/GREEN, regression corrections and independent challenges
are reused by source identity and specific replacement coverage. Hash equality
does not transfer arbitrary assertions from superseded source. The latest
qualification ledger reconciles older cache/main/attachment changes against
the later6.3.3 proofs; baseline input extensions are covered by6.1.4 and6.3.2.
No previously accepted native test body or performance cohort is repeated.
The two concrete findings justified only the new regression target and narrow
affected ring. Initial review verified200 current code/fixture hashes,14receipt
records and20qualification child receipts. After the four fixes, the final
receipt separately binds changed sources/new tests; initial source equality is
historical evidence, not a claim that changed branches still match old hashes.
197of those200 sources remain unchanged; the final manifest binds202 current
sources including the four revised production paths and the one new test file.
Strict scoped Clippy, format, all five changed Rust files<300 lines, V2
unit/architecture/nonwait/stable-kernel/V1 checks and local links pass. The
generic runtime skill scripts target frozen V1 and were not executed.

The authorized read-only auditor independently inspected research/input authority,
native lineage, composition/cache/attachment, model/handoff guards and TUI joins,
then reviewed the four fixes and six regressions. No auditor edits or test runs.
Final decision: no actionable residual within that scope;6.6 may close after
quality/evidence reconciliation. The original real-study insufficiency remains.
Strict OpenSpec/whitespace and owned-artifact cleanup are recorded in the final
receipts. Overall191/226 tasks; Phase6 is47/48, with only6.2.2 unchecked.

Retained measurements, not fresh execution or qualification of the revised
generation/completion branches:

| Evidence | Observed scope | What it does not establish |
| --- | --- | --- |
| Initial deep-book proof | L1000,1400 calls, p95=603us/p99=651us/max691us; original ledger991824B | Fresh final full-pipeline L1000/live timing |
| Current join qualification | 128 synthetic L2 turns, native advancement + whole worker p95=114us/p99=129us/max151us; observer+codec roundtrip p95=354us; downstream handoff/capture p95=107us | Pure worker/projection/TUI latency, OS dispatch delay or a production SLA |
| Whole ownership | Joined online2995458B<8MiB; separate research8423052B<16MiB; isolated caller-visible extra heap peak6260716B, final==baseline1046668B | RSS, stack usage, fragmentation or allocator-internal transient peaks; logical reserves are separate |
| Isolation | Accepted500canonical/500supervision progress while analysis blocked; new16current native/cache publications while immutable downstream consumer blocked | Arbitrary future consumers can safely execute inside the canonical worker |

Do not pool these separate budgets or add their p95 values into a fabricated
whole-system percentile. Injected dispatch ages7–19/23us test forwarding and
isolation; they are not observed operating-system delays. Source failures are
reported as source availability, not proof of an internal runtime defect.

## Sealed deferrals and next gate

| Item | State / dependency before any execution |
| --- | --- |
| Authentic B0/B1/C1 evidence | Not supplied to the bounded attempt. A separately scoped real compact cohort needs actual applied Settings,128 earlier fit/128 later calibration/500 held-out origins in166/167/167 blocks, then the frozen comparison; no automatic recapture/refit/retry |
| 6.2.2 estimator connection | OPEN. Only statistically accepted, exact horizon/feature/artifact versions with trusted admission may be connected. Rejected or inconclusive results remain unavailable; no promise that a model will pass |
| Expanded book predictors / exact event OFI / fitted microprice / derivatives inputs | Deferred research. Require a distinct hypothesis, suitable causal input, finite trial and incremental evidence; no source reconstruction or silent schema enlargement |
| Higher derivatives / deep or Hawkes models | Deferred; no implementation solely for mathematical complexity or an institutional label |
| Barrier path, economic utility, Risk, sizing and Shadow | Separate7/8 work after preceding phase exits; current6.4 contracts grant no path/cost/entry authority |
| Another exchange/asset class | F.1–F.5 deferred until explicitly prioritized; preserve semantic interfaces, capabilities and provider-specific admission |
| Raw archive / old-session restoration / live orders | Not required for active-window research; no new recording. Live execution remains disabled and outside this phase |

The next action is an explicit bounded empirical scope decision, not another
unchanged technical suite. If adequate evidence is rejected/inconclusive, record
that result and keep predictive output unavailable; do not tune until it passes
or silently mark6.2.2 done. Re-scope Phase6 explicitly if a descriptive-only exit
is desired; this review does not make that product decision.
