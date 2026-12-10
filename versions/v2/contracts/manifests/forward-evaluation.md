# Forward evaluation — exact 6.5.1 scope

Authorized: compact temporal evaluation with artificial clocks, TDD, SAME full
Settings, no runtime blocking/base rewrite/accepted-suite replay. Start186/226.
This technical module does not start the separately unapproved6.0c/6.5.2 study.

Add analysis-contracts/evaluation.rs and pure market-analysis/forward_evaluation
modules, with lib exports only. Reuse native input admission and PreparedBaseline
validation; no source/formula/Settings/dependency/service/cache/TUI/wire change.
Keep full Settings Arc. Caller supplies canonical UnixMicros; no clock reads,
sleeps, I/O, workers, callbacks or canonical scheduling. No fitted model is built.

Freeze nonoverlapping half-open fit/calibration/test windows in one plan. A label
interval touching/crossing its role's end is explicitly purged. Test intervals
also purge overlap/touch with the previous retained test interval. Origins and
optional test-only quantiles cannot be backfilled/replaced. One optional prepared
artifact is pinned after calibration, with its exact full Settings and earlier
fit/calibration ranges; no admission is fabricated and no inference is added.

Observe qualified native context references using existing admission and exact
current watermark. Preserve event/receive/publication/evaluator-observation clocks.
Latest eligible endpoint must have been seen by origin+H and be no older than
the Settings-derived decision cadence at that deadline. At deadline equality a
sample may qualify; after it, finalize prior candidates FIRST. Late/backdated
samples never repair labels. Observed source loss, changed route/generation or
incompatible identity explicitly exclude pending intervals. No interpolation.
Endpoint labels are not continuous-path or first-passage observations.

Outcome and quantile/interval scores follow layer-plan section2A. Score failure
does not erase a valid outcome. Read-only stage-labelled rows are exposed only
after actual evaluator-clock maturity; no caller's future read clock bypasses it.
No future label/model cutoff enters predictor input. This cannot produce an
AdmissionIdentity, trading permission, Risk result or study acceptance.

<=4096 compact rows, <=16MiB whole evaluator peak including full Settings,
prepared model and transient native admission/leases. Borrow outputs, no growing
history/raw archive. Capacity stops registration, not existing maturation. No
silent eviction. Online8MiB and existing hot path are unchanged. One finite
<=128-turn new-boundary timing/ownership cohort, <=32 cases/group and <=5s/group;
RED -> GREEN -> new affected ring. Reuse prior source/runtime/load proofs.

One owned /tmp/unicorm-forward-target<=1GiB/offline build<=600s; receipts<=2MiB.
Clean owned artifacts after sealing. Scope strict Clippy/format/new ceilings,
architecture/units/V1/kernel/nonwait, consumer compile-only, strict OpenSpec and
read-only independent review. Update roadmap/tasks/design/README/audit/RESUME.
Next6.5.2 remains approval-gated;6.5.3 is subsequent technical qualification.
