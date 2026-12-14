# Horizon opportunity contract — 6.2.1 acceptance

2026-12-03. **6.2.1 CLOSED**. Roadmap 6 and predictive activation remain open.
This completes the immutable contract, validation and unavailable path, not the
later empirical admission or service connection.

## Delivered

| Case | Contract behavior |
| --- | --- |
| Accepted matching H result | Shares unchanged q10/q50/q90, full Settings, original request/result Arcs, native units and original expiry |
| Next tick or another H | Unavailable / WrongHorizon; no relabeling or fallback |
| Missing, unadmitted or advisory estimate | Unavailable with reason, no numerical payload or rejected-result lease |
| Expired, nonfinite, reversed or foreign result | Unavailable with exact reason |
| Current required owner changes | Same source checks at construction/reuse; old cached result is rejected |
| Valid zero or negative quantiles | Available estimate, not a statement of profit or trade eligibility |

```mermaid
flowchart LR
  Existing[Already supplied estimator result / exact original request] --> Guard[H / admission / clocks / current source / full Settings / budget]
  Guard -->|qualifies| Available[Native terminal-return interval / unchanged expiry]
  Guard -->|fails| Unavailable[Named reason / no numerical fallback or source lease]
  Available -. future admitted composition .-> Channel[Existing analysis worker / cache / ANALYSIS1 / TUI]
  Unavailable -. future composition .-> Channel
```

New production files are only analysis-contracts/src/opportunity.rs and
opportunity/validation.rs, opportunity/memory.rs, with export lines in lib.rs.
All other implementation, including the previous uncommitted 6.1.4/6.1.5 work,
is preserved. No Settings/dependency/base/source/formula/service/TUI/worker/socket
or existing test was changed. Every retained internal consumer uses the same
complete Settings allocation. The exact original result and request are reused;
there is no extra calculation/copy of quantile values.

The uncertainty tag names q10/q50/q90 and nominal central interval mass 8000
coverage bps. This is not empirical coverage or a per-case profit probability.
Origin + H and original forecast expiry remain distinct from assembly time.
Support/conflict in the earlier descriptive thesis is not used as admission.

## New TDD and checks

Initial RED: the new opportunity API/types did not exist. The new consumer module
then passed **9 tests**, without rerunning an approved suite:

- Same full Settings/result/request identity and native quantiles for B0/B1/C1.
- Missing, rejected, inconclusive and advisory candidates never leak numbers.
- NextTick, wrong elapsed H and wrong model H cannot substitute for operation H.
- Nonfinite/reversed/expired/foreign/unknown-schema/future outputs and calibration
  after origin remain unavailable with their reasons.
- Cached/new current-source generation/sequence/validity and Settings checks;
  equal-value replacement input is rejected.
- Delayed assembly preserves origin + H and original expiry; unselected flow
  advancement cannot veto independent B1.
- Ordered zero/negative quantiles remain actual values rather than fallbacks.
- Exact caller budget boundary and numeric-free refusal/drop of rejected leases.
- One bounded 2,000-turn cohort with unchanged retained source Arc count.

The actual existing estimator functions are called by the NEW integration
fixture; their previously approved test suites are not rerun. No network, wait
for horizon, market capture, statistical fitting or raw archive was used.

Final unoptimized debug fixture with debuginfo disabled: 2,000 constructions,
p50 **9 us**, p95 **14 us**, p99 **21 us**, max **633 us**, wall **21,581 us**.
Requested full native/Settings/result/vector/metadata/scratch ownership:
**39,633 B**. These are local synthetic measurements, not a live-market/global
pipeline latency or process RSS guarantee. No canonical callback, lock, I/O,
thread, queue or history is added; existing upstream progress proofs are reused.

Strict affected-package all-target Clippy, current V2 architecture/units/V1/
stable-kernel/dependency guards, scoped format/production file ceilings, strict
OpenSpec and whitespace checks pass. The existing read-only auditor reported
**no actionable findings**; no independent test execution is claimed.
Evidence: [compact source-bound receipts](evidence/horizon-opportunity-2026-12-03/proofs.json).
Only owned build/temp artifacts are removed after sealing. User reports,
previous accepted evidence, global caches and unrelated runtime data are retained.

## Continuation

Public [contract](../contracts/horizon-opportunity.md),
[definition](../theory/horizon-opportunity.md) and
[scope](../contracts/manifests/horizon-opportunity.md) specify the boundary.
No model has gained empirical admission. 6.0c remains the separate study approval;
6.2.2 still depends on 6.5. The next ungated technical task is **6.3.1 explanation
mapping**, followed by the existing evaluation/integration dependencies. Later
6.3 must use the existing worker/cache/ANALYSIS1 and real owner bindings. No new
connection, base rewrite, prediction activation, economics, Risk or order path
is implied. No 6.2.1 blocker remains.
