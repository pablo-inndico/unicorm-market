# Roadmap 6.6 — independent phase review scope

2026-12-03. The operator authorizes completion of6.6, with the SAME complete
Settings snapshot, nonblocking runtime, no base rewrite and no approved-test
replay. Start190/226. This is a review of completed approved slices, not authority
to admit a model, acquire a new cohort, begin Risk7 or close the whole phase.

## Review and evidence

Use the existing authorized read-only auditor Pauli for independent challenge.
Check research/formula fidelity, actual native input authority, replaceable
analysis contracts, full Settings identity, consumer isolation, bounded ownership,
TDD evidence, latency measurement scope and understandable snapshot-only TUI.
Reconcile current source hashes and superseded assertions against accepted
receipts, including6.5.3's reuse ledger. Matching a hash is not a new execution
or sufficient proof of assertions from a changed older source.

Report findings and dispositions individually. Reuse accepted RED/GREEN and
technical qualifications without running their test bodies again. The initial
read-only review does not manufacture a failing test for a documentation
decision. For the actual defects below, freeze the narrow
source/proof scope here before a new regression-first fix; rerun only new or
actually invalidated proofs. No build or native test is otherwise required.

## Permitted writes

Only this manifest, audits/roadmap-6-review.md, compact evidence under
audits/evidence/roadmap-6-review-2026-12-03/, audits/RESUME.md,
contracts/roadmap-6-analysis-plan.md, current-status sentences/references in
contracts/analysis-metric-interfaces.md, root/V2 README.md and active OpenSpec
roadmap/tasks/design. Reconcile stale current-status text while preserving older
receipts and frozen protocol/research definitions. Production writes were
initially excluded; the explicit finding amendments below authorize only their
four narrow fixes/new tests. No dependency, Settings, wire, collector, queue or
V1 edit is planned.

## Independent findings — narrow regression-first amendment

The read-only phase review found two P2 defects. This amendment precedes fixes:

1. Liquidity lineage rejects lower sequence numbers before resetting generation.
   Move its existing generation reset before within-generation ordering in
   runtime-service/src/analysis_provider/lineage.rs. Do not change native formulas.
2. A contended final cache commit loses terminal failure/marker cleanup. Extend
   the existing single suppressed-job state in runtime-service/src/book_analysis/
   composition.rs and composition/commit.rs with status/reason. Recover only
   numeric-free failure on the exact key after try_lock succeeds; no wait or
   recomputation. Successful dropped results must be recomputed/revalidated;
   retain no result/deep lease, add no queue. Charge fixed metadata within8MiB.

Only those three production paths and NEW tests/review_regressions.rs under the
existing analysis-qualification-proof fixture are additionally permitted. Reuse
its library/lock/process runner unchanged. First reproduce both findings; then
run the new regressions and a new small affected ring for same-generation order,
success/contention recovery, current authority, Settings/disable and ownership.
No approved test body/cohort replay. One /tmp/unicorm-phase-review-target<=1GiB,
offline build<=600s; native execution under existing10s process-group guard,
<=12 new cases. Clippy/type-check/format/ceilings and V2 boundary/unit guards apply
only after these concrete source changes. Existing generic runtime skill scripts
target frozen V1; use V2 checks, never execute archived V1 tests. Retain original
qualification timing with its original source scope; no renewed latency/RSS claim.

The NEW actual-native integration case remained RED after the metadata fix:
runtime-core/src/evidence_liquidity.rs has the same cross-generation sequence
comparison. Permit this fourth production path ONLY for an epoch reset before
the unchanged ordering/formula: previous/latest/observation times and rolling
capacity-loss state reset on a changed native generation. First point stays
unavailable; no cross-generation difference/window. This is a narrow integrity
fix, not replacement of the foundation/kernel. Preserve the exact old source
hash and prove removing this additive reset restores it byte-for-byte. The
existing new integration regression is its failing proof; do not run old base
suites or invent another capture/performance campaign.

## Exit and deferrals

Complete6.6 only after independent findings are resolved or explicitly scoped
and the review matrix binds conclusions to evidence with honest limitations.
Keep6.2.2 unchecked while authentic statistical evidence/trusted admission is
missing. The real6.5.2 available-cohort attempt is INCONCLUSIVE, not predictive
validation; its technical implementation and bounded attempt may remain closed.
Seal deferred research, provider adaptation, payoff/Risk/economics and campaigns
with their own dependency/authorization gates. Never turn unavailable into zero,
descriptive agreement into probability, or terminal quantiles into barrier odds.

Validate changed planning with strict OpenSpec, source/receipt integrity, local
links and whitespace. Keep receipts <=2MiB; create no raw archive. Remove the
single owned regression target after evidence is sealed.
Remove only this review's owned temporary files after compact receipts are
sealed. Preserve prior work/data/global caches and tagv1.0.0. No commit or tag.
