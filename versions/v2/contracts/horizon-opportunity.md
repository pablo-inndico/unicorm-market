# Horizon opportunity contract — 6.2.1

An available opportunity here means an admitted terminal-return estimate is
available for exactly the configured horizon. It does not mean positive net
economics, an executable trade, target/stop authority, or a Risk approval.
This delivery defines and tests the checked contract and unavailable path.
It does not connect a predictor to the service; 6.2.2 and 6.3 remain separate.

## Public interface

`analysis_contracts::OpportunitySnapshot` is an immutable, privately constructed
container. Its `ForecastHorizon` distinguishes `ElapsedTime { duration_us }` from
`NextTick`; only elapsed time equal to the full Settings operation horizon is
supported. Neither fast/slow lookbacks nor the holding/expiry durations replace H.

| API | Contract |
| --- | --- |
| `from_analysis(source, source_horizon, manifest, original, context)` | Checks an ALREADY supplied AnalysisSnapshot. It never calls, selects or trains an estimator. Validation failures produce a numeric-free Unavailable result with the exact InputReason. |
| `unavailable(context, reason)` | Shares the full Settings Arc, captures assessment time and a non-None reason. It retains no rejected model result or native market-history lease. |
| `validate(manifest, original, context)` | Rechecks cached authority against actual current owners, original request, complete Settings and semantic time before reuse/publication. |
| `settings`, `horizon`, `state`, `reason`, `schema_version` | Full applied Settings identity and fixed schema 1; state is Available or Unavailable. |
| `analysis`, `estimate` | Borrow the exact admitted result Arc and unchanged native TerminalEstimate, or None. No range copy, recomputation or conversion. |
| `origin_at_us`, `outcome_at_us`, `expires_at_us`, `assessed_at_us` | Distinct clocks described below. The first three are absent when unavailable. |
| `uncertainty`, `nominal_coverage_bps`, `return_unit` | Fixed TerminalQ10Q50Q90 / nominal 8000 coverage bps / native return BasisPoints, or unavailable uncertainty. |
| `requested_bytes` | Conservative retained ownership and scratch under the caller's remaining total analysis allowance, not process RSS. |

The context and every retained result/vector/native publication share the SAME
complete SettingsSnapshot Arc. Equal values in another allocation are rejected.
No new setting, reduced configuration, internal conversion or private selector
exists. The valid result also retains the EXACT original NativeFeatureVector Arc.

```mermaid
flowchart LR
  Result[Already supplied estimator result / original request] --> Check[Horizon / admission / identity / clocks / current owners / budget]
  Settings[Same complete applied Settings Arc] --> Check
  Check -->|qualifies| Range[Unchanged q10 / q50 / q90 / original expiry]
  Check -->|fails| Missing[Unavailable / named reason / no numerical payload]
  Range -. later 6.2.2 and 6.3 .-> Cache[Existing analysis worker / cache / ANALYSIS1]
  Missing -. later 6.3 .-> Cache
```

## Scope, units and uncertainty

The source must be Available, carry the expected model/feature/market/H identity
and a matching accepted admission, and pass the existing AnalysisSnapshot,
ModelManifest and NativeFeatureVector validators. Advisory is never promoted
to Available even if it carries research numbers. Missing, rejected or
inconclusive study admission stays unavailable. A technical test is not a study.

The unchanged native estimate contains center_bps and ordered finite
q10_bps <= q50_bps <= q90_bps. Center need not equal q50. Ordered ties, measured
zero and negative returns are valid estimates, distinct from no estimate.
The unit is native return bps; this contract does not transform it into a price.

`TerminalQ10Q50Q90` identifies fixed quantile levels, not a fitted confidence
score. The q10..q90 interval has nominal central mass 8000 coverage bps (80%).
This metadata is not observed empirical coverage, a per-case profit probability,
or a target-before-stop probability. No width, normality assumption or hit chance
is invented. Endpoint uncertainty is separate from intrahorizon path/payoff.

## Clocks and expiry

Origin is `original.as_of_us`, the causal input origin. Outcome is exactly
origin + H using checked microsecond addition; overflow is OutOfRange. Model
fit/calibration/admission must precede that origin, even if the estimator was
executed later. Assembly time is the current context time; the estimator's own
assessment time remains in its original result.

The opportunity keeps the original result expiry. Delayed assembly, validation
and reads do not restart its lifetime or shift the endpoint to assembly + H.
Expiry must fit the existing profile lifetime, every required source freshness
allowance and the endpoint. An elapsed endpoint or expired result is stale.
Existing equality-at-expiry semantics remain; the endpoint itself must still be
in the future. No lookback becomes a target, stop, timeout or expiry authority.

Before active construction or reuse, context watermarks are bounded to three
unique owner roles. The book reference and model-required source stamps must
match actual validity/instrument/route, generation and exact current sequence.
A newer owner sequence yields OutOfOrder; wrong generation yields GenerationChanged.
Source expiry cannot exceed its receive-time freshness allowance. Only model
requirements qualify authority: unselected executed/liquidity failures cannot
veto an independently valid B1. Their retained bytes still count.

## Unavailable and invalidation

Unavailable has a non-None InputReason, full Settings, horizon and assessment
metadata. It has no AnalysisSnapshot lease, estimate, uncertainty interval,
origin/endpoint or forecast expiry. No one-bps target, zero-filling, neutral
direction, fallback model or confidence is supplied. A failed candidate is not
retained through this result. Calling `unavailable` with None is rejected.

Failures such as WrongHorizon, MissingInput, MissingArtifact, NotAdmitted,
MissingProvenance, ForeignSettings, Stale, NonFinite, InvalidRange,
GenerationChanged, OutOfOrder and Capacity remain explicit. If even the small
unavailable result cannot fit the caller's remaining ownership allowance, the
API returns Err(Capacity) rather than exceeding it.

Like any immutable historical snapshot, an old Available instance does not
mutate itself as time advances. Call `validate` before current reuse/publication;
the caller may construct a fresh Unavailable result after rejection. Rendering
reads a runtime-qualified publication, not the raw historical candidate. No TUI
logic or timer is introduced here.

## Boundedness and continuation

The modules add no I/O, lock, thread, queue, sleep, training or retained history.
The fixed native model schema has at most six fields and three required owners.
Existing full-input accounting bounds native family metrics and leases; new
accounting includes full Settings once, result/vector/schema/model capacities,
all retained slot stamps and a 32 KiB scratch reserve. It recomputes ownership
rather than trusting a public selection counter. Shared retained stamps are
charged conservatively even when duplicated. No shared data is truncated.

The SAME total 8 MiB analysis cap and caller remaining allowance apply; owners
already counted elsewhere must be reconciled by the future outer lane. No
per-module allowance is added. Private payload construction prevents inactive
states from hiding numerical forecasts. No wire/Settings schema is changed.

6.2.2 will connect only empirically admitted estimator/feature versions after
6.5. Separate study authorization 6.0c remains pending. Later 6.3 must reuse the
existing worker/cache/ANALYSIS1 channel, supply actual source-owner bindings and
qualify cached results. Next ungated technical slice is 6.3.1 explanation mapping;
there is no source/base rewrite, new connection or live execution implied.

Definition: [theory](../theory/horizon-opportunity.md).
Acceptance: [audit](../audits/horizon-opportunity.md).
Reused interfaces: [baseline input/result](baseline-input-selection.md) and
[B0/B1/C1 artifacts](baseline-estimators.md).
