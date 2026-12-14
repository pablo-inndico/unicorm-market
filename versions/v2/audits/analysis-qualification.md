# New analytical boundary — 6.5.3 acceptance

2026-12-03. **6.5.3 CLOSED.** Compatibility, consumer failure isolation and
bounded timing/ownership are qualified at the new cache→handoff/research joins.
The product source remains unchanged. This is technical acceptance;6.5.2's
real-data attempt stays INCONCLUSIVE and broaderRoadmap6 stays OPEN.

```mermaid
flowchart LR
  N[Existing native owners / SAME full Settings] --> W[Existing online worker]
  W --> C[Same current immutable cache]
  C --> U[Existing ANALYSIS1 / observer]
  C --> H[Checked payoff / Economics-Risk handoff]
  H --> B[Blocked or refused consumer / isolated]
  C --> R[Independent compact research consumer /16MiB]
```

## Results

| Requirement | Evidence/result |
| --- | --- |
| Compatibility | Accepted6.3.3 wire/Settings/operator cases reused; new real combined path keeps the same current Arc/fence/envelope despite downstream refusal |
| Same complete Settings | Exact original Arcs through native cache/payoff/handoff/two trait consumers/study; no projected internal config |
| Consumer isolation |16current native/cache publications continue while an old immutable handoff consumer waits; contended cache recovers without partial commit/orphaned root |
| Timing |128new L2 turns: native+worker p95=114us,p99=129us,max151us; observer+codec roundtrip p95=354us; downstream p95=107us |
| Logical memory | Joined online2995458B<8MiB; research8423052B<16MiB |
| Requested heap |128consumer lifetimes:1046668B baseline==final; extra peak6260716B<9000948B conservative downstream ledger; all request/handoff Weak leases expire |
| Test execution bounds |9new Rust cases;2new Python process-guard cases, including100ms blocked child kill/reap |

The outer timing includes native fixture advancement plus the whole worker call,
so it is a conservative worker upper bound. The raw receipt's worker_* labels
were over-specific and are explicitly corrected by the retained measurement
note/source labels; the cohort was not rerun. Observer timing includes encode,
decode and round-trip assertions, not isolated projection/TUI. A separate new
test proves actual worker current/p50/p95/p99/max forwarding and invariance under
consumer work. Dispatch ages7–19/23us are INJECTED artificial-clock values, not
observed OS scheduling delay. No fresh L1000/live/general host SLA is claimed.

Requested heap counts caller-visible successful System layouts/reallocation,
including existing live counts when resetting peak. Failed resize leaves old
ownership intact. Stacks, allocator-internal transient overlap/fragmentation/RSS
are NOT measured; reserves remain conservative ledger facts. The baseline world
is retained during downstream cycling so freeing the fixture cannot hide leaks.
No repeated statistical fit, raw history, capture or native input accumulation.

## Source-bound reuse and finite TDD

The new fixture compiles ACTUAL accepted modules through the dependency library;
no old test target runs. Its lock retains all187 existing package entries exactly.
The reuse ledger binds11 accepted receipts and190 current code/fixture files.
All27 latest6.3.3 and16latest6.5.2 code/fixture hashes match. Older changed cache/
main/attachment consumers are reconciled to the newer receipt and its specific
accepted compatibility/current-authority cases; a hash match alone is not a new
behavioral test.500canonical/500supervision blocked-analysis, source/L1000 kernels,
old-reader/optional/absent-section handling and algorithms are reused unchanged.

Nine new Rust characterization/resource cases pass first, without requiring a
product change. Five joined cases, one bounded128-turn latency case, two isolated
allocator cases and one telemetry isolation case cover the previously absent
joins. Native groups finish0.02–0.10s. A missing-module RED then two GREEN process cases qualify
the only new executable helper, the owned process-group guard(0.131s group).

Read-only Pauli review required a parent-process bound for held-lock/join failure.
The original actual wrapper had120s compile+test timeout. A new10s runner kills
its owned process group and allows2s draining/reaping. Its timeout branch is
proved with a new artificial blocked child; application to existing Rust binary
was --list ONLY, not replay. The review also clarified timing labels, injected
dispatch age and codec scope. Final review confirms these limits, no allocator
defect and **no actionable residual findings within scope**. No auditor edits,
independent tests or broad foundation audit.

## Quality and continuation

Strict new-fixture all-target Clippy, source format/ceilings, V2 measurement/
architecture/analysis nonwait/V1/kernel guards, strict OpenSpec and whitespace
pass. Existing unrelated global ceilings remain unchanged. No product source,
Settings, manifest dependency, native owner, service/cache/TUI/wire or prior test
body was edited. No live connection, socket bind, model fitting, study campaign,
commit or tag. FrozenV1 is untouched.

Compact source-bound [receipts](evidence/analysis-qualification-2026-12-03/proofs.json)
are retained; owned target/log/temp artifacts are cleaned after sealing. Existing
runtime data/archives/global caches/previous work and accepted proofs stay intact.
Next6.6 is a separate review. The authentic128fit/128calibration/500held-out cohort
and frozen comparison remain the empirical gap;6.2.2 is not admitted and Risk7/
Economics8 stay gated. No6.5.3 blocker remains; no whole-phase closure is claimed.

[Qualification contract](../contracts/analysis-qualification.md),
[exact scope](../contracts/manifests/analysis-qualification.md).
