# Target / stop / timeout authority — 6.4.1 acceptance

2026-12-03. **6.4.1 CLOSED**. This delivery SPECIFIES and checks non-executable
barrier intent and missing first-passage/payoff/cost authority. It does not produce
first-hit probabilities or trade economics. Broader Roadmap6 stays OPEN.

## Business result and boundaries

| What is supplied | What can be claimed |
| --- | --- |
| Explicit target/stop distances and H | A versioned hypothetical intent with exact input/Settings/reference/deadline, if current checks pass |
| Accepted terminal center/q10/q50/q90 | TerminalRangeOnly; no target-first/stop-first/timeout chance |
| Configured entry/exit fees | Partial known settings, not complete executable-cost authority |
| Observed historical path/extrema | At most a realized observation under declared scope, not predictive admission |
| Missing trajectory/fill/cost producer | Independently named unavailable gate; no number/neutral fallback |

The existing data foundation and service/TUI continue as before. No active
barriers, path model, endpoint-to-hit conversion, conditional timeout value,
expected utility, Risk action, order, new source or archived market history is
introduced. Future selection/probability/economics needs its own authority.

```mermaid
flowchart LR
  I[Explicit intent / original input / SAME full Settings] --> V[Current source / identity / H / expiry / budget checks]
  T[Existing terminal range] --> Q[Existing opportunity validator / endpoint-only]
  V --> G[Private unavailable authority report]
  Q --> G
  G --> P[Path authority MISSING]
  G --> E[Executable payoff MISSING]
  G --> C[Complete execution costs MISSING]
```

New source is limited to analysis-contracts/src/payoff.rs and payoff/reference.rs,
payoff/validation.rs plus lib export. New consumer tests live under market-analysis
payoff_authority.rs/payoff_limits.rs/payoff_common. Native/model fixtures are reused
read-only; no old tests are included/executed by the new test targets. No existing
production body, native formula, module owner, Settings, dependency, service,
composition/cache/TUI, socket or wire is edited. New modules remain below300 lines.

The immutable checked intent retains the EXACT request/input and SAME complete
Settings Arcs and borrows the original native midpoint/source. It checks current
reference authority, finite geometry/domain, version, H, original checked deadline
and separately bounded source expiry at construction AND reuse. Publication
expiry does not observe a timeout or control an open-position lifecycle. Arbitrary
caller distance choice is not a proven source-selection policy.

The private report is unavailable-only, with three independent missing-authority
gates. Accepted terminal validation reuses OpportunitySnapshot and exact original
input/vector/manifest rules. No terminal value/model lease is retained; original
assessment status/reason is diagnostic only. Full valid intent/input retention,
unique full Settings/metadata and4KiB scratch count against the caller remainder
of the SAME8MiB pool; borrowed terminal validation has a conservative combined-peak
check. Oversized requests fail rather than truncating source coverage.

## Finite TDD and review

Initial missing-API RED preceded implementation. Ten new contract cases passed,
then three NEW wider boundary/limit cases; no old suite ran:

1. Exact request/input/full Settings/source borrowing and configured H.
2. Nonfinite/nonpositive geometry, side-specific positive-price domain and version/H.
3. Equal-valued but different Settings/request allocations rejected.
4. Current generation/watermark/validity, chronology and source expiry.
5. Deadline/expiry remain original; source expiry cannot be extended.
6. Valid admitted terminal quantiles leave path/payoff/cost unavailable and retain
   no additional terminal lease.
7. Missing intent/model and configured fees leave independent gates missing.
8. Wrong original terminal bundle rejects; NotAdmitted remains explicit.
9. Even small unavailable reports respect capacity; cached intent cannot be replaced.
10. One finite new-contract-only ownership/timing cohort.
11. Same-endpoint/same-extrema different first-order witness paths.
12. Checked deadline overflow and causal reference-clock mutation rejected.
13. Equal-content but different original input Arc cannot mix intent and range.

One128-turn debug new-contract cohort: p50 7us/p95 15us/p99 35us/max44us,
wall1173us, maximum requested8247B. Original input and terminal Arc counts remain
unchanged after turns. This is a synthetic contract measurement, not live runtime,
full-process RSS, path-estimation accuracy or empirical model admission. The
helper was mechanically extracted after the initial GREEN; its only parameter
cleanup reads H from the same full Settings. The cohort was not rerun.

Read-only auditor Pauli recommended the minimal unavailable-only boundary and
reviewed the implemented source. Result: **no actionable findings**; no edits,
independent tests or broad foundation review. Future path model types were kept
out. The theory references primary MIT first-hitting/stopping-time notes and SEC
trigger/fill semantics solely for definitions/limits; no Brownian assumption,
exchange rule or proprietary institutional strategy is inferred.

## Quality, cleanup and continuation

Scoped strict Clippy, pure/default and operator-wire consumer compilation,
format/new production ceilings, architecture/measurement/V1/stable-kernel and
new-module nonwait checks pass. Existing global file-length debt is unchanged:
referenceworker302, runtime main316, console tui560. Reuse the prior accepted
receipt/unchanged source hashes; no unrelated rewrite or guard relaxation.
A narrow test-only duplicate_mod allowance preserves accepted private fixture
visibility without editing those old fixtures; production guards remain intact.
Strict OpenSpec and whitespace pass. Compact source-bound
[receipts](evidence/payoff-authority-2026-12-03/proofs.json) are retained; only the
owned target/temp logs are removed. Prior work/data/evidence is preserved.
No commit/tag requested or created.

[Contract](../contracts/payoff-authority.md), [theory](../theory/payoff-authority.md),
[scope](../contracts/manifests/payoff-authority.md).
Next6.4.2 pins later7/8 handoff: positive direction cannot overcome missing or poor
net economics. No cost engine, Risk veto, sizing, Decision or execution is added
in6.4.1.6.2.2 remains behind6.5 and separately UNAPPROVED6.0c study.
No6.4.1 blocker remains; broader Roadmap6 stays OPEN.
