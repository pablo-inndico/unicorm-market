# Analysis delivery to Economics and Risk — 6.4.2

This contract pins the future7/8 handoff. It does not implement those layers,
calculate fees/slippage/utility, evaluate a Risk rule, size a position, select a
final Decision or submit orders. The current service/cache/TUI and data foundation
remain unchanged. Analysis produces evidence; downstream owners keep authority.

## One original packet, two independent consumers

```mermaid
flowchart LR
  A[Existing qualified analysis / original input / full Settings] --> Q[Checked immutable handoff]
  P[Existing missing payoff-authority report] --> Q
  Q --> E[Future Economics8 / own conditional payoff and cost authority]
  Q --> R[Future Risk7 / own market and position state / independent veto]
  E -. future qualified result .-> D[Future final Decision / no entry without all required authorities]
  R -. future independent result .-> D
  D -. only future authorized request .-> S[Shadow execution]
```

`AnalysisHandoffRequest` schema1 holds the original
`Arc<AnalysisComposition>` and `Arc<PayoffAuthoritySnapshot>`. It is request data,
not approval. `market_analysis::prepare_analysis_handoff(request, manifest,
original_vector, current_context)` returns an immutable privately constructed
`Arc<AnalysisHandoffSnapshot>`. Future consumers depend on the stable
`analysis_contracts::AnalysisHandoffPort` read-only trait rather than concrete
calculators or provider APIs. Both can retain the SAME interface object Arc.

| Port method | Meaning |
| --- | --- |
| request / source / payoff | Borrow exact original request and already computed source/payoff Arcs |
| settings | Borrow SAME complete immutable Settings from that original source |
| schema_version / policy_version | Version1 / analysis-economics-risk-v1 |
| assessed_at_us / expires_at_us | Delivery assessment after both retained assessments / earliest applicable ORIGINAL lease |
| requested_bytes | Conservative complete retained ownership/reserve under the caller's same8MiB remainder |
| entry_authority | Only NotGranted: analysis supplies no entry permission |
| risk_authority | Only RequiresIndependentAssessment: no Risk approval or veto has occurred |
| validate(original_request, manifest, vector, current_context) | Requalify exact request, full references/config/current owners/clocks/budget before current reuse |

NotGranted is the absence of analysis-owned permission, NOT a permanent Risk veto
against every candidate. A future final Decision may authorize entry only with
its own separately qualified Economics, Risk and execution authorities. Those
positive results are not fabricated, represented or accepted by this contract.
No getter converts this packet to an order or a final Decision.

## Missing and poor economics cannot be overridden

`NetEconomicsLimitation` is a negative-only classification supplied by future
Economics, NOT inferred by analysis from quantiles, direction or configured fees.
It is not stored as a completed evaluation in the request. The constant
`non_entry_requirement(limitation)` defines downstream compatibility:

| Externally supplied limitation | Required downstream non-entry outcome |
| --- | --- |
| Unavailable | WATCH or NO_TRADE |
| Insufficient | NO_TRADE |

There is no Sufficient/Ready/Approved/Enter variant, economic numeric result,
caller-controlled allow flag or actual decision engine here. The mapping imposes
a restriction; it does not emit the runtime's DecisionClass or act on a position.
Future Economics owns complete scenario-consistent net evaluation, its versioned
policy/threshold and evidence. Absence is never zero cost. Accepted predictive
admission, positive q50 or supporting book/flow cannot clear missing path/payoff/
cost gates or approve Risk. Valid upstream assessments remain unchanged and visible.

## Current authority and exact identity

Preparation/reuse share the same bounded pure validator. It verifies:

- Same full Settings pointer and exact input/section Arc graph. Source root,
  explanation input and thesis selection must agree. Root thesis/opportunity
  must be the same objects actually retained and validated by the explanation.
  A dropped invalid section cannot remain exposed through another root field.
- Existing `validate_explanation` checks actual native inputs, current owner
  validity/generation/watermarks, qualified thesis, opportunity/model/original
  vector, native scope, schema, horizon, chronology and existing section expiry.
  This reuses existing admission; no metric formula or predictor is duplicated.
- Existing payoff validation checks its original intent/current reference, when
  supplied. That intent must reference the SAME original analysis input Arc.
  Its terminal_state/terminal_reason are historical assessment diagnostics only,
  never substituted for the current root opportunity or economic approval.
- Root chronology follows the explanation; handoff construction follows root
  AND payoff assessment. Reuse additionally requires the caller's exact original
  request Arc and time no earlier than handoff construction.
- Delivery expiry is the minimum applicable original explanation/intent expiry.
  Preparation, fanout and reuse never renew either. No expiry exists only when
  neither original section has a positive current lease; this still grants no entry.

Failures return existing named InputReason values without repairing/relabeling
snapshots or modifying the original candidate. Future callers can retain old
immutable records as audit material but must validate before current consumption.
Fresh current-owner context must come from owners, not from the cached packet.

## Ownership and nonblocking behavior

The existing explanation validator recomputes/qualifies its ownership. Root
ownership must match checked explanation bytes plus root allocation; the public
root counter alone is never trusted. Payoff ownership, request/private snapshot
and4KiB handoff reserve are added with checked arithmetic under the SAME8MiB cap
and caller remainder. Shared leases may be conservatively double charged, never
truncated or given another module pool. Unaccounted root references are rejected
by exact graph checks. Only Arcs are shared, not copied source data or settings.

The production implementation has borrowed getters and bounded metadata/admission
validation. It performs no I/O, locks, waits, threads, growing queues, consumer
port invocation, model inference/training or canonical callback. Send+Sync alone
is thread safety, not a promise of nonblocking behavior for arbitrary future
implementations; future implementers must retain these bounded-read semantics.
Existing pipeline/backpressure/blocked-analysis proofs remain the valid reference.

Risk7 independently combines this entry proposal with current safety/session/
position data and may veto any candidate. Position protection must continue on
canonical updates even if no entry packet exists or analytics/observers fail.
Execution8 owns full costs, fills and later Shadow lifecycle. Only future final
Decision can request execution after ALL required independent authorities agree.
The old generic bool ports/core headers are untouched; their future7/8 adapter
must not replace these rich identity/provenance requirements with a bare bool.
The same decision pipeline must serve Shadow and any separately authorized future
live adapter; current live execution remains disabled.

[Exact scope](manifests/analysis-handoff.md),
[acceptance](../audits/analysis-handoff.md).
Next6.5.1 builds bounded artificial-clock delayed evaluation only; actual statistical
study6.0c/6.5 and predictive6.2.2 admission remain separate gated work.
