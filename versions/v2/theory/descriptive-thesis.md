# Descriptive sign agreement: definition and limits

## Hypothesis and source

This is the explicit descriptive mapping approved in Roadmap 6, layer-plan
section 2A, not a fitted predictive feature or a claim about an institution's
proprietary strategy. Hypothesis: preserving book/flow agreement, disagreement
and missing evidence separately makes the supplied state easier to audit without
inventing a confidence score. Technical validation tests the mapping and source
authority. Predictive usefulness remains an untested separate empirical question.

The existing [Roadmap 6 research report](../research/roadmap-6-analysis-research.md)
documents the underlying order-book/order-flow literature and its horizon and
identification limits. That literature motivates examining these observations;
it does not establish this particular two-sign tuple as a profitable rule.
The normative definition is the
[closed six-input plan](../contracts/roadmap-6-analysis-plan.md#2a-closed-baseline-predictive-experiment-operator-clarification-2026-12-03).

## Formula, inputs and units

After native admission, s(x) = +1 if x > 0, -1 if x < 0, 0 if measured zero.
Undefined/rejected x has no sign. The pair (s(book depth imbalance),
s(executed buy/sell imbalance)) maps to positive agreement, negative agreement,
opposite-sign conflict, measured-zero no-joint-direction or unavailable.
Inputs retain native Ratio units; the output is a categorical description with
no probability unit. There are no thresholds to tune or weights to estimate.

Fast spread (bps), fast/slow realized-volatility proxies (bps over distinct native
lookbacks), and latest book-pair liquidity change (signed quote amount) retain
their original values, windows, quality and reasons as context. The latest
fast/slow book point cannot be counted twice. The liquidity pair cannot identify
cancellations separately from executions. Slow volatility supplies no directional
vote; temporary fast reversal does not reclassify a structural market regime.

## Validation and failure

Deterministic TDD enumerates the nine finite sign pairs, partial/missing/nonfinite
inputs, unchanged slow context, original full Settings/request identity, native
scope, source generation/sequence/validity, expiry and bounded ownership.
A fixed 2,000-turn synthetic cohort measures this new boundary only and confirms
no retained turn history. No live-source campaign, fitting or predictive study
is necessary to verify this descriptive definition.

An old result expires or fails current-authority validation explicitly. A fresh
result preserves independently usable facts; absent data is never zero-filled.
ADVISORY is the maximum authority even when signs agree. This module has no
confidence, return estimate, target/stop, trade direction, Risk veto or action.
See the [public contract](../contracts/descriptive-thesis.md) for exact states,
ownership and future integration through the existing analysis channel.
