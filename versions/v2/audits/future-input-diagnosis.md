# SAMPLED_NATIVE_FutureInput diagnosis and repair (2026-12-07)

Run: `versions/v2/.runtime/native-studies/study-1796649620187513000` (sealed,
read-only). Stopped 2026-12-07T18:27:06.087534+01:00, 6m36s after the test phase
began. The deployed `sources.zip` matches the pre-repair working tree for every
file on the failing path.

## What the sealed evidence proves

- Terminal site: `research/sampled_worker.rs` turns ANY `driver.poll` error other
  than `Capacity`/`OutOfOrder` into `SAMPLED_NATIVE_<reason>` and ends the study.
  One rejected native read therefore ended a 112h campaign.
- The attribution receipt was lost: `failure()` appends `failure.json`, but
  `StudySink::append` only allowed origins/labels/models/header, and the error was
  discarded (`let _`). The run directory has no `failure.json`, so the exact
  sub-site (and the offending stamps) cannot be recovered from evidence.
- `reason()` maps `EvaluationError::ClockReversed` to `FutureInput` as well, so
  the outcome name could not distinguish a study-clock reversal from a
  future-stamped input.
- Not the cause: seal/phase boundary (seal 18:19:30, test start 18:20:30, the
  next test slot was 18:30:30); OS clock steps (`timed` applied only slews of
  <2ms every 16 min, last at 18:25:05, +36µs); Binance/local skew on the Context
  reference (over 2788 origins, calculation minus exchange event time is never
  below 210ms); RSS, disk or Settings (all within limits, unchanged).
- Per-field FutureInput already degrades: recorded origins carry it 24 times on
  `LiquidityPairChange` and 5 times on `ExecutedImbalance` (evidence fields,
  never the Context reference); those origins were still recorded.

Status 3.5s before the stop: last accepted native reference 18:27:00.336,
publications every ~5s, so the rejected read was most likely the next Context
publication. Which FutureInput check failed (capture clock order, publication
stamp order, or study-clock reversal) is NOT established; the next occurrence is
now attributable (see below).

## Repair (new-only TDD)

RED (4 new cases, `audits/evidence/future-input-diagnosis-2026-12-07/red.log`):
a Context publication whose exchange time leads local calculation returned
`Err(FutureInput)` (the exact terminal outcome); a publication stamped after the
reader's completion clock and a reader clock before the authority read did the
same; `failure.json` was refused with `STUDY_TABLE`.

GREEN (`green.log`):
- `sampled_driver.rs`: one future-stamped native read is excluded, never
  observed. Capture-level and authority-clock cases return `Ok(None)` after the
  existing conservative suspension; a study-level `FutureInput` rejection joins
  the existing Stale/InvalidBook/MissingInput suspension path. A real study-clock
  reversal still fails that suspension and stays terminal.
- `sampled_driver/intake.rs`: `future_input_excluded` counter and `last_fault`
  site (`AUTHORITY_CLOCK_AHEAD`, `NATIVE_CAPTURE_FUTURE_INPUT`,
  `STUDY_REFERENCE_FUTURE_INPUT`) in status and failure diagnostics.
- `sink.rs`: `failure.json` is an allowed table, so terminal receipts persist.

Causality is unchanged: the rejected publication is censored and never becomes
an origin or endpoint; no guard, threshold, count, window or Settings changed.
A persistent condition still ends the run through the unchanged 30s
`NATIVE_REFERENCE_UNAVAILABLE_30S` watchdog, and loop-top `CLOCK_REVERSED` stays.

## Follow-up: GenerationChanged (user decision 2026-12-07)

Only GenerationChanged was moved to single-read exclusion; MissingProvenance,
WrongSource and every other study rejection stay terminal. RED
(`generation-red.log`): a missed Context sample opens a new sampled series epoch
(`analysis_provider/sampled.rs` epoch increment) and the next publication ended
the study with `Err(GenerationChanged)`. So, before this change, ONE missed
Context sample in 112h ended the campaign. GREEN (`generation-green.log`): that
read is suspended/excluded and counted (`generation_changed_excluded`,
`last_fault=STUDY_REFERENCE_GENERATION_CHANGED`). The evaluator's existing
`censor()` clears its last reference (`forward_evaluation.rs:210`) and excludes
pending old-series labels, so the next read starts the new series. The excluded
read never becomes an origin or endpoint; old-series labels cannot mature on the
new series. A persistent condition still ends through the 30s watchdog. Crate run:
1235 pass; the 3 known failures plus `maximum_regular_file_export_...`, which
fails only under the parallel full run and passed alone earlier.

## Terminal-condition inventory (sampled/calendar study)

Truly terminal (kept): MISSING_STUDY_START, STUDY_RESOURCE_POLICY_MISMATCH,
SETTINGS_STARTUP_TIMEOUT, RUNTIME_RETIRED, APPLIED_SETTINGS_REPLACED,
CLOCK_REVERSED (loop top), SOURCE_UNAVAILABLE_30S,
NATIVE_REFERENCE_UNAVAILABLE_30S, NATIVE_ANCHOR_TIMEOUT, WrongScope (late
anchor), ForeignSettings, sink I/O/budget errors, study terminal states.
Supervisor (`control.py`): SERVICE_EXIT, worker-error.txt, DISK/SOURCE/LOG
limits, SETTINGS_FILE_CHANGED, UNEXPECTED_RAW_RECORDING, MISSING_NATIVE_STATUS,
ABSOLUTE_STUDY_LIMIT, operator stop, RSS policy.

Changed to degrade (same class as this failure): the three FutureInput sites
above.

Reported, not changed:
- Other study rejections still terminal via `SAMPLED_NATIVE_*`
  (WrongSource, MissingProvenance, UnsupportedSchema, ...), by user decision.
- `STUDY_HEARTBEAT_EXPIRED` in `control.py` also fires on `age<0`, i.e. a
  status stamp slightly ahead of the supervisor clock.
- Pre-existing, unrelated: 3 deterministic test failures on the deployed
  baseline (`c1_repair_native_raw_family_loss_...`, two `rpi_depth_owner
  pressure_spec`), clippy `len_without_is_empty` in `live_clock.rs`, five files
  over the length ratchet, and `check-v2-architecture.sh` needs `rg` on PATH.

6.2.2 stays OPEN 55/56 Phase 6, 199/234 overall. No capture was launched.
