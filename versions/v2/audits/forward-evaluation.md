# Forward evaluation — 6.5.1 acceptance

2026-12-03. **6.5.1 CLOSED**, technical scope only. The new compact consumer
freezes origins, waits on an explicit artificial clock, seals causal endpoints,
purges overlapping labels and separates fit/calibration/test roles. It shares
the SAME complete Settings and never joins the canonical runtime path. Broader
Roadmap6 stays OPEN; no statistical study or predictive admission has occurred.

```mermaid
flowchart LR
  N[Existing native references / full Settings] --> A[Existing admission]
  A --> O[Compact frozen origin / role / original H]
  C[Explicit artificial clock] --> M[Maturity / sealed endpoint or exclusion]
  O --> M
  P[Earlier prepared artifact / fixed quantiles] --> S[Research-only scores]
  M --> S
  S --> V[Borrowed stage-labelled audit rows]
```

## Delivered behavior

| Boundary | Accepted result |
| --- | --- |
| Time | Label unavailable until original origin+configured H; no sleep or future read-clock override |
| Endpoint | Latest reference actually observed by deadline, native receive age <=Settings decision cadence; actual endpoint clocks/age retained |
| Late/lost data | Cannot backfill or repair a closed row; observed loss/settings/source/generation failure explicitly censors pending intervals |
| Chronology | Frozen disjoint half-open roles, touching/crossing boundary purge and nonoverlapping retained test intervals |
| Model/prediction | One original prepared artifact/full Settings; earlier fit/calibration ranges; pin before any test row; origin quantiles cannot be replaced |
| Metrics | Native terminal return, three pinball losses/mean, central80% coverage/width/interval score; absent forecast stays absent |
| Failure | Score overflow preserves valid outcome with explicit reason; no zero loss, fake outcome, acceptance or order |
| Capacity | <=4096 fixed compact rows, <=16MiB resident+transient accounting; no eviction; full capacity still allows existing maturation |

New production: analysis-contracts/evaluation.rs100lines and pure
market-analysis/forward_evaluation.rs213,reference.rs160,model.rs85, plus two lib
exports. No existing body/formula/producer/Settings/dependency/service/cache/TUI/
wire or old test changes. Compact scalars/clocks replace no native interface;
input/deep-book Arcs are released after each call. Outputs are borrowed.
No I/O, clock reads, locks, queues, workers, consumer callbacks or runtime wiring.

## Finite TDD and independent review

Initial missing-API RED ->9 NEW temporal/score GREEN tests. Five additional NEW
coupling/limit proofs cover actual prepared artifacts, earlier cutoffs, exact
Settings, immutable test predictions, scoring overflow, endpoint-age equality,
post-deadline loss and finite ownership/timing. Accepted fixtures are read only;
their old suites are not invoked. A narrow test-only duplicate_mod annotation
avoids changing the accepted private fixture visibility or production guards.

Read-only Pauli review found one P2: an unchanged book sequence may have a NEW
context publication revision/calculation clock. Three NEW publication tests
reproduced two failures (valid cadence publication rejected; old publication
revision reused for new book accepted). The local qualifier fix preserves native
price/event/receive under a stable book sequence and freezes full native content
under the SAME publication revision; new publications may advance. Three GREEN.
Independent recheck confirms resolution and **no actionable residual findings**.
No independent edits/tests or broad base review occurred. **17 distinct new
tests passed**; no approved base/runtime/model/old suite or cohort was replayed.
Only the new publication cases ran after that branch-specific correction.

ONE128-turn synthetic debug cohort, with4096 row slots reserved and128 rows
retained: p50 31us/p95 48us/p99 106us/max609us, requested1279156B unchanged.
Native input/source Arc counts remain unchanged; consumed native Weak leases
cannot be upgraded after a turn. This is preparation/registration/maturation
only, not full4096-row tail timing, RSS, live runtime or predictive skill.
The cohort preceded the publication-identity comparison correction; it was not
rerun. Fixed capacity and no retained native/history ownership remain structural
invariants; no live latency SLA is inferred from that measurement.

## Quality, cleanup and limits

Strict scoped Clippy passes on all three NEW targets with operator-wire enabled
after the correction; no test execution in that check. Default test builds and
feature consumer compile-only pass. Scoped format/new production ceilings,
architecture/units/V1/stable-kernel/nonwait and strict OpenSpec/whitespace pass.
Unrelated existing ceilings(referenceworker302/runtime-main316/console-tui560)
remain unchanged, reusing the prior source-bound receipt. No guard was relaxed.
Compact source-bound [evidence](evidence/forward-evaluation-2026-12-03/proofs.json)
is retained. Only this slice's owned build/temp artifacts are removed; prior work,
accepted receipts, runtime data/global caches/V1 remain intact. No commit/tag.

The module scores supplied research predictions and verifies their declared
frozen model/chronology; it does not prove the future producer computed them
from that artifact or causally fitted data. That producer/study still needs its
own proof. Qualified endpoints are not complete paths; unreported upstream gaps
cannot be discovered by this consumer. Purge does not prove independence.

6.0c/6.5.2 remain separately UNAPPROVED: matched B0/B1/C1 comparison, aggregate
calibration/width, dependence-aware uncertainty, finite study disposition and
ablations are not implemented/started here.6.2.2 predictive activation stays gated.
6.5.3 is the remaining separately requested technical boundary qualification;
do not re-execute unchanged historical/live/load proofs. No6.5.1 blocker remains.

[Public contract](../contracts/forward-evaluation.md),
[theory/formulas](../theory/forward-evaluation.md),
[exact scope](../contracts/manifests/forward-evaluation.md).
