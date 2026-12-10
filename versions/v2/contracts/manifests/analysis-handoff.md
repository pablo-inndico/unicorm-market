# Analysis delivery to Economics and Risk — 6.4.2 exact scope

Operator authorizes completing the6.4.2 contract with TDD, SAME complete Settings,
nonblocking runtime, no base rewrite/old approved suites. Dependency6.4.1 CLOSED;
OpenSpec starts185/226. This pins future7/8 handoff, NOT their implementations.

## Additive modules only

New analysis-contracts/handoff.rs defines the original request (existing
AnalysisComposition and PayoffAuthoritySnapshot Arcs), one read-only Send+Sync
input-view port shared by future Economics and Risk, fixed schema/policy, explicit
NotGranted entry authority and RequiresIndependentAssessment Risk status. No
positive Ready/Approved/Enter state, risk boolean or economic numeric payload.
A negative-only Economics limitation vocabulary (Unavailable/Insufficient) pins
WATCH-or-NO_TRADE / NO_TRADE downstream compatibility requirements. These are
restrictions, NOT a final Decision, an engine-calculated result or a Risk veto.
A favorable thesis/terminal range cannot override them. Unknown/nonpositive or
poor economics cannot be silently promoted; future complete economics and Risk
need their own versioned qualified outputs and exact lineage, not a new bool.

New pure market-analysis/handoff module provides checked immutable implementation
and preparation/reuse. Reuse existing explanation/thesis/opportunity/current-input
validators and PayoffAuthoritySnapshot validation. The EXACT original request,
source, input and sections/full Settings Arcs remain referenced. Check composition
root/schema/config/section identities, current source clocks, source/intent expiry,
H and original model/vector, plus payoff intent input identity if supplied. The
payoff's assessment-time terminal diagnostics do NOT become current opportunity
or economic admission. No market value/sign/fee/utility/target is recomputed.
No existing production body changes; lib exports only.

One stable interface object is fanout input to both future consumers. No consumer
callback/port, collector, model worker, queue, socket, service/cache/TUI/wire,
Settings, operational behavior or old test is added/rewritten. Risk7 still owns
independent vetoes/continuous protection; Execution8 owns complete non-overlapping
costs/fills; only future final Decision can request Shadow. Analysis never grants
entry, sizes a trade, creates an order, or slows position supervision. Existing
core bool ports remain unchanged; future7/8 adaptation must preserve these richer
versioned input/provenance semantics, not infer them from a bare bool.

## Finite proof and resource budget

New market-analysis tests and helper reuse accepted synthetic fixtures read-only
without executing their suites. Initial missing-API/semantic RED -> GREEN plus
bounded new compatibility cases for favorable evidence with missing/insufficient
net economics, original identity/current source/expiry/version/bytes, mismatched
sections and two fake consumers sharing SAME full Settings/object. No Risk rule,
positive approval, fee model, fit, statistical study or source campaign.

<=32cases/group; one <=128turn20s pure new-boundary cohort with no retained turn
history. Reuse valid old pipeline/backpressure/isolation evidence; no unchanged
runtime/source/load/workspace/old proof execution. Full original leases and
validated metadata/scratch are charged inside existing8MiB/caller remainder;
no per-module pool or trust in a public byte counter. Conservative double charge
of shared leases may refuse capacity, never truncate input. New modules<300lines.
Owned /tmp/unicorm-handoff-target<=1GiB/build<=600s, receipts<=2MiB; clean owned
artifacts after sealing. Scoped strict Clippy/format/ceilings, static architecture/
units/V1/nonwait, feature compile-only, strict OpenSpec and read-only audit.
Canonical roadmap/tasks/design/README, public contract/audit/RESUME updated.
6.5.1 delayed scoring is NEXT after closure;6.2.2/6.5 study/6.0c and7/8 stay gated.
