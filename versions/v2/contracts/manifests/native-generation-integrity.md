# Native generation integrity correction

2026-12-06. User authorizes bounded diagnosis/correction ONLY. No new live
validation, probe, connector, restart, replay or model admission is authorized.
Roadmap6.2.2 stays OPEN (55/56 Phase6,199/234 overall). The terminated native
study-1796571859487568000 and every earlier cohort remain immutable.

## Evidence and question

The run ended21:24:45 Europe/Madrid INCONCLUSIVE/Discontinuous with two common
valid test outcomes. Context epoch stayed1; consecutive paired feature epochs
changed from (1,7,66) to (1,9,70). Persistent producer loss ended at4. Observed
flow epochs were1,3,5,7,9. The receipt does not identify the transport cause of
each loss, or every reason for raw-book replacement. Do not blame the VPN.

Source paths identify distinct mechanisms: NativeOwner.finish increments on
every incomplete publication/unacknowledged loss; liquidity uses the canonical
raw-book generation; deep coverage below90% can request an adapter retirement
and replacement, rate limited to60s. A raw replacement is not proof of a socket
failure. Retain real same-generation predecessor checks and source epochs.

## Frozen implementation scope

Only runtime-service analysis_provider/owner.rs, its test-module registration,
and evidence_pipeline_worker.rs may change production behavior. Separate work
completion from actual applied/observed loss-overflow watermarks. A tiny
behavior-preserving forwarding seam may precede causal RED. No calculator,
canonical book, connector, metric, model, Settings schema/bytes/window/unit,
source-age or statistical policy change. All internal modules retain the SAME
complete applied Settings Arc; tests restore the original pilot snapshot.

New persistent loss is detected independently of acknowledgement. Clear raw
lineages on every unresolved real/unknown-loss turn, but advance a generation
once per observed loss boundary/episode. A later distinct loss must still
advance. Applied overflow movement is an explicit native-reset receipt, even
when loss was already acknowledged. Preparation-only deferral unpublishes
metadata without resetting lineages. Metadata-write contention remains
nonwaiting and fail-closed; cached source clocks never renew. Sampled Context
remains independent. No generic swallowing of loss or foreign Settings.

## Finite new-only TDD and exit

Prefix native_generation_integrity_; at most10 new cases, <=10s execution for
the entire group. Causal RED before semantic change; one GREEN group including
the wider new contract/negative controls. Cover repeated preparation deferral,
repeated pending loss, successive real boundaries, already-acknowledged loss,
unknown and late-applied overflow, held metadata write, raw-book predecessor
replacement, full Settings identity and no clock renewal. Existing test bodies
may compile but SHALL NOT execute. No provider access or empirical capture.

Owned offline build <=600s/1GiB target/jobs2/incrementalOFF. Remove target and
temporary duplicates after qualification; retain small receipts. No Release
deployment is needed because no new live run is authorized. Run scoped V2
architecture/units/OpenSpec/file/diff checks and independent read-only review.
Legacy runtime-stabilization scripts target V1 and do not authorize V1 tests.

Close only this correction with passing new proofs and an honest limitation
report. Preserve all-three-source-epoch dependence,128/128/500 counts, early
stop and all resource caps. Genuine raw replacements/losses can still make the
current statistical protocol inconclusive; do not relabel them to obtain PASS.
