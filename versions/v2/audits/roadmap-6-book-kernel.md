# Roadmap6 first code delivery: book-analysis kernels

Date: 2026-12-03. Branch: codex/integrate-top-account-observation.
Base tag: v1.0.0 / 44fa177a. Operator approved implementation this turn.

## Delivered and protected scope

6.0/6.0b and all eighteen 6.B0..6.B5 tasks are complete. Separate
`analysis-contracts` and `market-analysis` packages implement causal immutable
book admission, five calculators and pure cached composition. Source selection
reuses the existing full exact L1000 cache; no book/feed duplication or capture
pipeline rewrite. V1, normal book reconstruction and native evidence/observation
formulas are unchanged. Existing recorder/history policy is untouched.

| Owner | Implemented behavior |
| --- | --- |
| BookProfile | Quote depth by marginal/cumulative distance bands; exact-grid differences and shared bps helper; empty versus unsupported |
| BookImbalance | Marginal/cumulative Ratio from the same profile; empty denominator unavailable |
| BookStructure | Shared traversal concentration/price and interior spacing/missing ticks; no wall/intent claim |
| BookPersistence | At most16 absolute-price anchors/4096 compact samples, occupancy proxy, qualifying spans, coverage/readiness, expiry/capacity/source reset |
| BookRecovery | One prior deep lease, one linear matched-price merge/side, fixed-region depletion/progress/recovery bracket, deeper drop/over-recovery/censoring and explicit reanchor |
| BookAnalyzer | One immutable combined Arc cache, same Settings/source identity, expiry, brief-failure invalidation and old-job watermark/barrier |

Every owner retains the SAME complete SharedSettingsSnapshot Arc. The test checks
pointer identity across all five, not only matching values. No reduced internal
Settings DTO or duration accessor/conversion is introduced. Canonical measurement
aliases and shared scaling helper pass the unit guard. All new production files
are under300 lines. No predictor, Risk or execution behavior is activated.

## Settings compatibility

`candidate.book_analysis` contains the seven documented fields. Default is OFF;
the default candidate retains its literal V6 fingerprint. Any nondefault book
policy selects append-only V10: frozen V9 fields0..72 plus enabled/edges/cadence/
concentration/coverage/depletion/recovery at73..79, shared fnv1a64-v1 and a distinct
settings-v10 hash domain. V5-V9 load with the disabled default; V6-V9 bytes/hash
and old positioning/Slice-C values survive unchanged. No-op Apply returns the
same Arc/no extra save; failed persistence and OPEN edits preserve authority.
All band-vector capacities are included in exhaustive owned-byte accounting.

## Proofs actually executed

RED was observed before the new policy/API calculators existed; numeric edge
RED caught ratio-subtraction rounding and was fixed using grid differences.
Additional observed REDs catch reanchor and late-job revival after invalidation.
One foreign-object test fixture initially used different timestamps; it was
corrected to an equal cloned snapshot with a distinct allocation. Numeric Ratio
assertions use the documented tolerance rather than exact float equality.

- 29 pure contract/calculator/cache tests PASS on final source, local fixtures.
- 7 new Settings tests PASS on final source.
- One affected 27-test Settings ring PASS (includes the7); unchanged accepted
  workspace/source/load proofs were not replayed. Test fixture loading was then
  centralized for strict Clippy without editing any frozen fixture bytes.
- Strict Clippy for all targets of core/contracts/analysis PASS.
- New-file formatting/300-line ceiling, canonical-unit guard, stable-kernel/V1
  boundary guard and strict OpenSpec PASS.

The full-window1200-step tests use artificial clocks; persistence group0.10s,
recovery group0.03s in their measured receipts. These are test execution times,
not online latency qualification. No network/socket/live Binance test was run.

SDKROOT inherited a nonexistent MacOSX26.0 SDK. Validation uses the already
installed CommandLineTools SDK via per-command SDKROOT/DEVELOPER_DIR overrides;
no project/runtime workaround, installation or external permission was required.
Only one owned target, measured26812KiB; no raw data or dataset archive generated.
Compact final logs, RED receipts and source hashes:
[proofs](evidence/book-kernel-2026-12-03/proofs.json).

## Next exact frontier: 6.B6, then6.B7

6.B6 remains unchecked. Pure BookAnalysisSnapshot/BookAnalyzer cache is READY,
but not attached to runtime-service, operator transport or console. The current
TUI does not display new calculations or edit the new policy. Do not claim a
real-market analytical witness, old-reader transport proof or measured whole-lane
5ms/10ms/20ms/8MiB gate. Those belong to the attachment slice.

Next: default-disabled outer composition with one pending marker/running/cache,
actual native route/publication identity, same full Settings on Apply/session,
nonblocking old readers and aligned TUI/settings controls. Proposed transport
must preserve existing strict SNAPSHOT/observation framing; a separate typed
optional read/control endpoint may avoid importing analysis into the base or
breaking legacy readers. Document its narrow manifest before source edits.
Rejected/stale input must invalidate temporal owners; late old jobs must not
revive them. One scoped new-lane failure/latency/memory proof, no whole base rerun.

After6.B6, implement6.B7 predictor selection/schema and finite prospective family
hypotheses. Baseline B0/B1/C1 remains six inputs; model/admission interfaces and
fitting/study6.0c are not completed. No long statistical campaign is authorized.
