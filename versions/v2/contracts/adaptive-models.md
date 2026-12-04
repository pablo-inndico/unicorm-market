# Adaptive periodic model lifecycle

2026-12-04. Version adaptive-periodic-ridge-v1. Operator-approved implementation;
SHADOW until an independent adaptive-procedure admission exists. This contract
does not admit a static-v1 result as evidence for a changing sequence of models.
Exact edit/proof scope: manifests/adaptive-models.md.

## Policy and complete identity

The SAME full SharedSettingsSnapshot Arc contains adaptive_model: enabled=false,
update_interval_us=1800000000,retention_us=7200000000,minimum_pairs=10. Schema11
appends these four canonical fields to schema10; unchanged defaults preserve
legacy schema/hash/bytes. CLOSED Apply remains mandatory. Defaults are project
screening parameters, not literature-optimal values; counts are not a guarantee
of independent information or sufficient statistical power.

One registry publication contains a complete immutable model, revision, parent,
full Settings, artifact content digest, training/calibration identity/times and
validity. An inference pins ONE model Arc. A late old-model result may finish
locally but cannot replace a current-epoch cache. Settings and model identity
remain separate; updating a model does not edit Settings or reopen the session.
External artifact loads retain their existing CLOSED wrapper. A separate internal
candidate-preparation path shares pure validation without forging SessionState.

## Causal data and fit

Reuse existing admitted six native fields/units. No new book/trade calculator.
Observe native context references at their truthful consumer time. Keep at most
4096 compact rows within retention; record omissions and generation invalidation.
An origin freezes features, provenance, midpoint and deadline=actual_origin+H.
Only an endpoint actually observed by that deadline can mature the row, with
receive age<=existing decision cadence. Later observations cannot repair it.
Invalid generation/route/Settings or reported loss censor pending labels.
No native/deep snapshot survives an observe call. The transient input loan is
limited to2MiB within the4MiB scratch/stack/transient reserve. Required context
watermarks must be exactly current before endpoint use; C1 origins additionally
require exactly current flow/liquidity watermarks. A post-inference clock rejects
predictions older than one decision cadence or issued at/after their deadline.
The training seal cannot precede any already observed consumer clock or lag
that clock by more than one decision cadence; a paused fit cannot redate old
inputs as fresh.

At a due training tick, use mature qualified rows only. Separate the earlier
128fit origins from128later calibration origins, purging fit intervals touching
the first calibration origin. Require strict endpoint/cutoff causality. Reuse
the existing standardized mean-loss ridge1 solver and native coefficient export;
no unit conversion or search. Residual quantiles use earlier calibration only,
then all parameters/residuals/content identity freeze. A finite rolling window
forgets old rows; this is periodic rolling ridge, not a claim to implement LASER
or recursive least squares. Cadence schedules work, not automatic promotion.

If no research-active model exists, a separately calibrated B0 reference serves
as SHADOW active. Freeze exactly one C1 candidate. Further due ticks coalesce
while that candidate is evaluated; never replace it before evidence matures.
The previous active remains retained for rollback/reference with bounded reader
leases; no operator rollback command is introduced. Inner prepared-artifact Arc
leases also consume version credit, even after estimator wrappers are released.

## Later paired screening and promotion

Freeze both models' predictions at the SAME subsequent qualified origin, AFTER
candidate sealing. Neither fit nor recalibrate either model on those comparison
outcomes. One pair per nonoverlapping H interval; same endpoint/outcome/provenance,
exact original parent/candidate identities and full Settings. Missing data is not
zero or a selectively omitted bad result; invalid intervals are counted/censored.

After minimum_pairs mature outcomes, require C1 mean pinball at least1% below
the active and empirical central80% coverage in75–85%. These are deterministic
screening controls only, NOT repeated95% significance tests or proof of alpha.
Do not emit a fresh ordinary confidence interval on every look. The whole fixed
adaptation/promotion procedure needs separate causal prequential evaluation,
matched fixed-reference comparison, serial-dependence treatment and real
statistical admission; technical screening does not create that authority.

Publish only after full numerical/causal/content checks and compare-and-swap of
exact parent and Settings. Busy cache, changed parent/Settings, expired candidate,
outstanding older rollback leases or budget refusal retain the active, without
waiting. Late model completion must not override newer authority. Keep at most
active/candidate/previous model objects; refuse publication while an older lease
would exceed that credit. No update-by-update inheritance of static acceptance.

## Integration and bounds

One optional learning thread consumes existing current immutable analysis cache
publications with try_lock, releases guards BEFORE labeling/fit/scoring, and never
blocks canonical/evidence/analysis producers. One running task, no pending job
queue or source/socket. Training policy/counters/model snapshots have their
own16MiB whole-owner budget including4096rows,scratch,stack and transient leases;
online model ownership is charged against the existing8MiB analysis lane.
Status publication is bounded and best effort, not a backpressure path. Known
cache/fence revocation censors pending learning intervals at actual observation
time, before still-pending intervals can mature; transient cache guard contention
and ordinary publication-only supersession do not fabricate source loss. The
driver observes the existing source generation and native loss epoch without a
new source API. Exact-current endpoints/features still require a qualified cache.
Turning the policy OFF retains model ownership credit until outer/inner leases
actually retire; an empty never-enabled registry adds no model reserve.

The existing ANALYSIS1 response adds optional lifecycle telemetry. Snapshot-only
TUI shows enabled/SHADOW/warming/training/evaluating/retained/promoted/fault,
active/candidate IDs, mature/pending/excluded rows, paired counts, last training/
next due and reason. No invented probability or numerical production range.
Typed Settings commands use the existing operator transport and CLOSED boundary;
new and old optional readers remain compatible. All UI text is English.

## Acceptance

New finite RED/GREEN proofs cover legacy policy roundtrip/no-op/Open lock, delayed
label boundaries/invalidations, causal fit/cal purge and shared numeric kernel,
future-only paired predictions, failed/no-data candidate retention, exact parent/
Settings CAS, stale model completion, bounded leases/memory, service/current-cache
joins, old optional-wire readers and wide/compact TUI. Reuse unchanged accepted
proofs, not test bodies. Independent review must separate technical lifecycle
success from missing real procedure-level admission. No live orders or Risk veto
override are possible here.


## Operator controls

Settings F11: `e` enabled, `c`15/30/60min update cadence, `r`2/4/8h retention,
`n`10/20/30 future pairs. `a` applies only while CLOSED. F10 book controls and
Ctrl+P public feed remain intact. Analysis [ / ] includes learning lifecycle.
The optional `assessment.metrics.learning` field is absent in legacy envelopes;
new readers accept absence and old JSON readers can ignore it. External fields
carry applied revision/fingerprint and lifecycle clock; mixed identity is refused.
No predictor protocol or extra transport is introduced.
