# Target / stop / timeout authority — 6.4.1

This is a checked intent and missing-authority interface above the frozen data
foundation. It SPECIFIES what future path/payoff/cost producers must establish.
It does not implement those producers, choose trading barriers, admit a new model
or change the active runtime/TUI. Technical completion of6.4.1 is not empirical
admission, execution approval or completion of all Roadmap6.

## Separate questions and owners

| Question | Authority required | Current result |
| --- | --- | --- |
| What hypothetical target/stop distances and deadline are being considered? | Versioned explicit intent tied to exact original input, side, valuation reference, full Settings and H | Checked non-executable BarrierIntent, if supplied/valid |
| Which barrier occurs first, or neither before the deadline? | Separately admitted compatible path/monitoring/ordering/censoring model | MissingPathAuthority; a terminal range only says TerminalRangeOnly |
| What is realized for each outcome, including timeout? | Conditional executable-payoff/fill authority, tied to that same intent and monitoring scope | MissingExecutablePayoff |
| What remains after complete costs? | Scenario-consistent execution economics, including the still missing components | MissingExecutionCosts, even if entry/exit fees are configured |

Three missing gates remain independent; no gate clears another. Target-first,
stop-first and timeout probabilities all require path authority. Price movement,
executable gross payoff, cost and net result are different quantities.

## Public interfaces

`BarrierRequest` is ordinary proposed input data: schema1, policy_version
`barrier-intent-v1`, exact `Arc<AnalysisInputView>`, explicit Long/Short side,
Midpoint ORIGIN VALUATION reference, positive finite target/stop distances in
native bps, typed elapsed-time horizon and explicit reference expiry in us.
It contains no terminal estimate, inferred trigger reference, fill, payoff,
probability, model selector or reduced Settings object.

`BarrierIntent::from_request(original_request, context)` is private-state checked
construction. It retains the EXACT request/input and SAME complete Settings Arcs.
The midpoint and source stamp are borrowed from the original native publication;
no midpoint, volatility, window or price conversion is calculated. Canonical
origin reference checks cover current instrument/route/validity/generation/exact
owner sequence, schema, full config pointer, native snapshot provenance/policy,
source clock ordering, freshness, book validity and represented region.
Other native metric families need not be usable for this point reference.

The configured H is the operation horizon, not a lookback. Original origin is
`request.input.assessed_at_us`; deadline is checked `origin + H`, subject to the
existing holding bound. Refreshed construction cannot change that origin or renew
the supplied expiry. Expiry must be after origin, not earlier than current use,
and no later than deadline, source freshness or existing profile lifetime. Exact
expiry equality is usable; the outcome deadline itself must remain in the future.
Long stops and Short targets must remain below10000bps to avoid nonpositive
implied valuation prices. This is a domain constraint, not a selected Risk limit.

`intent.validate(original_request, current_context)` repeats the SAME checks and
also rejects request-allocation replacement or time before intent construction.
Value equality, revision/hash equality or a copied request is not identity.
`request/settings/reference_source/origin_midpoint/origin_at_us/deadline_at_us/
expires_at_us/distance_unit/requested_bytes` expose only the original references
and checked metadata. The original market input remains immutable.

The constructor cannot certify WHY a caller chose its distances: arbitrary
numbers may have been selected from quantiles elsewhere. This interface only
excludes direct terminal-to-barrier construction; future selection needs explicit
policy/provenance review. Valid intent never grants target/stop forecast authority.

## Missing-authority report

`PayoffAuthoritySnapshot::assess(intent, terminal_range, manifest, original_vector,
context)` constructs ONLY `AnalysisState::Unavailable`. Private fields expose
immutable `PayoffGates { path, payoff, costs }` using the closed PayoffBlocker
vocabulary. There is NO public Ready flag, positive probability/payoff payload,
expected utility field, cost-complete input switch or conversion to an order.

- Without intent: path = MissingBarrierIntent.
- Valid intent without an available qualified range: path = MissingPathAuthority.
- A valid intent with a fully qualified terminal range: path = TerminalRangeOnly.
- Payoff = MissingExecutablePayoff and costs = MissingExecutionCosts in every case.

A supplied terminal range is checked through the EXISTING OpportunitySnapshot
validator, original vector/manifest and current owners. For available ranges,
its original input Arc/origin/H must match the supplied intent exactly. Missing
or incompatible provenance/config/time returns its named InputReason without
retaining a rejected candidate. An explicit unadmitted unavailable range remains
unadmitted. The report retains NO terminal/result/model/vector lease or numbers;
`terminal_state/terminal_reason` are assessment-time diagnostic facts only.
They must never be treated as a current forecast lease or payoff admission.

A valid explicit intent MAY be retained for audit, with its whole original input
charged. With no intent only the same complete Settings and small metadata remain.
`report.validate(expected_intent, context)` checks full Settings, assessment
chronology, capacity, exact retained intent and current intent validity. A report
without intent remains a numeric-free historical missing-authority diagnosis;
it cannot supply a currently available forecast. Expiry rejection neither observes
a timeout nor modifies an open position. Later Position Risk/Execution owns the
actual position lifecycle and its anchored orders; this is current analysis reuse.

## Bounded resources and current integration

Full native input/unique Settings leases, request policy String capacity, private
intent/report and4KiB scratch count under the SAME8MiB total and caller remaining
allowance. Borrowed terminal validation adds its already checked ownership to a
conservative peak requirement; it is released rather than retained by this report.
That conservative charge may reject capacity before the physical peak exceeds the
pool. No input depth is truncated. Even the small no-intent report must fit.

All checks are bounded by existing six-slot/native-family/source limits. There
is no I/O, lock, thread, queue, scheduler, history, fitting or canonical callback.
The existing runtime/cache/ANALYSIS1/TUI remains unchanged and correctly shows
unavailable predictive range. No new settings field or internal unit conversion.
Future approved consumers can use this stable typed boundary;6.4.1 does not attach
an unimplemented payoff calculator to the pipeline.

Normative first-passage definitions, limits and counterexamples:
[theory](../theory/payoff-authority.md).
[Scope](manifests/payoff-authority.md), [acceptance](../audits/payoff-authority.md).
Next6.4.2 pins later7/8 handoff;6.2.2 still requires6.5 and separately approved6.0c.
