# Descriptive thesis — 6.1.5 acceptance

2026-12-03. **6.1.5 CLOSED**. Broader Roadmap 6 remains OPEN. The technical
implementation is complete; empirical model admission 6.0c remains separate.

## Delivered behavior

| Supplied usable observations | Description | What remains visible |
| --- | --- | --- |
| Bid-heavy book + net buy flow | Supporting / BidHeavyWithBuys | Both exact native readings |
| Ask-heavy book + net sell flow | Supporting / AskHeavyWithSells | Both exact native readings |
| Opposite nonzero signs | Conflicting | Both readings, without a confidence deduction |
| Either measured zero, both present | NoJointDirection | Actual measured zero, not a missing-value substitute |
| Either absent/rejected/superseded | Joint Unavailable | Independently valid readings/context and exact failed reason |

Liquidity pair change, spread and fast/slow volatility remain context. They are
not extra directional votes. Slow volatility is not a structural trend; fast
reversal changes the new tuple without mutating the previous snapshot or slow
context. ADVISORY is the strongest state, even when signs agree. No numeric
confidence, estimate, direction instruction, model selection or order field exists.

```mermaid
flowchart LR
  Native[Existing native facts / SAME complete Settings Arc] --> Admission[Accepted six-slot admission]
  Admission --> Current[Shared exact-current-watermark qualification]
  Current --> Pair[Book + executed-flow signs / support or conflict]
  Current --> Context[Native spread / liquidity / fast and slow volatility]
  Pair --> Snapshot[Versioned descriptive thesis / per-reading reasons and expiry]
  Context --> Snapshot
  Snapshot --> Reuse[Original request + current owner + scope + time validation]
  Reuse -. later 6.3 .-> Channel[Existing analysis worker / cache / ANALYSIS1 / TUI]
```

Public interface: [contract](../contracts/descriptive-thesis.md).
Definition/hypothesis: [theory](../theory/descriptive-thesis.md).
Exact scope: [manifest](../contracts/manifests/descriptive-thesis.md).
The implementation adds one contract module, two pure implementation modules
and export lines. No dependencies, base, source, existing formula, Settings,
artifact loader, service, TUI, worker or socket were changed. Existing
uncommitted 6.1.4 implementation/evidence was preserved.

## New TDD and bounded evidence

Initial RED: the new descriptive contract/functions did not exist. The eight
new local tests then passed. A scoped read-only independent review identified
one construction/reuse inconsistency on superseded input. A focused RED supplied
input sequence N with current sequence N+1 and observed false joint agreement.
Both paths now share the new layer's admit_current qualification: the superseded
slot has OutOfOrder and no value/sign, with native provenance retained. Independent
facts remain usable and the fresh partial result validates against that SAME
context; the older result invalidates at the affected metric.

The updated NEW-only module passed **9 tests** after that production change:

- Nine book/flow sign pairs, exact support/conflict/zero relations and full
  Settings/original request Arc identity.
- Absence versus measured zero and independently usable context.
- Fast reversal without rewriting old slow context or counting another book vote.
- Warming/nonfinite/discontinuous sections without erasing independent valid facts.
- Time, Settings, horizon, source validity/generation/supersession invalidation.
- Original request, native scope and output relation substitution rejection.
- Per-reading/common expiry and exact caller ownership-budget boundary.
- Construction/reuse current-watermark regression and unchanged old snapshot.
- One finite 2,000-turn new-boundary cohort with unchanged input Arc count.

No approved acquisition/book/estimator/live/recorder test suite was rerun.
The second new-module execution was justified by the actual current-watermark
production change. No network, sleep for a horizon, capture, fitting or study.
A later Clippy-only collapse of one Boolean condition changed no semantics;
accepted behavior tests were not repeated for that style correction.

Final changed-source cohort (unoptimized debug, debuginfo disabled): 2,000 turns,
p50 **9 us**, p95 **21 us**, p99 **23 us**, max **62 us**, total **23,920 us**.
Requested native input/Settings/selection/scratch/result ownership: **37,273 B**.
No growing turn history or extra runtime task/queue was introduced. These are
synthetic local measurements, not a live-market/whole-pipeline latency or RSS
guarantee. Existing base-progress proofs are reused; this slice does not add a
canonical callback or worker whose isolation would require repeating them.

Strict scoped all-target Clippy, current V2 architecture/unit/dependency/V1/
stable-kernel guards, scoped format/production-file ceilings, strict OpenSpec
and whitespace checks pass. The only independent finding was confirmed resolved
by the existing read-only auditor; no independent test execution is claimed.
Source-bound compact receipts are in
[evidence](evidence/descriptive-thesis-2026-12-03/proofs.json).
Owned build/log artifacts are removed after sealing; unrelated caches, targets,
reports and runtime data remain untouched.

## Remaining boundaries

The running service/TUI is unchanged: thesis publication is later 6.3 through
its existing analysis worker/cache/ANALYSIS1, with actual source-owner bindings
and current-authority checks. No model has been empirically admitted. Original
missing owner provenance remains explicit rather than replaced with current
socket metadata. This descriptive tuple does not implement a structural regime,
probability, payoff, Risk or execution path.

**Next: 6.2.1**, the horizon-specific opportunity contract and explicit unavailable
path. Preserve the base and accepted source-bound proofs. Predictive activation
still depends on later evaluation/admission and outer integration; no long study
or raw historical recording is authorized by completion of 6.1.5.
