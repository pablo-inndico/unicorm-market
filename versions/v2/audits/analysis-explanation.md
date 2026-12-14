# Deterministic explanation — 6.3.1 acceptance

2026-12-03. **6.3.1 CLOSED**. The mapper and optional display projection/codec are
complete. Broader Roadmap6, runtime/TUI attachment and empirical admission remain
open. There is no predictor activation or new source connection.

## What is explained

| Supplied result | Explanation |
| --- | --- |
| Book/flow support or conflict | Original relation and readings, with stable English code/text |
| Measured zero or one missing member | NoJointDirection or independent/missing evidence, never zero-filled |
| Spread/liquidity/volatility | Original context, not extra directional votes |
| Available model result | Exact model/feature version, original request/result, required-input membership and original range |
| Unavailable range | Exact named reason, without confidence/probability or invented model identity |
| A stale/foreign/mixed section | That section degrades; independently qualified evidence remains |

Model-input membership does not claim coefficient contribution, feature importance
or causality. Display priority among unavailable reasons is fixed opportunity-then-
thesis ordering, not a score. Agreement is never converted to a probability.

```mermaid
flowchart LR
  T[Existing thesis / original readings] --> Q[Existing qualification / common input / full Settings Arc]
  O[Existing opportunity / exact model and request] --> Q
  Q --> E[Six bounded explanation rows / separate section reasons]
  E --> V[Optional typed-unit display DTO / source and scope references]
  V --> C[Bounded lossless codec / version and coherence checks]
  C -. later6.3.3 .-> UI[Existing analysis cache / ANALYSIS1 / TUI]
```

The mapper retains the SAME complete Settings and original input/qualified section
Arcs. Native values, source/definition/unit/window/region references are borrowed,
not recomputed. Optional external DTO copies only display/provenance fields and
never reconstructs internal Settings, model inputs or authority. IEEE bit fields
preserve floating-point values exactly without changing global parser features.
No representation detail is an operator-facing label.

New code is under analysis-contracts/explanation and operator_explanation and
market-analysis/explanation, plus exports. The existing operator-wire feature is
forwarded for the optional codec/conformance test; default remains pure. No new
dependency/package/flag/connection, base/source/formula/Settings/service/TUI or
existing test was changed. Prior uncommitted implementation/evidence is preserved.

## Finite TDD, review and evidence

Initial RED: explanation API/types absent. Eight NEW tests passed, including a
real producer -> projection -> encode -> decode proof. The static units gate
then rejected a free-form unit String in the new DTO. It was replaced by the
canonical MeasurementUnit with a local serialization adapter, without changing
that guard or any existing/global parser feature. Only the affected new wire
proof was repeated, additionally rejecting unknown unit codes.

Read-only independent review identified three concrete issues:

1. Explanation assessment could precede original/section assessment clocks.
2. A wire header could claim agreement while its directional rows conflicted.
3. A wire Available model could contain an unavailable required input row.

Two focused NEW RED tests reproduced all three. The new cache guard now enforces
the original/section lower time bounds; a small new coherence module checks joint
row relations, qualified required inputs and context roles without sign calculation.
The two regressions and only the affected positive wire proof passed. The reviewer
confirmed all three resolved with no residual; no independent test execution
or broad re-audit is claimed.

**10 distinct NEW tests accepted across these bounded slices:** support/conflict/
zero/missing; exact original/full Settings/model references; model-only evidence;
partial/current/stale/config/input/row invalidation; exact ownership boundary;
producer-to-wire roundtrip/unknown unit/schema/oversize rejection; lower chronology;
header/row and required-input coherence. No approved base/book/estimator/thesis/
opportunity/live/recorder suite was rerun. No network, horizon sleeps, capture,
training or statistical campaign occurred.

The one 2,000-turn mapper cohort measured p50 **18us**, p95 **25us**, p99 **27us**,
max **58us**, wall **39,597us**, requested ownership **597,556B** including the
512KiB projection/codec reserve. Retained thesis Arc count did not grow. Subsequent
fixes touched cache validation and the external codec, not this mapper path; the
accepted cohort was not repeated. This synthetic debug measurement is not a
live-market/global-pipeline latency or RSS guarantee. No I/O, lock, thread, queue,
history or canonical callback is added; existing upstream progress proofs remain.

Strict current all-target Clippy, V2 architecture/closed units/V1/stable-kernel/
dependency guards, scoped format/production file ceilings, strict OpenSpec and
whitespace pass. Each new production file remains below300 lines. Source-bound
compact [evidence](evidence/analysis-explanation-2026-12-03/proofs.json) is sealed;
only owned build/log artifacts are removed. Old accepted receipts, user reports,
other targets, global caches and runtime data remain untouched.

## Continuation

[Public contract](../contracts/analysis-explanation.md),
[definition](../theory/analysis-explanation.md) and
[exact scope](../contracts/manifests/analysis-explanation.md).
Next: **6.3.2**, extend the existing default-disabled analysis lane/cache rather
than creating a second scheduler or source. Then6.3.3 attaches the optional view
to the EXISTING ANALYSIS1 envelope/TUI. Real owner bindings and current-result
checks remain mandatory. 6.2.2 still requires6.5 admission and the separate6.0c
study authorization. No current running service/TUI view changes in6.3.1.
No6.3.1 blocker remains; Roadmap6 stays OPEN.
