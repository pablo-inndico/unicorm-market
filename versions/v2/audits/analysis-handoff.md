# Economics and Risk input handoff — 6.4.2 acceptance

2026-12-03. **6.4.2 CLOSED**. A single checked immutable typed input now specifies
what future Economics and Risk receive and which authority they must independently
supply. It does not start either engine or modify service/TUI behavior. Broader
Roadmap6 remains OPEN; next6.5.1 is bounded technical delayed evaluation.

## Business contract

| Existing evidence / downstream limitation | Required meaning |
| --- | --- |
| Supporting thesis or positive terminal median | Preserve original evidence; no entry or Risk approval |
| Economics unavailable | WATCH or NO_TRADE downstream, never a zero-cost fallback |
| Economics declared insufficient by its future owner | NO_TRADE regardless of favorable direction |
| Economics/Risk input consumers | Same immutable interface object/full Settings and original references |
| No Risk assessment exists | RequiresIndependentAssessment, not approval and not an executed veto |

NotGranted is analysis's lack of entry authority; it does not prohibit a future
final Decision from using separately qualified Economics/Risk/execution outputs.
The negative-only classifications are compatibility restrictions, not an economic
calculation, a final DecisionClass or an action on an open position. Position Risk
must continue independently of new-entry analytics. Configured fees, predictive
admission and terminal quantiles cannot override missing full net authority.

```mermaid
flowchart LR
  A[Original analysis / full Settings] --> C[Checked immutable delivery]
  P[Original payoff requirement report] --> C
  C --> E[Future independent Economics8]
  C --> R[Future independent Risk7]
  E -. separately qualified result .-> D[Future final Decision]
  R -. independent veto or approval .-> D
```

New source is analysis-contracts/handoff.rs, market-analysis/handoff.rs and its
private validation.rs, plus two lib exports. No existing production body, native
formula/owner/producer, Settings, dependency, service/composition/cache/TUI/wire
or old test changes. No new source, queue, thread, socket or consumer invocation.
All three modules remain below300lines (79/66/74).

## Identity, current authority and resources

Preparation and reuse share one validator. Whole root/section/input/full Settings
Arc identity must match the graph qualified inside the original explanation;
dropped sections cannot remain exposed through root fields. Existing explanation,
thesis/opportunity/current-input and payoff validators are reused. Supplied
intent must share the exact original input. Full current configuration, sources,
model/vector, clocks and earliest original expiry qualify delivery. Reuse requires
the caller's exact original request, not merely a self-consistent internal copy.
Payoff terminal diagnostics never become current forecasts or economic authority.

Verified/recomputed explanation ownership plus root, payoff, request/private
snapshot and4KiB reserve count under the SAME8MiB/caller remainder. A public root
byte counter is checked, not trusted. Conservative duplicate shared-lease charges
may reject capacity rather than truncate deep data. One original packet is shared
with both consumers; no reduced Settings or per-recipient market copies exist.

The actual implementation has borrowed getters and bounded pure validation;
there is no I/O, lock/wait, consumer callback, RiskPort/ExecutionPort/Decision API
or canonical callback. Send+Sync alone would not prove nonblocking behavior, so
that implementation boundary is explicitly documented and statically inspected.
Earlier source/runtime/backpressure/blocked-analysis proofs remain unchanged and
are reused instead of being replayed.

## Finite TDD and independent review

Initial missing-API RED ->10NEW GREEN contract cases;3NEW coupling/limit cases
form the affected wider ring. Thirteen distinct tests accepted:

1. Favorable thesis with missing economics grants neither entry nor Risk approval.
2. Positive q50 with an external insufficient-economics classification requires
   NO_TRADE without changing the original terminal forecast.
3. Two consumers share one trait object, request and SAME full Settings.
4. Copied request/equal-content foreign Settings cannot substitute identity.
5. Current generation/watermark/validity fail identically at build and reuse.
6. Mixed section/input Arcs reject without repair or relabeling.
7. Future/reversed clocks and expired source leases cannot renew delivery.
8. Schema, capacity and forged public ownership reject.
9. Foreign original vector/missing model cannot become new Risk authority.
10. One finite new-boundary ownership/timing cohort.
11. A payoff intent's equal-content foreign input Arc cannot mix with analysis.
12. Earlier payoff expiry constrains both consumers; fanout does not renew it.
13. Future payoff assessment and dropped-but-still-exposed sections reject.

Read-only Pauli review advised full graph/original-request/expiry/ownership checks
and externally supplied economic classifications. Implementation review found
**no actionable findings**; no edits, tests or broad base audit. No producer,
model, payoff, source, runtime or previously approved suite was rerun.

One128-turn synthetic debug preparation+reuse cohort: p50 74us/p95 119us/
p99 159us/max168us, wall9500us, maximum requested571189B. Original source/input
Arc counts remain unchanged. This is new delivery validation only, not live
runtime/RSS, evaluated Risk latency, predictive accuracy or study admission.
The later3-case ring did not rerun that cohort.

## Quality and continuation

Strict scoped Clippy, pure default and operator-wire consumer compilation,
scoped format/new production ceilings, architecture/units/frozen V1/stable kernel
and new-module nonwait checks pass. A narrow test-only duplicate_mod allowance
reuses accepted private fixtures read-only; production guards are not relaxed.
Existing global file-length debt (referenceworker302, runtime main316, console
tui560) is unchanged; the prior source-bound receipt is reused rather than an
unrelated rewrite or repeated full check. Strict OpenSpec and whitespace pass.
Compact source-bound [evidence](evidence/analysis-handoff-2026-12-03/proofs.json)
is retained; only owned build/temp artifacts are cleaned. Prior uncommitted work,
accepted receipts, runtime data, global caches and V1 remain intact. No commit/tag.

[Public contract](../contracts/analysis-handoff.md),
[exact scope](../contracts/manifests/analysis-handoff.md).
Next6.5.1 implements bounded artificial-clock maturity/future-leakage/overlap/
chronological-separation proofs only. No raw archive, fitting, statistical6.0c/
6.5.2 campaign, predictor6.2.2 or future7/8 engine is authorized by this closure.
No6.4.2 blocker remains; Roadmap6 stays OPEN.
