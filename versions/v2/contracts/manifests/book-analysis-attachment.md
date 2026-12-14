# Book-analysis attachment manifest — 6.B6/6.B7

2026-12-03 operator explicitly authorized closing the six remaining tasks.
Reuse the accepted kernel tests by sealed source identity; no unchanged rerun.

## Scoped writes

- New `analysis-contracts` operator-only view/codec/edit and predictor-selection
  contracts; new tests only. No change to the five existing formula meanings.
- New `market-analysis` consumer selection and owned-byte accounting needed by
  the outer budget gate; targeted tests of these new behaviors only.
- New runtime-service `book_analysis` modules and optional feature wiring; thin
  startup/operator dispatch calls in main. No change to canonical event handlers,
  reconstruction, normal caches, existing SNAPSHOT wire or recorder workers.
- Add one O(1) readonly MarketSourceState accessor through existing book/Market/
  Session owners. Operator/source-validity checks need only scalar identity;
  they must not temporarily retain a third deep-book lease while analysis runs.
  This adds no state mutation, reconstruction, cache or source policy.
- New console book view/client controls and optional feature wiring; thin App
  state/navigation/draw/refresh calls. Existing Settings/session/Ctrl+P remain.
- The existing book-policy valid method is exposed read-only so bounded external
  edits validate against the actual fast window outside the runtime lock. No
  complete Settings cloning occurs under that lock. Existing main_spec fixtures
  only add the conditional analytical-cache argument; their proofs are not rerun.
- Editor tasks may enable the new additive feature alongside roadmap-5e.

## Authority and compatibility

Modules retain the SAME complete applied SharedSettingsSnapshot Arc. Session
locking, whole-candidate validation/persistence/no-op Apply remain existing
authorities. New operator DTOs are external read/control projections only,
never module configurations. Typed edits modify the existing staged candidate
while CLOSED; existing Apply publishes the complete snapshot. Policy changes
must not reconnect or truncate Binance capture.

The unified ANALYSIS/ANALYSIS_EDIT messages use the existing socket, separate from the strict
legacy SNAPSHOT/observation framing. Old readers never request it; new readers
show unsupported/unavailable against an old service without losing existing views.
Only the outer service imports concrete analysis. Runtime flag is default OFF.

## Nonblocking and finite proof

Protocol standard: ../analysis-channel.md. All future Roadmap6 sections use the
same versioned envelope/dispatcher; no additional per-module connections.

One background lane reads current canonical state with try_lock, dispatches only
the latest eligible revision, owns one running calculation and one cached result.
No canonical callback waits for it. Cache reads/writes use try_lock. UI transport
has an independent bounded request deadline and byte limit. Source/generation/
Settings identity and freshness are checked before serving/predictor selection.
Time overruns discard analytical output, preserving upstream progress and known causal samples; suppressed late revisions cannot revive as duplicates. Resource rejection drops the owner before deadline handling.
All retained state, leases and worker stack count toward the same8MiB gate.

New local RED/GREEN tests only; one new-lane combined timing/memory/fault proof
with artificial sources and blocked observers, bounded20s parent. No Binance
capture or previous workspace/load campaign. One owned target<=1GiB and offline
build<=600s; seal compact receipts and remove owned artifacts afterward.

Predictor port is a typed consumer of the SAME cached publication. It grants no
prediction/model/trading admission; B0/B1/C1 stays unchanged. Five sequential
future-family hypotheses and separate finite study approval are documented.
