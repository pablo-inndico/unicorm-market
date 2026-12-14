# Horizon opportunity contract — 6.2.1 scope manifest

Approved by the operator on 2026-12-03: complete horizon-specific opportunity and
explicit unavailable state using TDD, full shared Settings and bounded work.

## Exact touchset

New contracts under versions/v2/crates/analysis-contracts/src/opportunity.rs,
opportunity/validation.rs and opportunity/memory.rs, plus export lines in lib.rs.
New consumer proof: versions/v2/crates/market-analysis/tests/opportunity_contract.rs.
Reuse existing estimator_common fixtures and actual B0/B1/C1 APIs read-only.
No market-analysis production, estimator/artifact, native admission, Settings,
collector/base, dependency, service, worker, socket, TUI or existing test change.
Preserve all previous uncommitted work/evidence. New public contract/theory/audit
and current roadmap/design/spec/task/README/RESUME frontier only.

## Closed meaning

Immutable opportunity contract for exactly the configured elapsed-time horizon.
Explicit NextTick discrimination cannot substitute for H. Preserve an accepted
AnalysisSnapshot and original NativeFeatureVector Arcs, same complete Settings,
ordered finite terminal-return q10/q50/q90, native bps units, origin/endpoint and
original expiry. Fixed nominal central80% interval is uncertainty, not a per-case
chance of profit. No hit probability, target/stop/payoff or confidence shortcut.

Pure checked construction from an ALREADY supplied result is contract conformance,
not runtime estimator selection/activation (6.2.2/6.3 remain separate). Reuse
accepted result/model/input validation and qualify current required sources,
causal origin, finite expiry and shared remaining budget. Unavailable carries a
named reason and no numerical result, source lease, interval or fake one-bps target.
Cached contract validation must apply the same rules without changing the result.
All internal state retains full Settings; no reduced configuration or conversion.

## Finite TDD and resource gate

Initial missing-API RED, then NEW deterministic contract cases only: accepted
model/input identity, next-tick/wrong-H rejection, missing/advisory/unadmitted/
expired/corrupt results, finite/ordered ranges, chronology, current-source/
Settings invalidation, endpoint clock and exact budget. At most32 semantic cases
and one <=2000-turn local cohort/20s. No network/sleep, old approved suite,
statistical fitting, archive or source campaign. Existing progress proofs reused:
no canonical callback, runtime thread, I/O, lock, wait, queue or history is added.

One offline owned target <=1GiB, build <=600s, compact receipts <=2MiB. Same total
8MiB analysis budget including retained native/full Settings/source result/vector/
model metadata and bounded scratch. Refuse ownership rather than truncate data.
Scoped Clippy, format/file ceilings, V2 static architecture/unit/V1/stable-kernel
and strict OpenSpec gates; read-only independent review; seal and clean owned
artifacts. No commit requested. Next is technical explanation/evaluation work;
6.2.2 still requires6.5 admission and6.0c study authorization.
