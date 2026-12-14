# Terminal-return opportunity and horizon semantics

## Definition and provenance

This is the normative interface from Roadmap 6, layer-plan section 2A and task
6.2.1. It reuses the previously implemented conditional terminal-return center
and ordered residual quantiles. It adds no predictive indicator, new statistical
assumption, model fitting or institutional-performance claim.

The terminal outcome is the existing y_H(t) = 10000 * (M(t+H)/M(t) - 1), in native
return bps, using the qualified causal endpoint defined by the original plan.
The contract carries q10, q50 and q90 of that outcome and the original model/input
identity. It does not calculate labels or infer an intrahorizon price path.
See [closed calculation scope](../contracts/roadmap-6-analysis-plan.md#2a-closed-baseline-predictive-experiment-operator-clarification-2026-12-03)
and the existing [primary-source research report](../research/roadmap-6-analysis-research.md).

## What the interval means

q10 <= q50 <= q90 must be finite; q50 is the median. The q10..q90 interval has
nominal central mass 0.90 - 0.10 = 0.80. Canonical coverage metadata expresses
that fixed nominal mass as 8000 coverage bps; return coordinates remain native
return bps. No internal conversion or operator-controlled confidence is needed.
Nominal mass is not a statement that a particular trade has an 80% chance of
profit. Actual calibration/coverage must be evaluated later on matured outcomes.

Ordered equal or negative quantiles are legitimate measured/model outputs. They
are not the same state as missing evidence, and their availability is not net
profit or entry eligibility. Center may differ from the median. No midpoint
price band, first-passage probability, target/stop or timeout payoff is produced.

## Why horizon and validity differ

A ten-minute elapsed-time outcome and a next-tick outcome answer different
questions. The fixed model schema/H must match the configured operation horizon;
this contract explicitly rejects NextTick and other elapsed-time scopes. Fast
and slow lookbacks remain context and cannot supply a substitute forecast H.

The endpoint is input origin + H. A delayed assembly does not shift it forward.
The result may lose current validity much earlier as source freshness expires:
forecast horizon describes the predicted endpoint, while expiry describes how
long the supplied evidence remains current. Earlier fit/calibration/admission
must predate the input origin, not merely the later execution time.

## Validation methodology and limits

Synthetic TDD checks the exact result/request/complete Settings Arcs, all three
existing estimator APIs, typed horizon mismatch, finite/ordered ranges, absent/
unadmitted/advisory candidates, temporal/source/config invalidation, unchanged
endpoint/expiry and the shared allocation boundary. One bounded cohort measures
only the new contract, confirming no retained previous turns. This is technical
conformance, not predictive edge or empirical model admission.

Unavailable carries its reason and no numerical payload/fallback. Real model
connection remains 6.2.2 after horizon-specific evaluation/admission; service/TUI
publication remains later 6.3 using the existing analysis channel.
