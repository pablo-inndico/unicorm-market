# Baseline input contract and selection — 6.1.1–6.1.3

Status: APPROVED by the operator's explicit request2026-12-03 to continue these
three tasks after committing the completed book slice. Implementation only;
6.0c statistical study,6.1.4 estimators and6.3 service/model wiring remain separate.

## Touch set and reuse

Only new baseline contract/model/input/result/retention modules in analysis-contracts, new pure
admission/selection modules in market-analysis, their exports and new tests. Shared test-only
native fixture: versions/v2/fixtures/baseline-input.rs.
Documentation/roadmap/active specs record this scope. No runtime-core, collector,
normal/RPI reconstruction, existing feature formula, Settings schema, service,
TUI, recorder, dependency or socket change. Existing book selector is reused.

Select exactly section2A's six native readings: latest fast spread/depth imbalance,
fast/slow native realized volatility, executed-flow buy_sell_imbalance Ratio and
liquidity multi_level_ofi_quote signed quote from its latest book pair. B1 requires
its first four, C1 all six; B0 has no scalar predictors but still needs a usable
book/reference. Do not convert, annualize, rescale, integrate or recalculate.

The new input view retains immutable native ContextSnapshot/EvidenceSnapshot
Arcs, complete Settings Arcs and owner-supplied source stamps/region/window
lineage. Native legacy snapshots do NOT expose every generation/previous-pair
identity. Missing bindings remain MissingProvenance. Never relabel retained
history with the current socket generation. Future outer6.3 attachment must
supply actual causally observed owner stamps; this slice does not claim live
publication of metadata that the base does not currently expose.

## Contracts and acceptance

Closed six-slot namespace/formula/unit/scope schema; independently missing slots;
same COMPLETE Settings allocation; current source-specific generation/watermark;
publication/assessment clocks; distinct point/window/latest-pair semantics;
source quality and cross-source skew. Optional unsupported sections do not erase
independent valid readings; model-required failures reject that model.

Model/estimator/result contracts carry exact market/instrument/horizon/feature
and artifact/admission identities, earlier fit/calibration chronology, ordered
finite terminal quantiles and explicit inactive/advisory/available states. An
active result requires matching ACCEPTED admission. No fitting, forecast algorithm,
model selector setting, confidence, target/stop/time-to-hit or trading path.

One caller-supplied remaining allocation budget under the SAME8MiB overall
analysis cap includes retained full Settings/native inputs/book and fixed result
reserve. Bound metric/source lists before traversal. No I/O, locks, worker,
archive or new queue. The future outer owner subtracts its other retained work;
this is not another8MiB allowance for each module.

## Finite proof

New deterministic contract/admission/selection tests first RED then GREEN;
<=32 cases/group, artificial times, no external source or old approved test rerun.
One native-owner conformance fixture checks real ContextAggregator/evidence
publications with the actual supplied bindings. One owned offline target<=1GiB,
<=600s build, logs<=2MiB; scoped strictClippy/static guards/OpenSpec and compact
receipts, then remove owned artifacts. Rollback only removes these unused pure
exports; source processing and existing operator surfaces remain unchanged.
