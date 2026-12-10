# Baseline contracts/admission/selection — 6.1.1–6.1.3

2026-12-03: the three authorized tasks are CLOSED. Source contracts:
../contracts/baseline-input-selection.md; narrow manifest:
../contracts/manifests/baseline-input-selection.md. The earlier book slice remains
24/24. Broader Roadmap6,6.1.4 estimators and statistical6.0c remain OPEN.

## Delivered

```mermaid
flowchart LR
  Native[Existing context / executed flow / liquidity] --> Input[One immutable AnalysisInputView]
  Book[Existing optional book publication] --> Input
  Settings[Same COMPLETE Settings Arc] --> Input
  Input --> Admission[Independent causal six-slot admission]
  Admission --> Selection[Exact B0 / B1 / C1 feature selection]
  Current[Current source-local watermarks / clock / remaining budget] --> Admission
  Current --> Selection
  Selection --> Port[EstimatorPort contract / original input Arc]
  Port -. algorithm is NEXT6.1.4 .-> Result[Versioned result / model / admission identity]
```

No new feature formula, unit conversion, source, collector, reconstruction,
Settings field/schema, service worker, operator command, TUI or socket. The current
book operator surface and cached-Arc selection are preserved. The new interface
is pure code above the base; it is not a newly running predictor/data service.

| Task | Accepted scope |
|---|---|
| 6.1.1 | Versioned native input/schema, model/manifest/admission/result contracts; Send+Sync estimator port; exact original request/output Arc binding; finite ordered terminal ranges and unavailable states |
| 6.1.2 | Actual source-specific clocks/generation/watermarks, same full Settings, native quality/readiness/coverage, missing lineage and memory gates; independent failures remain local |
| 6.1.3 | Exact unchanged book selector reused; x1–x6 native selection; B1 four required fields, C1 six, B0 reference without scalar predictors; current authority/freshness recheck and total required-source skew |

x1/x2 are latest fast spread/depth imbalance; x3/x4 are native fast/slow realized
volatility; x5 is executed buy/sell Ratio; x6 is the latest pair's signed quote
liquidity change. No rescaling to H, rolling integration, event-exact OFI or extra
book-family scalar enters the frozen experiment. Measurement window and quality
lookback are separate; x6's measurement window is0 with its predecessor identity.

## Qualification and limits

20 NEW checks accepted:7 contract/result/port,12 admission/selection/budget and1
native-owner conformance. They run only local/artificial-clock fixtures. Baseline
API absence supplied initial RED; scoped auditor regressions and original-request
signature supplied additional REDs. Accepted base/book/Settings/live/recorder
suites were not executed. Strict all-target Clippy compiled the two affected
packages including test targets; the actual production book-lane/projection
fixture was additionally type-checked for compatibility, not executed again.

The final native fixture ran721 samples through existing ContextAggregator,
ExecutedFlowCalculator and LiquidityDynamicsCalculator and selected the EXACT
native values/Arcs. It used an explicitly declared actual two-level region and a
witnessed single source epoch, not a fake L1000 claim. It finished in12183us;
requested retained bytes including the32KiB reserve were38203. This is a finite
conformance result, not an online latency/RSS claim or a Binance connectivity
proof. The initial synthetic first delta incorrectly skipped snapshot overlap;
correcting the FIXTURE made it pass. No canonical code was changed for that failure.

Bounded ownership counts complete distinct Settings allocations, native contexts,
all evidence families/metric capacities (including unselected families), optional
book output, source/pair stamps and32KiB selection/scratch reserve. The caller
supplies the remainder of the SAME overall8MiB analysis budget. Six slots/three
source roles/<=64 metrics per family bound traversal. No I/O, locks, queues,
workers or history archives were added. Owned offline target stayed below1GiB
and is removed after compact evidence sealing. Source files are each<300 lines.

Read-only independent auditor Pauli identified four issues: estimate-bearing
ADVISORY bypass, invalid predecessor clocks, rejected-context skew contamination,
and missing combined required-source skew. Focused RED/GREEN tests pin all four;
the reviewer confirmed resolution. A fifth issue in the added result binding
was also fixed: validation now receives the ORIGINAL estimator request and
requires Arc::ptr_eq, so a different otherwise valid vector cannot replace it.
Its interface RED/GREEN and read-only confirmation are recorded.

Final static gates: scoped formatting/file ceiling, canonical units, V1/filesystem
and stable-kernel/dependency boundaries, strict active OpenSpec, source-touch and
whitespace checks. No V1/base/collector/formula/service/TUI implementation edits.
The correction to Settings documentation removes stale claims about display-depth
reconnects and pending book attachment; behavior itself was already accepted.

## Native metadata is not invented

Legacy ContextSnapshot/EvidenceSnapshot omit some generation and previous-pair
identities. These new contracts REQUIRE real owner-issued bindings. Unknown
window epoch or predecessor stays MissingProvenance and its dependent model
unavailable. Never attach today's socket epoch to older retained observations.
Outer6.3 wiring will supply actual bindings or keep this reason explicit; this
slice does not claim that metadata is already being published live. This requires
a narrow future read binding, not rebuilding collection or adding a source.

## Exact continuation

Proceed to6.1.4: pure replaceable B0/B1/C1 algorithms and bounded immutable artifact
loading under their own finite TDD manifest. Keep source-native units and full
Settings/input identity. Actual fitting/calibration/study still needs explicit
6.0c numeric/chronology/time/memory approval.6.1.5 thesis, later explanations/
forward evaluation and admitted opportunity follow their existing dependencies.
Future outer integration extends the current ONE worker/cache/ANALYSIS1 channel;
no second connection or per-feature poller. No active forecast, confidence,
profit/TP/SL/timeout estimate, Risk/execution or trading authority was activated.

Proofs/source hashes/compact logs: evidence/baseline-input-2026-12-03/proofs.json.
The17 prior-work commits and the additional small implementation commits are
separated; all subjects are conventional English without scopes. No push/tag move.
