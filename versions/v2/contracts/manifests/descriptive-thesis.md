# Descriptive thesis — 6.1.5 scope manifest

Approved by the operator on 2026-12-03: complete descriptive thesis, support,
conflict and invalidation using TDD, the same full Settings and no base rewrite.

## Touchset and ownership

New contract: `crates/analysis-contracts/src/thesis.rs` (export only in lib.rs).
New pure implementation: `crates/market-analysis/src/thesis.rs` and
`thesis/validity.rs` (exports only in lib.rs). New tests:
`crates/market-analysis/tests/descriptive_thesis.rs`. Paths are under versions/v2.
No dependency, Settings, artifact, collector, existing formula, service, TUI,
worker, socket or base changes. Preserve all pre-existing uncommitted 6.1.4 work.
Add the V2 public contract and theory definition (theory/descriptive-thesis.md).
Update only the active roadmap/design/spec/task and V2 audit/README
frontier; keep prior accepted evidence immutable. All source is English.

## Meaning

Reuse admit_analysis_inputs over the six native slots. Join only book and
executed-flow signs: positive/positive, negative/negative, conflict, measured
zero or unavailable. Preserve independent usable sections. Spread, liquidity
pair change and fast/slow volatility remain context. No slow-book second vote,
structural regime, hysteresis, probability, model admission or order authority.
ADVISORY is the strongest state; no forecast/confidence field exists.

Retain the original input and complete Settings Arcs, native values, reasons,
source/quality references and per-reading expiry. The snapshot has a policy
version, operation horizon and conservative common expiry. Validate against the
original request, current full Settings, source generation/watermarks/validity,
time and exact derived mapping before reuse. Invalidation never mutates old
context or triggers a source restart. Missing legacy owner bindings stay missing.

## Finite proof

RED missing API, then only new synthetic tests: nine sign pairs, partial/missing/
measured-zero, context preservation, temporal/source/config invalidation, output
tampering, ownership budget and one bounded inference cohort. At most 32 semantic
cases; <=2000 fixture turns, <=20 s parent; no network/sleeps/capture/statistical
study. One offline target <=1 GiB and build <=600 s; compact receipts <=2 MiB.
Run scoped format/Clippy and existing static architecture/unit/OpenSpec guards;
do not rerun accepted source, book or estimator test suites. One read-only
independent review. Seal source-bound receipts and remove only owned artifacts.

## Integration and continuation

No runtime activation in 6.1.5. Later 6.3 must extend the existing analysis worker,
cache and ANALYSIS1 channel, with current-source checks and the same Settings.
6.0c remains the separate empirical study gate. Next is 6.2.1, the horizon-specific
opportunity contract/unavailable path; no automatic model admission follows.
