# V2 Product Roadmap

### Current work order — level map and conviction-managed position (approved 2026-12-14, in progress)

2026-12-14 operator request: replace the case-by-case shadow rules with one
method. OpenSpec change `level-map-conviction`. Phase: V2-6 measurement with
the V2-7 exit-management shape (two-layer-edge plan E2/E3, R5) in Shadow
only. Dependency order: `operation-settings` sections `level_map`,
`evidence`, `conviction`, `exposure` -> `direction-host::bands` pulled depth
-> `direction-host::level_map` -> `direction-host::evidence` ->
`direction-host::conviction` -> record and status -> `entry-flow::exposure`
-> journal rows -> console -> Shadow run -> ridge model (task 4.1). Exit gate:
specs GREEN; defaults fixed on 2026-12-14 before any run; on later days the
exposure manager's net USDT per day, win share and worst trade reported
against the supervisor rules on the same days. Deferred: fitted weights until
4.1 passes walk-forward, Risk rule changes, fusion, live execution. Size:
`exposure.cap_quote` 500 USDT notional with leverage included, chosen by the
conviction (operator, 2026-12-14 22:26). Added the same day after the first
runs: `entry-flow::activity` (room gate), day memory, no-trade band, families
in the conviction, `evidence.log`. Task 4.1, walk-forward weights: new crate
`conviction-fit` (pure fitting in its library, record reading in its binary);
features = family z-means and family x expansion; target = forward mid return
over 5 min in bps; ridge with lambda chosen on the last training day; folds
train on days before D and test on D; the fitted weights replace equal family
weights only if their out-of-sample rank correlation and cost-aware result beat
equal weights on every test day; artifact versioned with a manifest.
Task 4.0a (operator, 2026-12-16): `direction-host::resting_depth`, totals of
the depth at rest, added and withdrawn near the midpoint, because the level
map has no floor at a new low. Written to `evidence.log` only, outside the
conviction. Exit gate: specs GREEN and weeks of recording; any use in a
decision is deferred until collisions of later days support it.
Task 4.0c (operator, 2026-12-16): `direction-host::forced_closes`, size and
number of the forced closes the venue published per side, added to the same
`evidence.log` line and to nothing that decides. Depends on 4.0a. Exit gate:
specs GREEN and weeks of recording; use in a decision deferred the same way.

### Current work order — channel-aware entry in the main flow (approved 2026-12-13, implemented, run pending)

2026-12-13 operator request: use local 10 min channels inside the existing
decision flow, so fusion and Risk decide, with a maker entry at the edges, and
let edge pressure shape the target. OpenSpec change `channel-aware-entry`.
Phase: V2-6 measurement with its Shadow integration. Dependency order:
`operation-settings` `channel` section -> `entry-signals` `channel_edge` piece ->
`entry-flow::structure` channel levels -> `entry-flow::chain` entry-leg rule ->
`execution-port` Shadow resting state -> `flow-report` split -> measurement run.
Exit gate: specs GREEN, fusion and Risk rules unchanged, defaults fixed before
the run, and the validation gate in the change design reported. Deferred: any
change to the fusion rule, Risk rules, frozen contracts, the general Settings
schema and live execution. Tasks 1.1–1.7 are implemented with specs; 1.8, the
measurement run with `channel.enabled = true`, is pending. Operator decision
2026-12-13: no fixed ratio for rebounds; a net target of at least 0.2 USD, and
Entry Risk's `NetUtility` with the rebounds' own measured frequencies decides.
Duration is free: a position closes at its target or stop, in seconds or
minutes.

### Current work order — zone absorption (approved 2026-12-13, implemented, run pending)

OpenSpec change `zone-absorption`. Depends on `steady-direction-signals`.
While the price visits a band the host measures how fast aggressors push into
it and how much of what they take is put back (refill ratio); each band keeps
the share it replaced, the zone map reports it, and under
`zones.refill_strength` (off by default) it weighs zone heat. Records move to
`direction-record-v4`; `v2-flow-report` prints ZONE TOUCHES. Exit gate: a clean
run of about 24 hours whose ZONE TOUCHES show refilled bands under a strong push
rejected clearly more often than draining ones, then the operator decides on
the key. Deferred: any vote from the reading, fusion, Risk, the entry flow and
live execution.

### Current work order — steady direction signals (approved 2026-12-13, implemented, run pending)

OpenSpec change `steady-direction-signals`. Depends on `channel-aware-entry`.
The ten-minute votes are held while their reading keeps its sign
(`fusion.hold_slow_votes`, off by default), and the channel is read along its
slope and not faded when it leans. Exit gate: a run with both on, untouched for
about 24 hours, whose fusion paths beat the clock control after costs. Deferred:
any change to fusion, Risk, the entry flow and live execution.

### Current work order — QA audit of unified entry measurement and Shadow

2026-12-12 review on `qa` at `f9c2611`. OpenSpec `unify-entry-flow` tasks
7.22–7.28 govern the follow-up. Phase boundary is V2-6 measurement with its
existing Shadow-only integration. Work order is instrument and applied
Settings scope, then freshness and ordering, then durable lifecycle and
route-net economics, then bounded storage and verified reporting. The
proposal, design and acceptance scenarios explain the failure and proof
at each step.

Exit requires targeted TDD, restart and fault checks, a bounded integrated
Shadow proof, and measured lag, drops and memory with the optional lane
on and off. Keep acquisition and canonical ownership, the full applied
Settings snapshot, existing Risk veto, and declared measurement-only
boundary. Defer new captures, signal tuning, frozen contracts, standalone
shadow retirement and live execution. QA implemented scoped Settings, receive-clock freshness, atomic Shadow transitions,
single-plan economics, bounded derived stores and verified reporting. The offline
7.28 workload records canonical and secondary drops separately and proves the
stop survives a blocked writer. The local proof and its limits are recorded in
[the change design](../changes/unify-entry-flow/design.md#qa-implementation-and-evidence).
Global guard clearance is pending: the public-unit violations predate this change
and the historical V1 tree required by the 5E guard is absent from the QA checkout.
Statistical 6.2.2 remains open.

### Current work order — unified entry flow: one intake, direction in the main flow (A0 to A4, pieces only)

2026-12-11: operator decision with every capture and shadow stopped ("tienes
que detener todo ... necesitamos arreglar esto de una vez"): ONE data intake;
signals and a slow direction layer live in the main flow; the shadow becomes
the local mode of an execution port, with a `real` mode declared and refusing
to run. OpenSpec change `unify-entry-flow`. Branch `feat/unified-entry-flow`
from `qa` 7de5fe8, local commits only. Phase: foundations (reliable intake)
plus the V2-6 evidence contract. Dependency order: A0 reliable intake -> A1
evidence contract -> A2-A8 pieces, ladder, zones, scoreboard, execution port
-> integration. Scope of THIS order: A0 (`market-data-binance`, additive pure
modules in `runtime-core`, `intake` section in `operation-settings`) and A1
(`entry-signals::evidence`). Exit gate: specs GREEN for the touched crates,
defaults behaviourally unchanged, no frozen contract touched. NOT an
admission: nothing here decides, sizes or admits a trade, and `direction.mode`
is `measure` when it exists. Deferred, each needing its own approval: A5-A8,
integration at the post-accept evidence seam, every frozen item listed in the
change's `design.md` (handoff and Risk entry authority, context-window policy,
two-layer plan, kernel manifest, general Settings schema, `ExecutionMode`,
boundary guards, phase gates). Live execution stays unreachable. The work
orders below are history: no capture or shadow is running. 6.2.2 stays OPEN.

2026-12-11, second order on the same branch (operator choice "En el Mac,
ahora"): the scope grows to A2, A3 and part of A4, as isolated pieces only.
Dependency order unchanged. Added: the spot adapter gets the worker health
and drop counts of the futures adapter; `entry-signals::pieces` holds one
vote rule and 26 directional pieces (14 over what V2 already measures, 10
ported from V1, cumulative volume delta and Hurst); `entry-signals::gauges`
holds four unsigned V1 measures that never vote; `operation-settings` holds
one bounded section per piece and gauge. Exit gate: every piece passes the
shared invariant check (sign symmetry, bounded strength, determinism, expiry,
stale and insufficient-data abstention, settings identity), the suites of the
touched crates are GREEN, the boundary guard passes, no frozen contract is
touched. NOT an admission and NOT a validation: no piece is wired to the
runtime, every default is a hypothesis parameter, and the V1 ports keep V1
constants that have no derivation. Still deferred, each needing its own
approval: fitted Hawkes, the host mapping from runtime snapshots to piece
inputs, A5 to A8 and the integration.

2026-12-11, third order on the same branch: A5 to A8 as isolated libraries,
written test-first. Added: `ladder`, `fusion`, `zones` and `scoreboard`
sections in `operation-settings` (the ladder values are a PROPOSAL the
operator has not approved); `entry-signals::{fusion, zones, scoreboard}` and
`pieces::rolling`; a new crate `execution-port` whose `shadow` mode wraps
`risk-simulation` and whose `real` mode refuses every call and holds no
endpoint, credential or order code. Exit gate: suites of the touched crates
GREEN, boundary guard passing unedited, no frozen contract touched. NOT an
admission: the fusion output is a measurement, nothing calls it, and no
Entry, Risk or order authority follows. Still deferred: fitted Hawkes, the
hosts and storage adapter, the five frozen-item proposals (each approved or
rejected alone by the operator) and the integration in `measure` mode.

2026-12-11, later orders on the same branch (coordinator briefs, measurement
only, nothing launched): role and window audit of the 49 pieces with the
fusion asking for thesis plus `fusion.min_context_rungs` context rungs (first
side at 2401 s); decision constants as immutable `execution` settings; the
simulation chain in the main flow (crate `entry-flow`, hosted behind
`direction-measure`, only with `direction.mode = measure` and
`execution.mode = shadow`; `real` refuses to start); then its loose ends: the
limit ledger kept and restored, a heartbeat save of the open position, one
source for the holding horizon, and a read-only status file
(`V2_FLOW_STATUS_PATH`). Dependency order: intake -> direction owner -> chain
-> logs and status. Exit gate: specs GREEN for every touched crate,
`v2-runtime-service` unchanged with the features off, the three guards as on
`qa`. Deferred, each needing the operator: any launch of a measurement run,
retiring `signal-shadow`
(contract 10), the frozen `BarrierRequest` in the chain. An example of the
operation settings of a measurement run is kept in the change folder; it is
installed nowhere. Live execution stays unreachable. Task 7.6 (offline replay
over a raw recording) is DISCARDED by the operator: no raw recording, ever.

2026-12-11, operator direction on the same branch ("no quiero modelos
entrenados ... estadísticamente entender en microestructuras qué está pasando
en tiempo real"; "quita las métricas que tengas que quitar y agrega lo que
tengas que agregar"; "sigue sobre el branch ... y pushea sobre el mismo"):
tasks 7.12 to 7.16 of `unify-entry-flow`. Phase: V2-6 evidence, measurement
only. Dependency order: live picture of the fusion (shares, state of the
move, volume of the day) -> zones of the trading day (holds, breaks, hold
share) -> piece audit (price-sign copies, duplicates and unwired gauges
removed; the order book only times or vetoes) -> stop and target from
structure and the resting entry measured next to the taker entry ->
scoreboard tables. Exit gate: specs GREEN for the touched crates, the three
guards unchanged, every new threshold an immutable bounded setting flagged as
a hypothesis. NOT an admission: no model is trained, nothing recorded decides,
the tables are a check after the fact, `execution.mode` is `shadow` at most
and `real` refuses to start. Deferred: any use of the scoreboard tables as a
gate, live execution.

2026-12-11, corrections on the same branch, tasks 7.17 to 7.21. Phase: V2-6
evidence, measurement only. Dependency order: measuring apart from opening
(every candidate recorded and followed with its reward to risk; a simulated
position opens only from `structure.min_reward_risk_to_open`) -> slow-rung
readings of liquidations and of spot against the perpetual as two families of
their own (four independent families over the range: aggressor flow, price
trend, spot versus futures, liquidations) -> resolved candidates counted
within one day at most -> read-only report of a run folder -> the dataset
recorder stays off under `active-window-v1`. Exit gate: as above, plus the
report creating nothing in the folder it reads. NOT an admission: both new
sign conventions are hypotheses the family scoreboard judges. Deferred: the
leader of the move and the exhaustion reading as recorded labels of their own
(today the reversed reading is the complement of the family's hit rate), a
passive entry that acts, live execution.

### Work order — ONE capture after DNS bound and recovery detail

2026-12-09: explicit operator authorization ("Relaunch now", then "continua") to
stop study-1796771890170833000 and start ONE fresh calendar-v3 6.2.2 capture
from commit 709ca78, unattended. Running since 01:51:25 Madrid; test starts
05:51:35, ends by 2026-12-13 17:51:35. The 24 h foundations gate runs from
2026-12-09 01:51:25 to 2026-12-10 01:51:25 Madrid. Same Settings, counts,
L10/L20, 112h and resource limits; no retry. Read
versions/v2/audits/dns-live-study.md. 6.2.2 remains OPEN55/56,199/234.

### Work order — signal shadow: V2-6 entry signals offered to V2-7 Risk (RUNNING, isolated)

2026-12-10: operator-requested third test environment, separate from the
running capture (untouched) and from the probe Risk shadow (still running).
Branch `claude/v2-6-signal-shadow` in `.worktrees/v2-6-signal-shadow`, local
commits only, own target and own SQLite under `versions/v2/signal-shadow-data`.
Phase: V2-6 G1 exploratory slice plus V2-7 R2 wiring, Shadow only. Depends on
the V2-7 branch `claude/v2-7-risk-engine`. Scope: pure crate `entry-signals`
(order-flow imbalance, best-queue depletion, sweeps, empirical first-passage
frequencies; each with definition, formula, source, hypothesis and unit tests),
a utility source that binds the net-utility rule in the shadow trade pipeline,
and binary `v2-signal-shadow` (public depth and aggregated trades, no keys, no
order path). Every candidate is persisted with signal, probabilities, size, leg
liquidity, barriers, planned costs, verdict and virtual outcome. Exit gate of
this slice: specs GREEN, boundary script passes, one 24 h run recorded. NOT an
admission: thresholds are hypothesis parameters, probabilities are a provisional
walk-forward empirical estimate (not an admitted V2-6 model), fees 2/5 bps are
illustrative, and no result is evidence of edge. Deferred: event-exact OFI from
single order events, preregistered validation against frozen C1, a horizon
matched to the signals (they act over seconds; the trade horizon is 10 min),
maker-entry fill model (V2-8), Settings binding, runtime-service integration.
6.2.2 stays OPEN; no Settings, capture, protocol or order authority changed.

2026-12-10 extension (operator-approved): market-context features for the same
slice. Module placement: pure features in `crates/entry-signals` (`bars`:
one-minute midpoint and traded-volume bars; `context`: 1 h / 4 h / 24 h range
position, UTC-day VWAP deviation, 60-minute trend z and efficiency ratio, UTC
hour, and a four-way context bucket per candidate direction), each with
formula, source, hypothesis and unit tests; persistence, bucket-conditioned
first-passage samples with pooled fallback, and the comparison view
`signal_context_summary` (algorithm x side x bucket against the clock
baseline) in the adapter crate `crates/signal-shadow`. Nothing was added to
`market-analysis`, which stays bound to the frozen capture protocol. Vetoed
entries are simulated as flagged measurements with the vetoing rule on record
(`--measure-vetoed`). Deferred: liquidity-level distance (order clusters,
liquidation clusters) because the L50 book view spans about 1 bps and needs a
deeper aggregated book; ADX (the efficiency ratio and trend z cover the same
question with one window); seeding history from public klines.

2026-12-10 second extension (operator-requested): operation settings, warm-up
and advantage over the control, same slice and same exit gate. Dependency
order: `operation-settings` -> `entry-signals` / `risk-shadow` barriers ->
`signal-shadow`. Module placement: new pure contract crate
`crates/operation-settings` (no dependency) holds every operating parameter
of the signals, the context bucket, the volatility barriers, the candidate
cadence, the first-passage samples, the warm-up and the control rule, on the
contract of the general Settings: editable candidate, whole-candidate
validation with floors no file can lower, immutable snapshot with revision
and fingerprint shared as `Arc`. It is a separate crate, not a section of
`runtime-core` Settings, because that schema stays frozen while the evidence
capture runs (decision D1); merging it into the general Settings is DEFERRED
to the end of the capture. The adapter `signal-shadow` loads it once per
process (`--operation-settings <file>` over the documented defaults),
persists each distinct revision with its full text and stamps every
candidate with its revision. Warm-up (`signal-shadow::warmup`): no entry is
offered to Risk, real or measured, until the process has `warmup.live_secs`
of continuous live observation plus the hourly range and trend; a restart
starts the count again; candidates found meanwhile are recorded as `Warming`
and still tracked. Control advantage (`signal-shadow::advantage`): a
candidate must show an expected net utility above the clock baseline of its
side and context, net of the standard error of the difference, before Risk
sees it; it only adds a veto and never replaces a Risk rule. DEFERRED: Risk
rule thresholds, fees and capital terms stay explicit inputs of the V2-7
Risk slice until the Settings fee fields exist.


### Work order — dynamic exits: measured exit policies and Position Risk tier 1 (IMPLEMENTED, measurement only)

2026-12-10: operator-requested implementation of the metric review and the
dynamic-exit design. Branch `claude/v2-7-dynamic-exits` in
`.worktrees/v2-7-dynamic-exits`, cut from `qa`, local commits only. Phase:
V2-7 Position Risk tier 1 (doc 04, sections 4-8) plus the V2-6 inputs it
needs, Shadow measurement only. Dependency order: `operation-settings` ->
`entry-signals` -> `execution-economics` -> `risk-contracts` / `risk-engine`
-> `risk-simulation` -> `signal-shadow`. Module placement: `operation-settings`
holds the new sections (supervision, passage, ratchet, extension, response,
volatility) with whole-candidate validation; `entry-signals` holds the pure
measurements (response curve against the clock control, driftless and
empirical conditional first passage with a Brier reliability score, range-based
volatility forecast); `execution-economics` holds the continue-versus-exit
utility; `risk-contracts` and `risk-engine` hold the tier-1 vocabulary and the
decision table `assess_tier1` (validity gate, materiality, error discount,
persistence, minimum hold, ratchet, extension, deadline renewal);
`risk-simulation` holds seven phantom exit policies that decide through the
same `assess_tier1`; `signal-shadow` follows every candidate, persists policy
results, response returns, sampled paths and what the grid learned, and
restores it on restart. The acting exit policy stays target, stop and
deadline: `ratchet.enabled` and `extension.enabled` default to false and no
phantom moves a limit, an order or a position. Nothing economic acts before
the warm-up or on an unadmitted grid. Exit gate of this slice: specs GREEN,
boundary script passes, hot path measured without allocation, and a paired
comparison of the policies against the static one over at least one 24 h
shadow run. NOT an admission: a policy becomes the acting one only by a later,
explicit operator decision on out-of-sample evidence. Two changes to doc 04
were approved by the operator on 2026-12-10 and applied to it: E2 stated as a cost difference between
leaving now and staying, and seconds-scale signals allowed as inputs of an
admitted calibrated estimator, never as exit triggers. Deferred: signal
threshold tuning and multi-level OFI (decided after the response curve is
read), effective-sample gating of entry calibration, the mark/index divergence
check of an extension (no feed in the shadow), the maker exit route (V2-8 fill
model), forced-flow and positioning feeds, and the merge of these sections
into the general Settings (after the running capture ends). 6.2.2 stays OPEN;
no Settings, capture, protocol or order authority changed; the running
shadows were not touched.

### Planned work order — exits, algorithms and Risk engine (NOT STARTED)

2026-12-08: operator-directed planning only. Plan:
versions/v2/contracts/two-layer-edge-plan.md (sections 7-10). Finding: the V1
reference entered with the right or neutral direction but lost on exits; all
four reported Shadow exits were observability-failure safety exits whose small
gross result was consumed by about 10 bps taker cost, and Phase 3 fixed
reward/risk minimums blocked 81 % of decisions. Direction: the product stays a
probabilistic decision system. Pareto order: (1) V2-7 safety/economics
separation with venue-resident protection; (2) V2-7 single expected-utility
criterion with calibrated first-passage replacing the fixed reward/risk veto;
(3) V2-7 in-trade re-forecast exits with partials; (4) V2-6 event-exact book
estimator plus V2-8 Shadow maker fill/markout for exit and entry timing;
(5) V2-6 positioning input families and per-side calibration tested against
frozen C1; (6) V2-7 uncertainty-aware sizing and veto governance; then V2-11
net-bps acceptance. Operator hard limits: margin 100-500 USDT, leverage cap x10,
risk per trade at most 2.5 % of margin, daily stop 3 stops or -7 %, weekly
-15 %. Operator decisions: net-bps economic criterion added without altering
frozen 6.0c/calendar-v3; V2-8 fill model may be planned in parallel with 6.2.2.
Order constraint (operator, 2026-12-08): stable foundations first. No upper
layer starts until one bounded live capture built from d3afc1d or later runs
at least 24 h with zero terminal stops caused by network or source failures,
outages reconnected within the censored budget. Then V2-6 analysis/metrics,
then V2-7 Risk, then V2-8. The atomic per-candidate cost plan (Settings-bound
sizing, maker/taker per leg, each cost once, propagated to Risk) is DESIGN
ONLY in plan section 9.4, together with the V2 defect that reports
max_spread_bps as a cost. Each item needs its own approval, OpenSpec task and
TDD scope. No code, capture, Settings, Risk or order authority starts here. 6.2.2
stays OPEN.

Exception (operator, 2026-12-11): the direction owner may be integrated in
`measure` mode before that gate, because the capture was stopped to repair the
base. The exception covers measurement only; Risk, Entry and execution keep the
gate.

2026-12-09 foundations progress (local commits, not pushed; the running capture
is untouched): a clean clone now builds (.gitignore hid one production module
and three include_str! fixtures); the full workspace suite passes (3,072 tests;
one fixture is an intentional child-process panic). Stale specs were aligned
with current contracts (console compact health no longer wraps queue rows out
of view; RPI recorder bounds; C1 repair reads the tick after a fail-closed loss
tick; a REST spec that depended on OS port order). Transport: DNS resolution
is inside the establishment bound for futures and spot; every route reports
recovery cause and detail in AdapterStatus and in the study transport trail,
which now includes spot; spot restores its retry budget after a session that
delivered data, as futures routes already did. The 24 h foundations gate
capture should be built from these commits.

### Work order — ONE capture after depth-liveness repair (STOPPED)

2026-12-08: explicit operator authorization to start ONE fresh calendar-v3 6.2.2
capture with commit ba33376, unattended. Running since 00:59:55 Madrid; test
starts 04:59:55, ends by 2026-12-12 16:59:55. Same Settings, counts, L10/L20,
112h and resource limits; no retry. Read versions/v2/audits/dl-live-study.md.
6.2.2 remains OPEN55/56,199/234 until actual acceptance and handoff.

### Work order — canonical depth liveness repair (MET; capture launched)

2026-12-08: user-requested diagnosis/repair after the calendar-v3 run stopped at
00:24:17 Madrid (NATIVE_REFERENCE_UNAVAILABLE_30S, before test start). Phase 6
support work for 6.2.2; depends on the sealed run evidence. Exit MET in source:
new-only TDD (4 RED -> GREEN) bounds every wait of the canonical futures depth
worker (10s stream idle, 5s establishment/REST) and restores the reconnect
budget after a bootstrapped attempt; expired bounds use the existing loss
boundary and newer-generation resync. No Settings/threshold/count/watchdog
change. Deferred: DNS bound, Spot connect bound, Release rebuild and any new
capture (explicit authorization required). Report:
versions/v2/audits/depth-liveness-diagnosis.md. 6.2.2 stays OPEN55/56,199/234.

### Work order — ONE capture after FutureInput/GenerationChanged repair (STOPPED)

Terminal 2026-12-08 00:24:17 Madrid: NATIVE_REFERENCE_UNAVAILABLE_30S before test
start; see depth-liveness-diagnosis.md.
2026-12-07: explicit operator authorization to commit and start ONE fresh
calendar-v3 6.2.2 capture, unattended. Running since 20:40:15 Madrid; test
starts 2026-12-08 00:40:15, ends by 2026-12-12 12:40:15. Same Settings, counts,
L10/L20, 112h and resource limits; no retry. Read versions/v2/audits/fi-live-study.md.
6.2.2 remains OPEN55/56,199/234 until actual acceptance and handoff.

### Current work order — FutureInput attribution and single-read exclusion

2026-12-07: user-requested diagnosis/repair after the stopped calendar-v3 run.
Phase 6 support work for 6.2.2; depends on the sealed run evidence; no capture.
Exit MET in source: new-only TDD (4 RED -> GREEN) excludes one future-stamped
native read instead of ending the study, keeps study-clock reversal and the 30s
watchdogs terminal, and persists `failure.json` with the failing site. User
follow-up: GenerationChanged (new Context series epoch) is also a single-read
exclusion; all other rejection reasons stay terminal by decision. Deferred:
Release rebuild and any new capture (needs explicit authorization). Report:
versions/v2/audits/future-input-diagnosis.md. 6.2.2 stays OPEN55/56,199/234.

### Current work order — ONE new capture after qualified RSS repair

Terminal status2026-12-07: real test phase began18:20:30Madrid, stopped18:27:06
with SAMPLED_NATIVE_FutureInput. One frozen test forecast, its pending outcome
censored;0/500 valid test outcomes. Fit/calibration common mature counts287/720
met minima. RSS fix remained VERIFIED and all memory/disk/Settings caps respected.
No statistical verdict/current handoff. Read versions/v2/audits/rss-live-study.md.
Next issue is bounded temporal-contract diagnosis; no automatic replacement,
approved-test replay or source/threshold change in this read-only review.
6.2.2 remains OPEN55/56,199/234. Older RUNNING notes are historical.

2026-12-07: explicit operator instruction: start a capture. This authorizes one
fresh calendar-v3 real6.2.2 attempt with rss-observer-v1, superseding prior no-
capture maintenance notes only for this launch. Verify qualified Rust/controller/
helper and SAME saved Settings -> compile-only bounded Release -> remove build
intermediates -> existing --mode study --calendar -> verify actual anchor and
complete RSS measurements -> autonomous fixed study/report/current handoff.
No tests/readiness replay, old-row resume, criteria/count change, automatic retry
or time extension. Same128/128/500, L10/L20,112h, RSS512/64MiB, compact16+4MiB,
rawOFF. Actual same-Settings accepted handoff alone can close6.2.2; running or
failed evidence stays OPEN55/56,199/234. Record exact owned run and controls in
versions/v2/audits/rss-live-study.md and versions/v2/audits/RESUME.md. Earlier
work-order entries are historical.

### Current work order — bounded RSS supervisor repair for6.2.2

Engineering exit QUALIFIED:22 distinct NEW cases GREEN, no approved body replay,
independent read-only ACCEPT. Only controller/helper behavior changed; all1540
Rust/Cargo files and seven sealed run receipts are hash-identical. Probe output
is bounded/nonblocking even on setup/read errors; both monotonic deadlines,
startup/pre-handoff checks and mandatory shutdown remain enforced. No capture,
Release build or retry occurred. Report: versions/v2/audits/rss-supervision.md.
The next empirical attempt remains separate;6.2.2 is still OPEN55/56,199/234.

2026-12-07: address the recorded OS RSS sampling timeout with NEW-only bounded
TDD in the existing V2 optional study controller. Order: causal timeout RED ->
one nonwaiting owned probe/state machine -> new negative/driver proofs -> static
checks/read-only review/cleanup. Per-probe2s, maximum30s without a complete two-
PID sample, same512/64MiB ceilings. Transient measurement failure is degraded
observability, not an immediate source/model verdict; real process exit,
confirmed excess and expired observability remain terminal. No Rust/native/
Settings/statistical-policy changes, old test replay or new study launch.
Exit qualifies operational supervision only;6.2.2 stays OPEN55/56,199/234. The
one failed campaign remains sealed; future empirical execution is deferred.

### Current work order — ONE real calendar-v3 validation of6.2.2

Latest status2026-12-07: the one run is TERMINAL after35min57.5s, stopped
by a2s timeout of the supervisor's OS RSS sampling command `ps`. Ledger418Fit
origins/159mature non-C1 returns; C1eligible0, validtest0/500;116pending censored.
Memory/disk/Settings caps respected. No statistical verdict or current handoff.
Read versions/v2/audits/calendar-live-study.md. Status review changes no product
source and launches no replacement. Next bounded issue is RSS-monitor observation
robustness; statistical gates/native base stay frozen.6.2.2 remains OPEN.

2026-12-07: the operator now explicitly requests execution through6.2.2's
objective. This supersedes the prior no-capture handoff ONLY for one fresh v3
attempt. Follow the unchanged calendar-procedure-study-v3.md protocol under V2.
Order: verify already-qualified source/Settings -> bounded compile-only Release
build -> remove intermediates -> existing controller --mode study --calendar ->
verify actual anchor/heartbeat/resources -> await genuine report and ordinary
current opportunity handoff if accepted. No approved test replay or readiness
probe. Existing native acquisition/formulas/full Settings Arc remain unchanged.
Same128/128/500, both L10/L20 sensitivities, acceptance gates and112h limit,
research16MiB, RSS512/64MiB, compact16+4MiB disk. No old label/artifact reuse,
threshold/count reduction, automatic retry, extension or downstream Risk/orders.
Exit requires actual acceptance and current handoff; rejection/inconclusive are
truthful terminal outcomes, never a completed statistical checkbox. Keep6.2.2
OPEN55/56 and199/234 until its exit is genuinely established. Exact owned run,
receipts and continuation will be saved in versions/v2/audits/RESUME.md and
versions/v2/audits/calendar-live-study.md. Earlier current entries are historical.

### Current work order — reconstruction-aware protocol v3; NO capture

2026-12-06 user explicitly requests DEFINE AND IMPLEMENT with bounded new-only
TDD. Scope: versions/v2/contracts/manifests/calendar-procedure-study-v3.md and
theory/calendar-dependence.md. Order: literature/method review -> frozen new
identity/calendar uncertainty -> causal RED/GREEN -> thin existing service/
admission/sink selector -> independent review/static checks/owned cleanup.
Raw generations and all native validity/expiry/loss/Settings guards remain.
V3 uses calendar-dependent Gaussian multipliers with mandatory L10/L20 sensitivity,
not v2's constant-generation run requirement. Old v1/v2 remain unchanged, sealed
and unadmitted. Same128/128/500, acceptance thresholds and resource/time caps.
Exit closes protocol engineering ONLY;6.2.2 stays OPEN55/56,199/234 pending later
fresh empirical acceptance and current handoff. No validation/probe/Release
deployment/restart is authorized. Earlier current-work entries are historical.

Engineering exit QUALIFIED:16 NEW cases GREEN (12 Rust/4 Python), independent
method/core/integration ACCEPT, architecture/units/stable-kernel/V1 baseline and
strict OpenSpec PASS. Explicit future `--calendar` selects v3 through the SAME
existing worker/full Settings/ports/sink. No capture/probe/restart/Release occurred.
Evidence, caveats and continuation: versions/v2/audits/calendar-protocol-v3.md
and versions/v2/audits/RESUME.md. This closes protocol engineering only; counts
remain55/56 and199/234. Empirical6.2.2 and later phases remain gated.

### Current work order — generation integrity maintenance; no live run

2026-12-06: diagnose/correct flow/liquidity generation churn with NEW-only bounded
TDD and the SAME complete Settings. Scope: versions/v2/contracts/manifests/
native-generation-integrity.md. Order: sealed-run/source attribution -> causal
proofs -> minimal owner/worker publication correction -> wider NEW negative
controls/static checks -> independent read-only review and owned cleanup.
The latest study ended21:24:45 Europe/Madrid INCONCLUSIVE/Discontinuous with two
common valid test outcomes. It is not running. No new validation, restart,
probe, threshold change or rewriting of genuine raw epochs is authorized.
Maintenance source correction QUALIFIED:10 NEW cases GREEN, independent ACCEPT,
V2/static checks passed and owned build removed. No empirical attempt launched.
Exit closes this maintenance only;6.2.2 remains OPEN55/56,199/234. Reconsidering
statistical support under genuine book replacements is deferred, not silently
implemented. Earlier current-work entries below are historical.

### Current work order — sampled statistical6.2.2

2026-12-06 NEW authorization: repair native-reference acceptance with bounded
new-only TDD, same complete Settings, then continue actual6.2.2. Exact scope:
versions/v2/contracts/manifests/native-reference-acceptance.md. Order: pin runtime
state contention/invalid-publication rejection -> new causal proofs -> minimal
consumer/diagnostic repair -> independent review/Release -> ONE new actual study.
Earlier no-third-run restrictions are historical and superseded only for this
explicitly requested post-fix attempt; all old rows/results stay sealed. No base,
window/unit/threshold rewrite, accepted test replay or automatic retry. Same
128/128/500 and112h/before4h limits, research16MiB/RSS512+64MiB/disk16+4MiB.
Exit requires native acceptance/maturation evidence, truthful bounded outcome and
ordinary handoff if accepted;6.2.2 remains OPEN until its genuine exit is met.

Status checked2026-12-06: corrective attempt TERMINAL INCONCLUSIVE at
2026-12-05 23:27:57 Europe/Madrid,17m18s, NATIVE_REFERENCE_UNAVAILABLE_30S.
91 origins,0 C1,7 valid non-C1 H10min outcomes;50 pending censored. Same Settings,
resource caps respected. No study is running; no restart/test in this status
review. Read versions/v2/audits/sampled-procedure-study.md.6.2.2 remains OPEN;
next possible work is bounded reference-availability diagnosis, not automatic retry.

2026-12-05: the operator authorizes the remaining statistical validation after
C1 input repair. Follow versions/v2/contracts/manifests/sampled-procedure-study.md.
Order: distinct sampled protocol/private admission -> NEW finite causal/slot/
dependence TDD -> scoped build/review -> ONE actual native attempt. Same complete
pilot Settings snapshot, native owners/formulas and original128/128/500 counts,
ridge/bootstrap/thresholds. T is the first actual reference within30s; no
eligibility waiting/backdating. Max112h after T, bootstrap stop before4h and
irreversible short dependence-run early stop. Requested research16MiB, service/
supervisor RSS512/64MiB, disk16+4MiB, rawOFF; no unchanged test replay or repeated
readiness probe. Both previous campaigns remain sealed. The sampled launch stopped at65s with
MissingProvenance before C1/model/outcomes. Preserve it INCONCLUSIVE. Follow the
manifest's one registered upper-layer corrective family: cached-origin stale
deferral and pre-floor classification, four NEW causal cases and independent
review, then ONE conditional replacement with fresh clocks/unchanged criteria.
No third attempt, automatic retry or history restoration. Phase6 stays55/56 and
199/234 until real acceptance plus ordinary opportunity handoff. No automatic
retry/extension or Risk7/8 activation; rejection/inconclusive remain valid results.


### Latest maintenance CLOSED — C1 input integrity correction

2026-12-05: continuity, freshness and full Settings identity corrected without
rewriting native arithmetic. The ordinary service/TUI recorded74 C1 samples and
one valid H10min mature result; the bounded native qualifier recorded41 qualified
origins and one causal mature result. Same saved Settings revision1/fingerprint
871e780ecaa5e7b6; sampled epoch1 despite30 explicit raw-generation transitions.
The real endpoint was observed141564us before its deadline; negative return
-66.45112232bps was accepted. Remaining qualifier rows were censored on stop.

Exit achieved within4215.858s of the5100s cap, with bounded memory, nonwaiting
capture, raw recordingOFF,37 NEW targeted cases and independent source/receipt
ACCEPT. Approved suites were not replayed. One earlier diagnostic exposed a
known-invalid-slot metadata defect; its receipts stay sealed, followed by the
single preregistered conditional replacement. Owned processes/build artifacts
are retired; no further capture or test follows automatically. Report:
versions/v2/audits/c1-input-repair.md; scope:
versions/v2/contracts/manifests/c1-input-repair.md.

Statistical6.2.2 stays OPEN:55/56 Phase6,199/234 overall. Next is a compatible
frozen statistical protocol for the corrected sampled population, before any
separately authorized500-outcome campaign. Predictive admission and Risk7/8
remain gated. Operational maturity is not predictive validation.

The previous current-work paragraphs below record their historical authorizations.

### Current work order —6.2.2 real adaptive-procedure admission

2026-12-05: operator requests6.2.2 through its objective, authorizing a NEW fixed
real attempt under versions/v2/contracts/manifests/live-procedure-study.md.
Order: additive live-clock contracts -> reused native compact evaluation ->
report/procedure-bound admission -> finite TDD/review -> ONE bounded real study.
Same full actual Settings, fixed4h bootstrap/seal and3x36h test blocks (112h cap),
500 genuine future outcomes and original statistical thresholds. No raw archive,
base rewrite or replay of accepted test bodies. Closed prior pilots stay sealed.
Exit requires real acceptance plus current admitted opportunity wiring; running,
rejected or inconclusive research is not56/56. Phase6 remains55/56,199/234 overall.
Risk7/8 remain gated. Source qualification and physical label maturity may stop or
delay evidence; no automatic extension/retry or fabricated successful result.

### Latest maintenance CLOSED — bounded Debug / Release latency correction

2026-12-04: diagnose the observed Debug delays with one identical local L1000
workload and one120s real public observation per profile, keeping the exact full
pilot Settings and VPN/routing. Follow versions/v2/contracts/manifests/
latency-profile-comparison.md: separate clock/network/buffering from local
residence; fix only evidenced launch/measurement or narrowly characterized
processing defects. No base rewrite, old proof replay or safety-budget change.
Exit: finite comparison, independent review, truthful report and owned cleanup.
This maintenance does not close predictive6.2.2 or change55/56 and199/234;
statistical admission and Risk7/8 stayed gated at that maintenance closure.
The new explicit2026-12-05 study authorization is recorded above.

Result: two baseline120s windows plus the ONE conditional corrected Release
window completed. Removed unconditional2ms sleep while work is queued with a
fair8round/1000us soft-budget drain; idle sleep remains. Normal IDE/README startup
uses Release; TUI labels distinguish queue/work from source age. Time-median
rolling local p95:128.216ms Debug,93.484ms Release,3.1275ms corrected; distinct live
traffic prevents a controlled speedup claim. Remaining source age~338ms includes
transport/buffering/clock offset, compatible with the unchanged VPN.15NEW finite
cases, feature/default compile checks, independent review and owned cleanup;
no approved test body replay. Report versions/v2/audits/latency-profile-comparison.md.
No further capture follows automatically.

### Latest checkpoint —6.2.2 interrupted real pilot CLOSED, admission OPEN

2026-12-04: the operator-selected short operational pilot completed within its
ORIGINAL observation cutoff, with two preserved client startup/classifier defects
and an explicit193.03s observation gap. Final phase704.73s/703health samples,
58372runtime events, final VALID book1000x1000, identical full Settings identity.
Sampled RSS44.79MB service/3.41MB client; requested learner10.52MB/online peak4.18MB.
Actual DEBUG latency was high: last rolling canonical p95~100ms, end-to-end~314ms,
35355published deadline misses. Do not label this performance PASS or a release
qualification. Source generations2->3 and WARMING slow context remain documented.

Report versions/v2/audits/live-validation-pilot.md and exact scope contracts/
manifests/live-validation-pilot.md. Nine NEW finite pilot cases; existing
application crates unchanged, old tests not replayed, owned resources retired.
Operator wire is health telemetry, never predictor training/cohort authority.
Predictive disposition INCONCLUSIVE with absent scores/pairs/admission; original
6.2.2 remains OPEN,55/56 Phase6 and199/234 overall. Next: separately bounded
performance diagnosis of observed delays, then a preregistered real native
adaptive-procedure study/admission. Full112h campaign, Risk7/8 and extra capture
remain DEFERRED; no automatic restart, source rewrite or reduced thresholds.

### Current work order — adaptive active/candidate model lifecycle

2026-12-04: adaptive engineering6.A is CLOSED8/8. Same full Settings/schema11,
compact truthful delayed rows, shared ridge1 fit/later calibration, frozen future
paired screening and atomic immutable SHADOW model publication are integrated
with the existing service/cache/ANALYSIS1/TUI. Settings F11 and the Analysis learning
page are available; F10/Ctrl+P retained. Dependencies were policy/contracts ->
causal rows/numerical reuse -> paired screening/publication -> runtime/cache/UI ->
finite qualification and independent review. Exit:42NEW distinct technical cases,
scoped source checks, bounded synthetic online cohort and six independent finding
fixes. Original6.2.2 is still OPEN:55/56 Phase6,199/234 overall. No genuine adaptive
procedure-level predictive admission, Risk7/8 activation or automatic real campaign.

Report: versions/v2/audits/adaptive-models.md. Contract and primary literature:
contracts/adaptive-models.md and theory/adaptive-models.md under versions/v2.
Keep the replaceable analysis boundary and the SAME full Settings snapshot.
Next work is separate real-clock adaptive-procedure preregistration/admission;
no unchanged proof replay, static threshold weakening, base/V1 rewrite or raw
history campaign. Prior pending modeling questions below are historical; the
operator approved this bounded adaptive extension, not fabricated market evidence.

### Active prerequisite —6.2.2 real-evidence feasibility

2026-12-04: operator requests authentic evidence/admission and selects BTCUSDT
H10min. Preflight finds no active/saved local session or supplied qualified real
cohort; public Binance clock succeeds outside sandbox DNS restrictions. Read-only
independent review identifies frozen-v1 live scheduling gaps: exact-microsecond
seal, exact-stride dependence and no spare intended slots. Do not start a blind
multi-day campaign, backdate clocks or silently retune criteria. First define a
distinct preregistered real-clock acquisition protocol, preserving accepted v1,
native owners, full Settings, counts/thresholds and the replaceable boundary.
The operator is clarifying whether trained B0/B1/C1 research matches the intended
live analysis; no feed/campaign or new production change has started. Report:
versions/v2/audits/real-evidence-feasibility.md. Phase6 remains47/48 and6.2.2 OPEN;
191/226 overall. Existing6.6 closure below stays accepted; Risk7/8 remain gated.

### Current work order — review6.6 CLOSED; predictive6.2.2 remains gated

2026-12-04:6.6 is CLOSED after independent review and four narrow production fixes
for generation recovery and lost terminal completion. Six NEW regressions pass;
no approved native tests, base rewrite or new capture/fitting campaign. Review
scope: versions/v2/contracts/manifests/roadmap-6-review.md; report:
versions/v2/audits/roadmap-6-review.md. Technical implementation through6.5.3 is
accepted; real6.5.2 remains INCONCLUSIVE and6.2.2 is still OPEN. Phase6 is47/48,
overall191/226. Next is an explicit bounded empirical-scope decision, not another
unchanged technical suite or automatic Risk7/Economics8. Older frontier
paragraphs below record their original scope, not outstanding implementation.

2026-12-03: operator authorized implementation ("vamos ahi, vamos a la implementacion").
Proceed through book contracts/Settings and five sequential modules using finite
TDD. The finite6.0c/6.5.2 protocol is now authorized/frozen; its available-cohort attempt
closed INCONCLUSIVE without real fitting/comparison. Authentic predictive evidence
still remains missing. Exact
initial source manifest: versions/v2/contracts/manifests/book-analysis-initial.md.
Older planning-only statements below record the previous approval state and do
not revoke this instruction. V1/source acquisition remains protected.

Implementation frontier: 6.B0..6.B7 CLOSED (24/24 book tasks). The last six
6.B6.1..6.B7.3 attach all five descriptive families to one default-disabled
worker/cache, the existing runtime.sock ANALYSIS1 envelope, panel6/SettingsF10,
and the SAME typed cached-Arc predictor selection port. No per-module socket,
source collector or base rewrite. Settings remains the full shared Arc; Apply,
session and Ctrl+P retain their existing authority. The 8MiB accounting gate,
finite L1000 latency/failure proof, bounded renderer review and independent
review are recorded in versions/v2/audits/roadmap-6-book-attachment.md.

Implementation frontier2026-12-03:6.1.1–6.1.3 are also CLOSED. Independent native
input/model/result/estimator contracts, causal admission and frozen six-slot
selection are implemented. They reuse native values/full Settings Arcs and the
accepted book selector. Exact manifest/contract: versions/v2/contracts/manifests/
baseline-input-selection.md and versions/v2/contracts/baseline-input-selection.md.
Technical evidence: versions/v2/audits/baseline-input-selection.md. Missing legacy
owner-generation/previous-pair bindings remain explicit; actual outer6.3 wiring
is not implied or replaced by invented current-socket metadata.

Implementation frontier2026-12-03:6.1.4 is CLOSED. B0/B1/C1 and immutable
artifact preparation/content pins reuse the accepted EstimatorPort, native values
and SAME complete Settings Arc. A separate model-artifacts adapter owns bounded
strict JSON and one optional nonwaiting file-loader worker/result slot. No base,
collector, Settings schema, service or TUI rewrite. Exact contract/manifest:
versions/v2/contracts/baseline-estimators.md and contracts/manifests/
baseline-estimators.md under versions/v2. Proof: versions/v2/audits/baseline-estimators.md.

Implementation frontier 2026-12-03: 6.1.5 is CLOSED. Descriptive book/flow sign
agreement, support/conflict, independent native context and explicit invalidation
reuse the accepted admission and SAME full Settings/original request Arcs.
Construction/reuse share exact current-watermark qualification. No probability,
structural classifier, base/Settings/service/TUI rewrite or new worker.
Contract/manifest/report: versions/v2/contracts/descriptive-thesis.md,
versions/v2/contracts/manifests/descriptive-thesis.md and
versions/v2/audits/descriptive-thesis.md. Nine new tests, bounded cohort and
resolved independent review; prior approved suites were not rerun.

Implementation frontier 2026-12-03: 6.2.1 is CLOSED. A privately constructed
horizon-specific opportunity contract preserves exact accepted result/request/
complete Settings Arcs, finite ordered terminal quantiles and original expiry.
NextTick/wrong-H, unadmitted/invalid/stale candidates become explicit numeric-free
Unavailable without a fallback or rejected-result lease. Construction/reuse share
current-owner, causal-origin and same-total-budget validation. No estimator,
source/base/Settings/service/TUI rewrite or activation. Nine NEW tests and scoped
independent review/quality gates are recorded in versions/v2/audits/horizon-opportunity.md.
Contract/scope: versions/v2/contracts/horizon-opportunity.md and
versions/v2/contracts/manifests/horizon-opportunity.md.

Implementation frontier 2026-12-03: 6.3.1 is CLOSED. Deterministic explanation
preserves exact native support/conflict/context/missing reasons and original
input/model/full Settings references, with no new market calculation or score.
The optional display projection/codec preserves exact values/units/provenance
through bounded roundtrip. Current source/identity/clock and wire coherence checks
qualify reuse. Ten NEW tests, strict scoped gates and three independent findings
resolved. Contract/scope/report: analysis-explanation.md under versions/v2/contracts,
contracts/manifests and audits. No base/source/Settings/service/TUI rewrite.

Implementation frontier2026-12-03: **6.3.2 CLOSED**. Existing native evidence
owner supplies bounded lineage metadata; the SAME existing analysis worker/cache
compose thesis, numeric-free NotAdmitted opportunity and explanation. Full
Settings/original inputs remain shared Arcs. Latest-only pending slot, single
staged commit, current-source/loss/expiry rechecks,20ms total deadline and8MiB
whole-analysis cap preserve upstream priority. Thirteen NEW finite proofs and
three independently confirmed fixes; no old approved suite or source campaign.
Contract/scope/report: analysis-composition.md under versions/v2/contracts,
contracts/manifests and audits. Unrelated pre-existing file ceilings remain
recorded, not repaired by rewriting the foundation.

Implementation frontier2026-12-03: **6.3.3 CLOSED**. The SAME ANALYSIS1 response
now includes an optional assessment section using the accepted explanation DTO
and copied latency/resource metrics. Server projection/revalidation uses the SAME
full Settings Arc and current native/source authority without holding cache locks
during serialization. The existing console query reads all sections once. Panel6
Analysis starts with thesis/opportunity; adjacent evidence/reasons and five old
book pages share [/ ]. Aligned wide/compact layouts include all six rows even in
actual80x24 content. Stale/mixed receipts cannot keep old numbers current. Fifteen
NEW finite proofs, one bounded usability/cohort and three confirmed independent
fixes; no approved source/base/model suite rerun. Exact scope/contract/report:
analysis-tui-attachment.md under versions/v2/contracts, contracts/manifests/audits.

Implementation frontier2026-12-03: **6.4.1 CLOSED**. Checked non-executable
intent pins exact original request/input/SAME full Settings, borrowed native
reference, side/version/H, original deadline and independently bounded expiry.
Private payoff assessment exposes independent missing path, executable-payoff
and complete-cost gates. Accepted terminal range remains TerminalRangeOnly;
no numerical payoff, probability, utility, model lease or Ready override exists.
Thirteen NEW finite proofs and scoped read-only review with no actionable finding;
no base/source/Settings/formula/service/TUI/wire/dependency or old-test rewrite.
Normative first-passage definitions/order/monitoring/censoring/trigger-fill limits,
contract/scope/report: payoff-authority.md under versions/v2/theory, contracts,
contracts/manifests and audits. Existing data and runtime/TUI stay unchanged.

Implementation frontier2026-12-03: **6.4.2 CLOSED**. One stable read-only
Economics/Risk input port and checked private implementation retain EXACT original
request/source/payoff/input/full Settings Arcs. The existing validators qualify
whole section graph, actual current authority, both assessment clocks, earliest
original expiry and verified ownership under the SAME8MiB caller remainder.
Negative-only externally supplied economics limitations pin WATCH/NO_TRADE or
NO_TRADE. Analysis supplies no entry permission or Risk approval. No economics,
Risk veto, sizing, Decision, execution, consumer call or new runtime path exists.
Thirteen NEW finite proofs and independent read-only review with no findings;
base/source/formulas/Settings/service/TUI/wire/dependencies and old tests unchanged.
Contract/scope/report: analysis-handoff.md under versions/v2/contracts,
contracts/manifests and audits.

Implementation frontier2026-12-03: **6.5.1 CLOSED**. Independent compact
forward evaluator reuses existing native admission and original prepared model/
SAME complete Settings Arcs. Artificial-clock origin/H maturity, actual consumer
observation time, immutable causal endpoint/receive age, full-interval role purge,
held-out overlap and earlier fit/calibration/model pin are checked. Terminal
proper scores remain research-only and scoring failure cannot erase valid labels.
At most4096 fixed compact rows/16MiB whole evaluator peak; no retained native/deep
leases, raw archive, waits, worker, source/service/cache/TUI/wire or old-test edit.
Seventeen NEW finite tests pass. One independent publication-identity finding
was reproduced with NEW RED cases, fixed locally and independently confirmed.
Contract/theory/scope/report: forward-evaluation.md under versions/v2/contracts,
theory,contracts/manifests,audits. Existing source/runtime/model proofs reused.

Implementation frontier2026-12-03: **6.0c and6.5.2 CLOSED for this attempt**.
Operator explicitly authorized6.5.2. Frozen numerical protocol/finite scope:
versions/v2/contracts/manifests/statistical-study.md. Complete pure B0/B1/C1
comparison plus4diagnostic family removals reuses SAMEfullSettings/native
admission and ONE original temporal outcome evaluator. Earlier128fit/128cal
seal before any test origin; seven predictions freeze then; common166/167/167
held-out labels feed proper scores, native context/block summaries and fixedseed
1000 run-weighted circularblock10 paired uncertainty. Whole4096row/16MiB peak.
17NEW tests pass, including4focused independently confirmed fixes; only2libexports
and1mod declaration touch existing production files, no body/base rewrite or
approved-suite/cohort replay. Contract/theory/report: statistical-study.md under
versions/v2/contracts,theory,audits.

Actual available-cohort attempt is **INCONCLUSIVE**: no active applied Settings
or eligible real compact cohort supplied,0real rows, no real fit/comparison,
scores/CI absent.64-entry metadata inventory hit its bound and is NOT exhaustive;
raw archives unread. Real result: versions/v2/research/
study-b0-b1-c1-2026-12-03.json. The authentic128/128/500 chronological cohort
and frozen comparison remain missing empirical evidence. Synthetic proofs are
not market outcomes; no predictor admission, capture/retry or strategy follows.

Implementation frontier2026-12-03: **6.5.3 CLOSED**. New isolated proof fixture
compiles actual accepted provider/lane/cache/attachment libraries and joins them
to payoff/handoff/study with SAMEfullSettings/originalArcs. Nine new Rust cases
and two process-guard RED/GREEN cases pass. Downstream refusals/blocking leave
current online publication intact; contended cache releases without partial
commit/orphaned root. One new128-turn L2 native+worker upper-bound p95=114us,
p99=129us,max151us; observer+codecroundtrip p95=354us, downstream p95=107us.
Injected dispatch-age forwarding is separate from scheduling measurements.
Online ledger2995458B<8MiB,research8423052B<16MiB; extra caller-visible requested
heap peak6260716B, final==baseline1046668B. No RSS/stack/internal allocator
transient or renewedL1000/live timing claim.11accepted receipts/190current code
hashes/187unchanged dependency pins reconcile reuse instead of approved-test
replay. No product source or prior test body edits. Read-only review confirms
process guard/reporting and no actionable residual. Contract/scope/report:
analysis-qualification.md under versions/v2/contracts,contracts/manifests,audits.

**6.6 CLOSED:** independent review plus six NEW regression/affected-ring cases
resolve the two P2 findings: liquidity metadata/native generation recovery and
lost final-commit failure status/marker. Four narrow source files, unchanged
within-generation formulas, same full Settings and fixed suppression ownership
inside8MiB. No new queue, result lease or approved-test replay. Scope/amendments:
versions/v2/contracts/manifests/roadmap-6-review.md. Pauli confirms no actionable
residual within scope; current source/evidence/quality reconciled and artifacts
cleaned. Report: versions/v2/audits/roadmap-6-review.md. Real6.5.2 staysINCONCLUSIVE;
authentic128fit/128calibration/500held-out chronology/comparison is still missing.
6.2.2 keeps its real predictive-evidence/trusted-admission gate. No automatic
capture/refit/retry or Risk7/Economics8 activation follows. BroaderRoadmap6 stays
OPEN,47/48; only6.2.2 remains unchecked. No6.6 technical blocker remains.
Continuation: versions/v2/audits/RESUME.md.

2026-12-02: base tag `v1.0.0` / `44fa177a` remains frozen. The operator requested
an evidence-based report and revised plan before deciding whether to implement6.
Use existing change `rebuild-headless-market-workstation`; this is a planning
revision, not another acquisition change or an automatic apply instruction.
Research:versions/v2/research/roadmap-6-analysis-research.md. Proposed replaceable
layer/modules, input audit, acceptance and finite TDD:
versions/v2/contracts/roadmap-6-analysis-plan.md.

Order: report -> read-only6.0 seam inventory -> explicit operator implementation
decision -> scoped contracts/reuse-only baseline -> bounded prospective validation
-> horizon-specific admission -> optional thesis/opportunity publication.
6.0 no longer orders runtime/lock replacement. All source changes, model fitting,
test execution and capture campaigns remain deferred until that decision. A
technical test pass never substitutes for predictive evidence. Risk7, execution8,
old-session restoration9 and conditional new feature inputs remain deferred.

Per-metric interface clarification 2026-12-03:
versions/v2/contracts/analysis-metric-interfaces.md defines identity, formula,
units/domain, input scope, clocks/windows, readiness/provenance and missing/failure
behavior for all 11 observation metrics, 30 legacy evidence scalars and context/
quality interfaces. 6.0 audits actual publication coverage; 6.1.1 freezes only the
needed consumer contract after approval. Native owner/formula semantics remain;
this documentation is not a universal metric API implementation.

2026-12-03 closed initial calculation scope: layer-plan section 2A specifies
six reused predictors: spread, depth imbalance, fast/slow realized-volatility
proxies, executed buy/sell imbalance and latest-pair quote liquidity change.
Analysis adds causal admission, descriptive agreement/conflict, B0/B1/C1
conditional return estimates and q10/q50/q90 at H, reasons and delayed scoring.
Forecast publication still requires statistical admission. No target/stop hit
probabilities, invented confidence or additional candidate features are included.

2026-12-03 future portability: alternative markets/providers remain DEFERRED.
First validate the current base and the approved analytical boundary. Preserve
stable normalized metric/interface semantics now so future adapter replacement
cannot silently change upper-layer assumptions. No new connector/framework,
market migration or source rewrite is authorized; see the deferred backlog below.

### Roadmap6 order-book extension — planned, one module at a time

2026-12-03 operator clarification adds ALL five book analyses to this phase:
profile by distance -> band imbalance -> concentrations/interior gaps -> sampled
same-price persistence -> fixed-region depletion/recovery. Exact formulas,
canonical units, full shared Settings, numeric TDD oracles, coverage, limits and
predictive integration: versions/v2/contracts/order-book-analysis-plan.md.
This replaces the earlier blanket deferral of depth-band/structure work, not the
separate implementation/study approval gates. No code/test/campaign starts here.

Order after approval: 6.0 audit -> independent contracts/admission -> 6.B0
Settings/input manifest -> 6.B1..6.B5 sequentially -> 6.B6 cached publication/TUI
-> 6.B7 predictor-facing contract -> baseline/evaluation work. Each slice needs
RED/GREEN, one affected acceptance ring, compact evidence and owned-artifact
cleanup before the next. Missing deep input gets a narrow immutable seam, not
another canonical book/collector or rewritten base. All modules retain the SAME
complete SharedSettingsSnapshot Arc; policy changes remain CLOSED-only.

B0/B1/C1's six scalar inputs remain frozen as the first predictive comparison.
Each book family can later be tested sequentially against a frozen comparator
under a separately preregistered finite trial/chronology/budget. No automatic
model-input expansion, holdout reuse for selected winners or agreement-to-profit
probability. Unsupported bands/sample gaps stay explicit; display L20 never
limits analytical depth. Exit requires all five calculator/contract/TUI and
bounded-isolation proofs plus the predictive seam; predictive skill remains a
separate study exit. Alternative providers, event-exact OFI, derivatives of price,
new Risk/execution and raw-history collection remain deferred.

```mermaid
flowchart LR
  A[Existing canonical deep book] --> B[Immutable certified analytical view]
  B --> C[Profile by distance]
  C --> D[Band imbalance]
  C --> E[Concentrations and gaps]
  E --> F[Sampled persistence]
  B --> G[Fixed-region depletion and recovery]
  C --> H[One versioned cached book analysis]
  D --> H
  E --> H
  F --> H
  G --> H
  H --> I[TUI observer]
  H --> J[Versioned predictor input selection]
  J -. separate validation .-> K[Admitted horizon-specific predictor]
```

### Completed follow-up before Roadmap6: public RPI and funding

`restore-public-rpi-and-funding` follows closed5E. Source-local network budgets
and cancellation are repaired. Actual native publication09 contains real funding
and a Ready continuous L1000 RPI book with10 deltas. The same witness exposed
premature funding Stale; final12 selects its existing expiry from full Settings,
with deterministic boundary/failure proof.68 adapter and7 reference checks pass;
strict Clippy16 and V2 architecture/units/boundaries pass. Independent review
accepts source/behavior. Report:versions/v2/audits/public-source-recovery.md.
The earlier RPI/Funding-unavailable dispositions below remain historical, not
today's availability conclusion. Closed5E115/115 stays historical; this is a
separate six-task repair. No Roadmap6, prediction, credential-live, session
recovery, old workspace/load replay or long capture is included.

Validation constraint2026-12-01: use finite, decision-driven executions, reuse
accepted source-bound proofs and classify the first failure before any retry.
External connectivity is separate from internal correctness; continue work
without that dependency while affected source availability remains unproven.
No automatic unchanged retries, pipeline rewrite or exit-gate waiver. Exact
policy: `openspec/changes/complete-market-observation-foundation/design.md`,
"Bounded validation and failure attribution". Phase order is unchanged.

### Current frontier — Roadmap5E CLOSED (115/115)

All original complete-market-observation-foundation tasks are closed. Whole
combined-load9.5 is accepted656, release9.13 approved664 and independent
architecture/data-integrity/performance9.17 approved672. Final675 audits all
22requirements,111scenarios and115tasks, plus13routes/7explicitdeferrals.
Static673 passes;674 removes owned build/data artifacts. No test/build or
source work remains pending. OpenSpec sync/archive is a separate explicit step.

The original60s workload passes rates, burst, blocked-writer, fairness, exact
loss, CPU/wall and memory gates without a budget waiver. Final live/high memory
including producer stacks is11771814/60503601B under64/96MiB; current Slice-C
also passes4/4/8/12MiB. Actual-source ordinary/depth retirement passes in4.1s
under20s. Legacy workers remain process-reaped; individual joins are not claimed.

Source232/protected1078: all131 earlier paths reverse to reviewed preimages;
30normative code anchors remain byte-identical616. The final additions are
compiler-enforced test seams/proofs, not production behavior changes. Complete
Settings Arc and canonical-unit contracts remain. Recording defaults OFF and
active windows remain in RAM. No prediction, Risk, Entry or order execution is
included. Later phases require their own explicit work; do not start them here.

Historical563/594 FAIL and640 admission-workflow deviation remain recorded;
no unique cause or future-host timing guarantee follows. RPI/Funding availability
and credential-live limitations retain accepted source-specific dispositions.
The following older frontier paragraphs retain their historical revisions and
do not override this closure. Reports:versions/v2/audits/roadmap-5e-completion.md
andversions/v2/audits/RESUME.md.

Accepted prior-revision gates:9.11 workspace468,9.12 compatibility481,9.15
credential fixture-default568. Reuse their exact source-bound evidence. RPI
memory custody535 and batching558 are accepted components inside total8MiB;
563's changed-source combined run has zero RPI capture loss but still FAILS its
5ms literal wall maximum:15.533ms, matched CPU0.221ms. No unique cause is proved.
Do not substitute CPU for wall or repeat unchanged qualification.

Public campaign594 completes330.002865s of actual acquisition and330 composite
cache refreshes with zero delays. Normal book retains1000 levels/side with L20
visualization; normal/futures/Spot/current-OI counters show continuing data.
F1 has two reported periods, history60 rows/recordingOFF and liquidation13 family
observations with one final retained-window sample. RPI REST bootstrap and latest
Funding Policy timeout remain explicit source-specific unavailability. No
algorithm defect or blanket provider outage is inferred.

594 remains FAIL: its later20s cleanup predicate was not disambiguated. The
probe had not repeated production's disabled maintenance. Test-only correction
and604 local forced-missed-plan proof PASS146ms;606 independently accepts this
component and reuse of completed acquisition, not594 graceful cleanup or whole9.14.
No330s replay. Source scope224/1081: only one existing test registration and
three compiler-enforced test files; production worker remains byte-exact300lines.
Current600 source/physical bindings and601 strict Clippy are accepted;607 retires
owned Cargo output and losslessly compresses verbose logs after verification.

Separate595 exact-route GETs return HTTP200 outside the sandbox: funding2.55s;
exchangeInfo3.03s and above the diagnostic1MiB body cap. Different client/TLS/
proxy/timeout paths prevent unique attribution. Native defaults750ms RPI/2s
public sampled requests require a bounded source-I/O assessment together with
cancellation/stop/memory contracts; do not blindly raise budgets or disable TLS.
Keep hot processing and asynchronous external-I/O limits separate.

The source-I/O inspection is now documented in
versions/v2/audits/public-transport-limits.md: RPI REST4MiB, sampled REST1MiB,
different cancellation obligations; no speculative timeout/source change.
609/610 map all13 routes to value leaves and10 mandated public field groups.
Raw-frame and formula-invocation counts are not additional9.14 gates. Real
cleanup remains an applicable9.17 lifecycle obligation, not a new9.14 exit.
RPI/Funding may remain explicitly unavailable with their existing evidence.

Independent612 accepts original9.14 using those scopes and explicit unavailable
dispositions. Source inspection resolves ProviderBasis6 as admitted provider-fact
observations in generation1, excluding quality and timer checkpoints; request7
and2periods remain separate. No new test/build/provider request was needed.
Native594 remains FAIL and real cleanup remains a9.17 lifecycle obligation.

Independent617 accepts documentary task9.16:615 maps107JSON scopes and all112
Markdown scope documents (13human-only);616 maps22 normative requirements,
111scenarios and115tasks with source/proof/review/disposition. All13 source/value
chains and actual consumer boundaries are mapped.95JSON scopes link actual
artifact path sets, one retains1001 protected identities without source changes,
and11 previously unassociated scopes have independent documentary resolution.
Historical RED-only, diagnostic, failed and superseded stages are not promoted.
Two documentary findings are corrected; no new test/build/request/source change.

Next: select an exact missing9.13 release-ring/replay measurement and complete
9.17's independent architecture/data-integrity/performance audit, including the
applicable real-source lifecycle gap.9.5's original5ms wall maximum and9.18 full
closure remain unqualified. Read versions/v2/audits/performance-proof-frontier.md
before another execution; do not restart resolved RPI custody/capture work or
repeat accepted9.14/9.16. No kernel/pipeline rewrite,
new actor, duplicate collector, old approved-test replay or prediction work.
Report:versions/v2/audits/public-observation-live.md. Exact continuation:
versions/v2/audits/RESUME.md. All older frontier paragraphs below are historical.

Current9.13 work item619: one new complete-family semantic replay measurement,
reusing accepted fixtures and full Settings. Only2cfg(test) preimages/4new files;
230scoped/1079protected. Production/old-test bodies unchanged.32 complete public
API calls after exact route/L1000/outcome preflight; old tiny32-call proof reused.
No equivalent frozen5D cohort, allocation or whole-ring PASS is invented.
Build600s/1.5GiB; native60s/root8MiB128files/output1MiB each, no automatic retry.
Read versions/v2/audits/semantic-replay-measurement-plan.md. Existing9.5/9.13/
9.17/9.18 exit gates and Phase6 deferral remain unchanged.

### Historical frontier — functional workspace accepted (107/115)

Original9.11 is independently accepted468: current464/465 each2690PASS/0FAIL/
151ignored,77.5749s/76.6889s, including4doctests.209source/1087protected andall9
physicalartifacts match. No live Binance optin selected; rootignored andowned
wrapperchildren are catalogued separately. No new queue, Settings DTO or source
rewrite. Negative lineage preserves foreign provenance without positive source
authority. See versions/v2/audits/functional-workspace.md and
versions/v2/contracts/rejection-accounting.md.

Eight original gates remain OPEN:9.5 and9.12–9.18. Next9.12 maps current and
previously accepted parser/contract/property/replay/restart/crash/saturation/
loss/retention/OFF/wire evidence; execute only an actual missing proof. Reuse
accepted9.11; do not rerun it because generated artifacts were cleaned. Original
9.5 retains its failed recorder-pressure/nonCPU qualification; no unchanged full
retry or silent budget waiver. Public provider evidence remains9.14 and must
classify DNS/connection/rate-limit failures separately. No Phase6/whole-goal
completion. Exact continuation:versions/v2/audits/RESUME.md.
All older frontier paragraphs below are historical.

### Historical frontier — quality accepted (106/115)

Original9.10 is independently accepted391;106/115 tasks are complete. Nine remain:
9.5 and9.11–9.18. Quality report:versions/v2/audits/quality-gate.md. Current196
scoped/1093protected sources preserve the kernel; format, Clippy ON/OFF, Rustdoc,
architecture/runtime/units/size/V1 guards, bounded plaintext scanning and strict
OpenSpec pass. Four mechanical extractions and explicit compiler-test-only
classification resolve the recorded size/format debt; no production limit waiver.
Original9.4 remains accepted;9.5 is OPEN;9.6 recording is accepted364.
During9.11, first run398 stopped at the console binary (138passed/6failed).
Reviewed401 repairs actual Settings composition by separating General/Sources/
Positioning presentation; no fixture weakening, provider change or pipeline
rewrite. Root529->518;197source/1093protected, six original assertions unchanged,
12 focused passes406. Current workspace pair is still required;106/115 remains.
See versions/v2/contracts/operator-source-controls.md for F9 and page behavior.

Original9.7 is accepted311 with the full source contract pack;9.8 is accepted308
with both implemented-architecture ADRs.9.9 operator documentation is accepted314. Component297 independently accepts113 scoped/1148 protected sources,
103 files below300 and ten unchanged exact legacy ceilings. One local RED/GREEN
and six new controls prove General-traffic headroom in the existing loss FIFO,
actual FIFO/fullSettings ownership, bounded capacity and permit cleanup. No
approved behavior case was repeated; ON/OFF Clippy and affected guards pass.

Production now reserves32 of the existing minimum64 loss slots against General
traffic. No new queue, actor, pending slot, native command/schema or Settings DTO.
OFF uses the original std channel types/factory. This is bounded headroom, not
lossless admission. See versions/v2/contracts/depth-loss-headroom.md.

One reviewed execution301 used original60s/10x/burst/blocked-writer workload and
LOCAL inputs, with zero Binance requests. It terminated in62.08s without timeout;
owned processes and temporary root were cleaned. It FAILS the earlier RPI retained
capture loss assertion. By58s its recorder reported433drops/369lineage overflow
near the8MiB byte cap, while live RPI ingress had0drops and a continuous L1000 book.
One RPI literal-body maximum10376us exceeds5000us; that same item used322us CPU
and10377us paired wall. This proves a non-CPU interval, not its unique scheduler,
lock or syscall cause. Do not rewrite reducers or blame Binance from that result.

The base depth-gap/D=L+O/fresh-marker, final memory and independent physical
verdicts were not reached. The new depth reservation is component-proved, NOT yet
combined persisted-gap qualified. Diagnostic302 preserves retained body/writer
observations; no unchanged retry or new full-run GO. Next: bounded source review
of confirmed RPI capture pressure and the unproven non-CPU interval; select a
repair only from an actual internal defect. No blind buffer growth, durability
waiver or speculative native API. All original gates and phase order stay intact;
no deferral or full foundation/prediction authority is claimed. Public Binance
proof remains separate9.14. Continue from versions/v2/audits/RESUME.md.


Independent closure work after the accepted vertical slices and9.4: source-based
9.7 contracts/maps,9.8 architecture ADRs and9.9 implemented-only operator docs may
advance while9.5 remains OPEN. Their completion does not qualify a failed load,
change any gate, authorize Phase6 or replace9.6/9.10–9.18. Runtime qualification
and documentation join at the final report/audit. This follows explicit dependency
review305; task numbering alone does not create a PASS9.5 prerequisite for docs.

Confirmed operator findings312 are advancing independently under9.17. Scope315
now bounds ordinary console I/O with one100ms deadline/1MiB reply and makes failed
receipts visibly LAST SNAPSHOT/NO SNAPSHOT instead of current LIVE PUBLIC. Matrix329
records19 new local passes and five quality checks; independently accepted331.
Current source is123 scoped/1145 protected. Cleanup330 retired154MiB of owned
Cargo outputs; compact proofs remain. Existing decoder, policy queries, Ctrl+P, Settings and backend
pipeline remain unchanged. This does not close whole9.17 or original9.5.

Source-controls component332/345 is independently accepted346. Settings3/s now
shows a separate aligned Sources page; F2-F8 each stage one existing flag and open
that page. Typed edits require CLOSED plus feature support, and only existing Apply
persists/publishes the complete shared Settings snapshot. Recording and public feed
stay separate. OC1 is a bounded external policy view, not internal configuration or
live-source proof. The query replaces other Settings policy reads within the same
100ms allowance. Legacy base wire, accepted transport and all collectors remain
unchanged. See versions/v2/contracts/operator-source-controls.md.

Three genuine REDs led to18 new focused PASS plus five quality checks. Four exact
promotions/eleven new modules give138 scoped/1141 protected paths. Busy roots shrink;
new files stay<300. Existing passed cases were reused, including17 proofs across
only formatter-equivalent export/blank-line adjustments. No Binance/live/load case
was run. The confirmed312 operator gaps are repaired by331 and346, but whole9.17,
combined9.5, public and final acceptance remain open at104/115.

Original9.6 is independently accepted364 at105/115. Six new finite local
characterizations provide11 timing/state rows; retained301 contributes24 separate
queue/body rows (16populated/8empty). Report361/362 and
versions/v2/audits/distribution-coverage.md record all eight required categories, clock basis,
bookends, cohort/Settings, sample counts, ranks, readiness, partial/unavailable
quality and limits. No production body was changed: only three test registrations
and four new modules;144scoped/1139protected, five qualitychecks pass. Passed
measurements were reused after correcting only two new incoherent-fixture cases.
The sole32-request HTTP cohort used an authorized local socket environment after
a correctly classified sandboxEPERM; no Binance/DNS/credentials or unchangedretry.

RPI10376us/433capture drops remain failures; observed metric-ready includes
cadence/scheduling, recorder timing includes close/readback, and local5us source
age is supplied fixture data. This recording task does not qualify9.5/9.13/public
or workspace gates. The subsequent9.10 quality gate is now accepted391. Finding363
was corrected only in its old RPI fixture inputs;371 passes with all assertions
and production validation preserved. No approved market case was repeated and no
Binance connection was used. Next is9.11 current functional workspace evidence,
with finite runs, live opt-in tests ignored and external failures classified
separately. Public/live qualification remains9.14. Exact continuation:
versions/v2/audits/RESUME.md.

Current functional closure9.11 remains open106/115. Local421 exposed four
fixture/setup defects accepted430 and two negative-lineage defects repaired in
431/436. Four new unit controls435 and both original lost1/five-loss cases440
pass. Exact per-port source/tuple proof441 and two final consecutive workspace
runs remain pending. No Binance request or source rewrite occurred. Negative
provenance is isolated from admission/physical/point authority, keeps full
origin Settings at validation and never acquires the active recorder binding.
See versions/v2/contracts/rejection-accounting.md and the current RESUME section.

### Historical frontier — marker preparation accepted; local failures isolated (101/115)

The goal is active. Original9.4 stays COMPLETE; original9.5 stays OPEN and14 original
tasks9.5–9.18 remain. Current matrix173/acceptance174 bind52 source/1188 protected,
43 unique component PASS/18 RED witnesses, four new controls and eight quality
checks. No accepted cases were repeated. Production code is unchanged from163.

163 was one controlled-source60s campaign, without a Binance connection. It now
persists650/650 history rows with0loss, reads the finalRPIordinal65001 withno loss,
and misses0 sampled50ms ticks. All livefamily losses are0 and sampled durable
burst floors pass. Full qualification still FAILS: wall body maxima Trade7082us,
RPI79675us,Reference5576us exceed5000us; Reference/Liquidation each have one
within-load unbound fact; the final fresh base persistence witness is absent.
Do not attribute these controlled local findings to Binance connectivity.

165–174 fixes test preparation only: observe both evidence/nativebase backlogs0
and no native error before the original single fresh marker, within the same5s
wait. The final physical assertion, canonical+1, rates/budgets/coverage and12drain
predicates remain intact. Add explicit marker diagnostics before that assertion.
Queue metadata remains preparation, not a persistence guarantee or unique cause.

Next classify actual binding failure branches before a narrow safe production
repair; do not introduce a cached/current-epoch fallback or rebind unknown work.
Separately identify matched processing CPU/wall causes before changing a hotspot;
no CPU substitution or wall-budget waiver. No further full retry is approved.
Provider/network failures belong to separate live task9.14 and must retain actual
external failure evidence. Follow versions/v2/audits/failure-classification.md.
Cleanup176 removed about500MiB, verified30 log members and preserved all2095 real
files/source hashes. No owned test/build remains. Exact continuation:
versions/v2/audits/RESUME.md; evidence: versions/v2/audits/joint-load.md.
All frontier paragraphs below are historical.

### Historical frontier — original9.5 history/recording composition accepted (101/115)

Independent stage2 acceptance06 qualifies dataset-only history with recordingON.
Report: versions/v2/audits/joint-recording.md; matrix05 binds one new first-pass
release characterization and nine focused quality checks. Three historical facts
persist with0loss and no current-OI/metric-input mutation. Exact8base canonical
inputs/8evidence rows are read after native joins and physical capture completion.
The54-file capture is176295bytes. No earlier accepted proof was reexecuted.

Existing Rust changes are test-only: two registrations and one visibility keyword.
Current baseline1209 =matrix05.source9 +manifest.protected1200; all hashes match.
Cleanup07 removes about500MiB and preserves2095real runtime files/Settings/datasets.
Earlier joint-saturation23/24 remains accepted, including the narrow recordingOFF
RPI fix, counted2s ten-family mixture and four unique proofs. Do not rerun them.

Original9.5 stays OPEN;14tasks9.5–9.18 remain and the full foundation is incomplete.
Next is the SAME combined60s saturation, burst, blocked writer, exact loss/service,
queue/timing distributions, current evidence and independent persistence gate.
The proposed implementation detail is versions/v2/audits/joint-saturation-measurements-plan.md;
it has no Rust source-scope approval yet. Reuse the existing RecorderTestGate and
DEV test-support feature; avoid a new FIFO/durability workaround. Exact manifest
and independent read-only scope review precede new timing/gate hooks. No original
gate is relaxed or deferred. Continue from versions/v2/audits/RESUME.md.
All earlier frontier paragraphs below are historical.

### Historical frontier — original9.4 accepted; original9.5 next (101/115)

Original9.4 is COMPLETE by independent physical acceptance11. Report:
versions/v2/audits/combined-lifecycle.md. Matrix10 binds6 new passing lifecycle
composition cases and9 focused quality checks; no approved original case was
reexecuted. Seven scoped files remain below300lines;1190 protected paths match.
The sole existing-file edit appends a cfg(test) registration; all production
implementation bytes remain unchanged. Ledger04 maps every9.4 obligation to new
in-flight Settings/pair/capture interleavings and unchanged accepted component
cancellation, restart/crash and clean-close evidence.08 records only the reviewed
byte-identical test-helper rename, preserving its module identity and test proofs.

101/115 tasks closed;14open original9.5–9.18. Roadmap5E remains INCOMPLETE.
Next is original9.5 combined10x saturation, declared bursts and blocked writers.
Original9.3 stays closed. No external blocker, pending approval or review finding.
Generated target and owned temporaries are retired after acceptance; real data,
Settings and compact evidence remain. Continuation: versions/v2/audits/RESUME.md.
All frontier paragraphs below are historical and superseded by this acceptance.


### Historical frontier — original9.3 accepted; original9.4 next (100/115)

Original9.3 is COMPLETE by independent physical acceptance25. Report:
versions/v2/audits/observed-publication.md. Matrix24 records59 unique PASS
(25new/34 directly affected),16 genuine RED nowGREEN,9 focused quality checks,
24Rust paths below300lines,1165protected and2 literal governance registrations.
Observed Reference/OI/RPI metrics are independently recomputed and qualified
against their actual selected inputs, owner/root clocks and copied publication
gates. Exact selected losses preserve unrelated metrics; unknown context remains
explicit. Runtime gates are captured once; canonical processing is unchanged.
One reviewed literal-constructor lint reconciliation preserves tested behavior;
tested/current hashes remain distinct. Prior accepted9.3 campaigns were reused.

100/115 tasks closed;15open original9.4–9.18. Roadmap5E remains INCOMPLETE.
Next is9.4 Settings/lifecycle/restart/shutdown validation, not prediction or Entry.
Recording remains optionalOFF with active RAM windows. No external blocker,
pending approval or outstanding review finding. Continuation:
versions/v2/audits/RESUME.md. Generated artifacts are retired after acceptance;
real data and compact evidence remain. All frontier paragraphs below are historical
and superseded by this acceptance.


### Historical frontier — selected OI causal application accepted; finish original9.3 (99/115)

Selected OI causal application is independently ACCEPTED24. Report:
versions/v2/audits/oi-causal-application.md. Matrix23 binds146unique PASS
(17new/129affected),17 genuine RED nowGREEN,9 current quality checks,12source/
1165protected; all scoped files<300lines. Retained current/quality write order
and exact O1 selected mark identities drive the same existing pure reducer and
comparisons. Public readers, combined capture order and legacy replay remain
unchanged; a private permutation preserves error indices into public captures.
Missing cold/control/selected evidence and unobserved terminal mark consumption
remain explicit unknowns. No actor/queue/parser/writer/codec or recording rewrite.
Cleanup25 preserves all real runtime files; accepted build artifacts are retired.

Full original9.3 remains OPEN for observed point/RPI and terminal OI publication,
exact selected-dependency losses and final combined proof. Do not infer an owner
refresh clock from root publication time or recreate live authority from portable
labels. Reuse existing snapshots and causal evidence. Then9.4–9.18 follow canonical
order. Full goal PAUSED BY USER/INCOMPLETE;99/115 closed,16open. No external blocker,
pending approval, live build/test/audit. Continuation: versions/v2/audits/RESUME.md;
next current source baseline1177. Original9.1/9.2 and all-family origins accepted.
The 2026-11-16 pause/cleanup made no production changes and ran no tests. Raw
validation logs are losslessly archived; receipts and retrieval instructions
are in the continuation document and versions/v2/audits/disk-cleanup-2026-11-16.json.

### Historical frontier — recorded provenance accepted; finish original 9.3 (99/115)

The recorded input/source provenance component is independently ACCEPTED48.
Report: versions/v2/audits/recorded-input-provenance.md. Matrix47 records563 unique
PASS (435 dataset/128 service;38 new/525 existing),30 explicit ignored opt-ins,
9 quality checks,47 source paths/1,116 protected and19 new files below300 lines.
One unused test import is the only reconciled source delta; tests were not rerun
for that change. Original64KiB loss-shadow and32-per-family limits remain intact.
The exact localhost timeout proof passed after authorized sandbox escalation.
Cleanup49 removed704,528,384 generated bytes;2,095 real runtime files unchanged.

Original9.3 remains OPEN for observed point/RPI publication qualification, precise
selected-dependency loss effects, schema2 readable disposition, structured global
semantic origins and legacy family assessment compatibility with recorded-at.
Combined preflight honors the new clock; do not claim every old standalone family
API already does. Continue those SAME9.3 requirements, then9.4–9.18 in order.
No external blocker/permission pending, new phase, mandatory archive or old-session
recovery. RAM windows, optional recordingOFF, full Settings, canonical units,
analyticalL1000, passive TUI and typed Settings/session/Ctrl+P are unchanged.
Authoritative continuation: versions/v2/audits/RESUME.md. Next source union1,163.

All earlier frontier paragraphs below are historical and superseded here.

### Historical frontier — original9.3 composition accepted; provenance/origins next (99/115)

Original9.3 recorded input/source provenance is IN PROGRESS under
versions/v2/contracts/manifests/recorded-input-provenance-source.json and.md.
The reviewed47path scope preserves old byte bodies, extends optional lazy recording
with bounded original input/RPI policy and source-loss metadata, and reuses
existing workers/queues. Final qualification/schema2/global-origin work stays
inside the SAME9.3 exit gate; no later phase is activated.

Original9.3 full-Settings composition is independently ACCEPTED21. Report:
versions/v2/audits/combined-semantic-composition.md. Matrix20 binds134UNIQUEPASS
(19new115oldaffected),9same-sourcequalitygates,20source/1124protected and416
datasetselectors. FiveactualREDs nowGREEN; exactlegacyoracles/folds retained.
The offline sibling reuses Reference/OI/liquidation/F1/F2/F3/RPIreplayers with
separate reconstructed,conditional,recorded-only anddivergent outcomes. Full9.3
remainsOPEN forrecorded9.1provenance,precisequalification,base2disposition and
structuredglobalsemanticorigins. No laterphaseactivated ornewcompletiongate.
Cleanup22 afterphysical21 removed231,092,224generatedbytes; all2,095realruntime
files unchanged. Nextsourceunion1,144; authoritativecontinuation inV2audits/RESUME.

Original9.3 common assessment component is independently ACCEPTED16. Report:
versions/v2/audits/combined-replay-assessment.md. Matrix15 binds71UNIQUEPASS
(8new/63old affected),9same-sourcequalitygates,4source/1129protected and397
dataset selectors. Five actual REDs nowGREEN: future reference admission, base
evidence and nonhistorical loss, untimed loss overflow, wrong-family diagnostics.
Original clocks/order/APIs are preserved. Full9.3 remains OPEN: full-Settings
family composition, optional9.1 context, schema2/3 supported dispositions,
formula/loss/first-divergence proof. No extra gate or phase completion claim.
Cleanup17 removed229,855,232generated bytes after physical acceptance; target/
ownedtmp absent,2,095realruntimefiles unchanged. Prior assessment union1,133.

Original9.2 is COMPLETE by independent22 acceptance. Report:
versions/v2/audits/incremental-publication.md. Matrix21 binds12source paths,
1119protected,194UNIQUEPASS on the same final artifacts, all3original meaningful
REDs nowGREEN and9scopedqualitygates. Inventories307adapter/155core/1158service
retain prior selectors. All5new Rust files are below300lines;prior9.2union1131.

Unrelated trades/readers reuse the unchanged canonical checksum; accepted book
updates refresh it alongside existing cached levels. Snapshot attempts consume
the existing10,000us cadence even on contention, retaining dirty state for retry.
The actual owner trace checks EVERY ordinary interval using a real stop boundary,
with all64updates completed; startup/final drain retain lifecycle semantics.
Source/Settings/formulas/sequence/wire and original9.1 validity remain intact.

Next REQUIRED is ORIGINAL9.3: combined semantic replay over base schema2/3 plus
companion records, causal ordering, unchanged original receive clocks, exact
family loss effects, deterministic formulas and first-divergent-path reporting.
Carry the declared9.1 input/fact/quality context through its existing optional
recording/replay seams; no always-on history, old-session restore or new pipeline.
Then9.4–9.18 follow in order.16tasks remain OPEN;whole5E/foundation INCOMPLETE.

Original9.3 execution order is recorded in versions/v2/contracts/manifests/
combined-replay-assessment.md: common assessment causality and additive family
composition are accepted; optional9.1 fact/quality provenance and structured
semantic origins follow, then complete combined compatibility/loss/formula
evidence and independent review. The first
exact source manifest protects1,129 existing paths; it is not a new completion
gate and cannot close9.3 alone. Later product phases remain deferred.

No external blocker or pending approval. RAM windows, recordingOFF, full shared
Settings, canonical units, analyticalL1000 and Ctrl+P remain. Owned build/tmp
outputs are ephemeral; cleanup23 after physical review22 removed589,676,544bytes
and5,022generated files;source/runtime data are unchanged. Authoritative continuation:
versions/v2/audits/RESUME.md. Do not rebuild accepted checks for a removed cache.

All older frontier/progress sections below are HISTORICAL and superseded here.

### Accepted 9.1 point-data vertical; remaining 9.1 open (97/115)

The complete declared mark/OI producer/admission/application/publication vertical
is independently ACCEPTED32. Report: versions/v2/audits/point-data-currency.md.
Matrix31 binds160 unique passing checks (seven original RED now GREEN,33new,
120other affected), nine scoped quality gates and inventories385domain/1112service.
Source79/protected1014, including exact guard paths and a truthful family-quality
assertion amendment; no original numeric/raw/stale oracle was weakened. Results
retain actual artifact/source identities and explicit reuse reviews.

Failed/queued/quality-only attempts cannot certify old numeric caches. Successful
data admission and actual owner commit witnesses are separate. Point recovery
works within an epoch; relative OI needs two trusted post-gap points. Captured
source quality has a shared ordinal and recoverable veto. Full Settings and
independent trade/unrelated branches remain intact. The optional point-quality
section is in-memory only; currency does not prove native provider time.

Cleanup33 removes572,039,168 allocated bytes/4602files after independent physical
review. Target/owned tmp absent. No cache-driven test recampaign. Current continuation:
versions/v2/audits/RESUME.md. Original8.7–8.12 remain accepted; all18section9 tasks
stay OPEN. No external blocker or phase completion claim.

Remaining work order: explicit native/fallback time evidence -> shared physical-
route retirement distinct from role losses/admission -> scoped/foreign loss and
boundary qualification, typed public trade facts/full family matrix ->9.2–9.18.
Exit gate stays the complete original9.1 composition/independence contract; later
phases remain deferred until their dependencies pass. Preserve active RAM windows,
recording optional OFF, full Settings, canonical units, analyticalL1000 and Ctrl+P.

### Current 9.1 shared currency fence — independently accepted (97/115)

The existing trade control now uses one shared checked writer/revision mechanism.
Typed source/loss/recovery policies remain byte-exact and each future logical
control can own an independent fence. This is coherence, not data admission or
application authority. It does not serialize producers. Captured mark generation
and canonical mark-time ordering remain accepted earlier prerequisites.

Report: versions/v2/audits/currency-fence.md. Matrix10/acceptance11 bind45UNIQUE
passes (9new/structural+36affected), nine quality gates,6source/1065protected/doc1,
and1075 selectors retaining all1069 old ones. Three structural characterizations
pass before/after extraction; no behavior RED is claimed. Measured structure
152->160 bytes and writer stack16->24 are explicit. Cleanup12 removes556MB/
4054files; target/owned tmp absent. Next baseline union1072 is in RESUME.md.

Next9.1: explicit trusted producer namespaces and full Settings checks before
mark/OI metadata mutation; successful-enqueue frontiers separate from quality and
failed sends; actual applied point witnesses; scoped/physical-retirement policy
and the complete family matrix. Then9.2–9.18. All18combined tasks remain OPEN.
No new nontrade authority, live/performance/workspace exit or later phase is
claimed. RAM windows, recording optional OFF, L1000 and operator controls remain.

### Earlier accepted 9.1 mark-time ordering — independently accepted (97/115)

This supersedes the earlier within-provenance opaque-sequence rule for marks.
Real rich marks can omit E, causing receive-time-derived sequence, then supply E
with raw-millisecond sequence under the same provenance. Both service retirement
and the existing pure OI mark predicate now order canonical event/receive clocks;
both must increase within the existing same-generation/source scope. Original
IDs, Settings, timestamps, formulas and current-OI counter order remain exact.
New-generation clock resets and independent shared continuation remain legal.
Canonical fallback order does not prove native timestamp quality.

Report: versions/v2/audits/mark-time-order.md; matrix14/acceptance17 bind51UNIQUE
executed passes (8new+43affected), four source paths/1063protected/one contract,
inventories382domain/1066service and nine scoped quality gates. Cleanup16 frees
569MB/4520files; target/owned tmp absent. No accepted behavior is repeated for
cache deletion. Next frozen baseline union1068 is explicit in RESUME.md.

Remaining9.1: coherent successful-admission and actual committed mark/index/OI
point witnesses; native/fallback time and quality/data epoch separation; scoped
loss and typed trade facts; full family/quality matrix. Then9.2–9.18 in order.
Exit gate remains all specified composition/independence proofs; whole9.1 and all
18combined tasks stay OPEN97/115. No prediction/Risk/Entry or old-session recovery.
Active RAM windows, optional recording OFF, full Settings, analytical L1000 and
operator controls remain the product boundary.

### Earlier accepted 9.1 captured mark generation — independently accepted (97/115)

Real mark frames now retain their captured attempt generation and exact frame
association through existing canonical acceptance. MarketWorker retains an
independent market clock across replacement/disable. Missing, foreign, mismatched
or noncausal transport context cannot fall back to generation1 or fabricate loss
lineage. The explicit legacy entry remains compatible. Full Settings, original
opaque IDs/clocks/payload, primary kernel and existing queues remain intact.

Report: versions/v2/audits/mark-transport-generation.md. Matrix29/acceptance30:
32UNIQUE=15new+17affected, source16/protected1049, inventories292/1058 and9 scoped
quality gates pass. Cases executed on16 are reused against25 only under24 exact
test-only equivalence; no functional resampling. Root formatting/ceilings remain
explicit9.10 debt, with no newly introduced formatting debt. Cleanup31 frees575MB;
target/owned tmp are absent. No approved campaign is repeated for deleted cache.

Remaining9.1: coherent successful-admission and actual committed point witnesses,
quality/data epoch separation, missing-time/comparability semantics, scoped loss,
public typed trade facts and the full family matrix. Then9.2–9.18. Related physical
transport clocks must not become global family-loss vetoes. Whole9.1/all18combined
tasks remain OPEN97/115; RAM windows, optional recording OFF, full Settings,
analytical L1000 and operator controls remain the boundary.

### Historical 9.1 OI-consumer mark retirement (ordering superseded above) — independently accepted (97/115)

The existing OI owner now validates its full shared Settings and mark scope/order
before mutation. Only Applied advances its rejection floor; cold state seeds
rejection metadata, never live authority. Optional OI refusal preserves shared
continuation. Actual parser alternatives retain unlike opaque sequences: within
one provenance compare sequence; across provenance compare canonical event time.
Receive time increases within an epoch; mark/OI epochs remain independent.

Report: versions/v2/audits/oi-mark-retirement.md. Source manifest admits6 paths/
1052 protected. Matrix38/acceptance39 qualify33UNIQUE (11new+22affected),1048
inventory and8quality gates. Cases executed on23 are reused against35 only under
30 byte-exact payload and34 exact helper-move proofs. Preserve FIRST findings,
the superseded synthetic alias and guard failures. Cleanup40 removes555MB;
target/owned tmp are absent. Do not rerun approved checks for a deleted cache.

Remaining9.1: actual mark transport generation, coherent mark/OI admission and
committed point witnesses, qualified mark/index and OI metrics, scoped loss,
public typed trade facts and the full family/quality matrix. Then9.2–9.18.
Whole9.1/all18 combined tasks remain OPEN97/115. Active RAM windows, optional
recording OFF, same full Settings, L1000 and operator controls remain unchanged.

### Current 9.1 live-reference currency — independently accepted (97/115)

Live Spot/perpetual reference-input currency is independently ACCEPTED21.
Report: versions/v2/audits/reference-basis-currency.md. Exact scope:
versions/v2/contracts/manifests/reference-basis-currency.md and source JSON.
Evidence reference-basis-currency-2026-11-15/matrix20 binds74UNIQUE checks:
72 final executions and two unchanged query proofs reused.17new tests plus57
concretely affected cases pass;21source/1033protected paths,1037selectors and
all quality gates are verified. No earlier126-case trade campaign was repeated.

Selected price facts require actual post-cache-commit witnesses, exact admission/
bit/Arc/input identity, current independent source frontiers and the correct
schema/metric/formula/unit/window. Cold point inputs need two fresh actual
commits; queued rows or unrelated updates cannot mint proof. A failed same-epoch
update preserves a valid older publication. Raw facts, clocks, periods, formulas,
legacy codecs and the existing family-wide loss veto are unchanged.

Remaining9.1 order: independent mark/OI and non-trade source counter scope;
exact scoped/foreign loss and checkpoints created during loss; typed public
executed-trade facts/currency quality; full family/quality matrix. Then9.2–9.18.
Whole9.1/all18combined tasks remain OPEN97/115. Qualified-publication replay9.3,
public live9.14 and credential opt-in9.15 are not claimed. Keep active RAM
windows, optional recordingOFF, full Settings and idle output cleanup.



### Earlier accepted 9.1 trade-source currency (97/115)

The trade-source correction is independently ACCEPTED36; focused qualification passes. Exact28source/1022protected paths and126UNIQUE
checks are bound in evidence/trade-counter-currency-2026-11-15/35-qualification-matrix.json.
Report: versions/v2/audits/trade-counter-currency.md. Scope:
versions/v2/contracts/manifests/trade-counter-currency.md. Execution contract:
versions/v2/contracts/observation-source-currency.md.

Compatibility Spot/Futures counters no longer compete with rich Futures recovery.
Successful admission, applied witness and lifetime loss remain separate; coherent
publication includes family telemetry. One fresh row cannot certify restored
contributions; the stronger FIRST30RED->FIRST33GREEN pins unknown raw2 versus
unpublished values, then a genuine generation reset publishes new quantity1.
53concretely affected cases were refreshed;73 unaffected proofs are reused.

Remaining9.1: live spot/perpetual reference-input currency; independent mark/OI
and non-trade source-counter scope; exact loss
attribution including foreign contexts and checkpoints first created during loss;
typed public executed-trade facts/currency quality; complete family/quality matrix.
These precede9.2–9.18. Whole9.1 and all18combined tasks remain OPEN97/115. Public
live proof9.14, credentials opt-in9.15 and old-session recovery deferral remain
unchanged. Keep active RAM windows, optional recordingOFF and full Settings.
Remove owned generated outputs after validation; do not replay accepted checks
merely because their executable/cache was removed.



### Earlier accepted 9.1 loss qualification and RPI reset (97/115)

The publication-loss/RPI-reset correction is independently ACCEPTED15. Required
loss vetoes qualify only six scalar identities in five declared live dependency
groups; recorder-only failures preserve healthy online authority. A rejected
first input from a newer RPI generation no longer exposes retired cache values.
Facts, source clocks, input identities, fixed historical periods and owner caches
remain intact. Codecs/schemas/validators are unchanged; valid legacy cold state
is inspected separately from corrected live producer behavior.

Eight admitted paths/1,034 protected paths are exact. All 67 distinct narrow and
impact checks pass, with 31 prior passes reused and only the amended failure
plus 35 unrun checks continued. All eight quality gates pass. FIRST failures,
three explicit selector renames/module moves and exact oracle-reuse proof remain
in audits/evidence/publication-loss-authority-2026-11-15/. Report and exact scope:
versions/v2/audits/publication-loss-authority.md and contracts/manifests/
publication-loss-authority-source.json. Accepted idle-reference freshness remains
reused. The inherited continuation test shrinks 413->377 lines; remaining file
ceiling debt belongs to 9.10, not a global waiver.

9.1 remains OPEN: generation-safe reopening before send/consume, cached-input
lineage including restored older caches, route-specific generation currency,
qualification of a boundary first created during loss, typed executed-trade
companion facts and the remaining family/quality matrix still require proof.
Do not equate independent source counters or infer qualified publication replay
from record-only replay (9.3). Complete 9.1 before 9.2–9.18. No live qualification,
prediction or old-session recovery is claimed. All checkboxes remain 97/115.
Clean generated outputs while idle; never rerun accepted checks merely for cache.


### Historical frontier —8.12 accepted; combined9 next (97/115)

Original8.12 is independently ACCEPTED76: healthy baseline plus six FIRST
missing/rejected F2/F3 cases and seven separate post-reap semantic verifiers
PASS on one source/artifact. Exact13baseinputs/13evidence records, all expected
fresh healthy facts, independent normal/RPI L1000, full Settings provenance,
operator wire/value/clock checks and actual lifecycle/persistence proofs pass.
Report versions/v2/audits/joint-credential-isolation.md; evidence75matrix/76audit.

Source scope17paths/1019protected: only test registrations/helpers and three
external provider fixtures; no production body/API/Settings/wire change. Strict
Clippy,982positiveinventory and allstaticgates pass. Inherited setup formatting
debt remains explicitly for9.10. No accepted8.11 campaigns were repeated.

Maximum accounted requested live/peak10,674,748/10,890,409bytes under64/96MiB;
sampled capture262,232bytes/88entries under16MiB/512. Detached evidence/projection
workers retain process-reap authority, not a false native-join claim. Historical
FIRST08/44/52/61 findings and diagnostics remain preserved;52causeunproven.

Cleanup77 removed519,782,400allocated bytes/2,527generated target files. Four
small failed roots were archived byte-exactly (645,137bytes) with hash manifests,
then removed fromtmp. Target absent, no jobs remain; real data/settings/V1 and
compact evidence preserved. Artifact66SHA9db211f24f2fef69f002307a61dc5a2a2d1e3885741fa46c60ff60aee66fbe84
is retired historical evidence, not a runnable binary. Do not rebuild/rerun
accepted tests merely because the cache was removed.

Supported phase remains Roadmap5E. Work order: accepted8.11 ->accepted8.12 ->
all18combined9 tasks, beginning9.1 composition/failure independence. Complete
foundation is still OPEN97/115; no claim of live-Binance qualification. Public
live proof remains9.14, credential-live opt-in9.15, history recovery deferred,
RAM windows/recording optionalOFF/full Settings/Ctrl+P unchanged. Earlier dated
progress notes below are superseded for the current frontier.

### Historical frontier —8.11 accepted;8.12 next (96/115)

Original8.11 and the nine-path observation-owner wakeup are independently
ACCEPTED59. No blocking findings remain. FIRST21new behavior/resource/native
proofs,27affected lifecycle/queue regressions and9qualification cases pass,
plus the literal deny-network probe. Source9/protected1013/V1 boundaries hold.

ONE default/uninstrumented F3 real60s pass:600ticks650stress+2seeds/60peers,
5sburst,0miss/0loss;queue993us/body24us,trade182/33us. Accounted requested
live/high22,381,315/22,392,578bytes include7,586,000bytes custody and pass the
original64/96MiB gates. Bound650 admission CPU1/3/15us and wall1/3/16us,
0alloc; F2real60s queue1054/body53us. Shared-load/Slice-C/exactOFF pass.
Retained recording/wire/replay/access proofs are accepted unchanged. These
fixtures do not establish real-Binance readiness or the old92,123us cause.

Report versions/v2/audits/observation-owner-wakeup.md; evidence56matrix,
58integrity/59independentacceptance/60cleanup. Physical48 was verified before
retirement. Cleanup removed553,938,944allocated bytes/3,986files; target and
owned temporary outputs are absent, no jobs remain. Source/settings/realdata/
compactproofs/V1 are preserved. Do not rerun accepted tests for a deleted cache.

Progress96/115,19open. Next REQUIRED is8.12 joint credential-family failure/
absence isolation using additive scope/TDD; then all18 combined9 tasks. Full
5E/foundation goal remains active and incomplete. No prediction/Risk/Entry,
new history, queue rewrite or unrelated refactor. Historical sections below
retain their original evidence and are superseded for the current work order.

### Current8.11 source invariant — observation-owner wakeup TDD

Receiver-wait dominance and current polling-without-notify source justify a
prospective data-ready wakeup invariant, not historical-cause attribution.
Exact9path/1013protected plan: versions/v2/contracts/manifests/
observation-owner-wakeup.md/-source.json. Shared pending/token signal per
existing ingress/receiver; accepted-only sender wrapper covers all families;
gate weak links cover directclose/finalpublisher. Preserve1ms fallback/fairness/
shutdown/data/fullSettings/old gates; charge whole weak backing, not just header.
Primitive FIRSTRED4/4 -> GREEN8/0 accepted; integration FIRSTRED2/4 matched.
Minimal sender/gate GREEN and frozen runtime/resource/native oracles await source
review before fresh17artifact. Owner.run and fixed charge remain unchanged;
actualbound-owner proofs and affected compatibility rings precede qualification. Reuse unrelated accepted tests; no new clockscope.
Complete8.11 ->8.12 ->combined9 remains order,95/115. Target retained only during this active TDD validation batch; clean when idle.

### Timestamp-only diagnostics — independently ACCEPTED27,2026-11-15

The exact7path/1011protected WallOnly scope is closed as diagnostics only.
FIRST08RED4FULLcharacterizationsPASS/3WallFAIL -> FIRST13GREEN7PASS; old59pure
checks/sixpriornative roles stayreused. FIRST20new3s and ONE22real60s arms PASS.
600100ms ticks650stress+2seeds60peers/5sdoubleburst/0misses;3768events form
1256complete wall flows,652reported/604quality,0loss/fault/pending/rejection.
CPU is explicitly unavailable/None, not0; threads/C/S/P/Q/fullArc stay intact.
F3queue13874us/body112us; trade1555/65us; originalf.verify/joins/64and96MiB PASS.
Worstrequest486 held1–2us,receiver13869–13871us,postpop2–3us. LoopStart16431us
elapsedgap contains enqueue, but sleep/OS/historicalcause is not established.
23strictquality/25static/V1/fiveguards/OpenSpec PASS;27manualindependentacceptance.
28cleanup removed553648128allocatedB/3976files; target/temps absent, no jobs.
Report versions/v2/audits/top-position-wall-witness.md. Original8.11 stillOPEN95/115;
no furtherclockprofile, unchangedstandardretry or historical-cause claim admitted.

Next concrete source invariant is accepted-data wakeup of an idle owner. Current
source polls without such notification; receiver wait dominates both measured
arms. Independent26prospective-note review accepts DESIGN/TEST hypothesis only.
Before productionauthority: map exact shared-ingress/receiver/owner/lifecycle
ownership and frozen seams, inspect library wake semantics, create narrow
manifest/TDD. Prove waiting-owner wake, no lost wake during enqueue/wait race,
preserved fallback/fairness/shutdown/bounds/fullSettings and non-waiting admission.
Do not rewrite queues/add workers/history or assume this fixes old92123us.
No wakeup implementation or run is admitted yet.8.11 qualification/review ->8.12
->combined9 remains order; all unrelated accepted proofs stayreused.

### Sustained queue diagnostics — independently ACCEPTED35,2026-11-15

The exact7path/1008protected campaign is closed as diagnostics only. FIRST13pure
GREEN passes after12+1newRED; old46checks/fourshortnativeroles remain reused.
FIRST25new3s calibration and ONE27real60s campaign PASS:600ticks100ms,
650stress+2seedfacts/60peers/five-secondburst/0missedperiods;3765events form
1255complete same-key CPU-covered flows,652reported/603quality,0loss or faults.
F3snapshotqueue2359us/body409us; trade1399/389us; originalf.verify and actual
joins pass. Worstrequest356 held0–1us, receiver2356–2358us, post-pop1–2us.
These are correlated quantized-clock bounds, not an old92ms cause or CPU subtraction.
28strictquality/34static/format/fiveguards/OpenSpec/physicalV1 PASS;35manual
independentacceptance.20E0277compile failure and32generic-parser verifier failure
remain preserved. Report versions/v2/audits/top-position-queue-campaign.md.
37cleanup removed553578496allocatedB/3976generatedfiles; target and ownedtemps
are absent. Source/Settings/realdata/compact proofs remain. No workload running.
Original8.11 is stillOPEN95/115: standard queue92123us is unresolved. No actual
source defect, production patch, further profiler or unchanged standard retry is
admitted. Next safe work is a NEW prospective failing-event evidence proposal
or a concrete source-invariant test.36-observation-difference-note.md records
actual idle-path CPU-probe differences and an unadmitted possible hypothesis;
it is not implementation authority. Independent review must evaluate it first.
Complete8.11 qualification/review ->8.12 ->combined9 remains the work order.

### Queue-witness current evidence — independently ACCEPTED92,2026-11-15

Diagnostic scope18paths/994protected is closed by independent review92.
Distinct proofs:17bounds+22correlation+2context+5newcapture=46pure checks,
plus three controlled native roles54/56/58 and corrected passive88. All old
approved checks were reused; the only native retry followed a proven source fix.
FIRST60passive trace contention is preserved:16diagnostic losses/8pending,
117matched/125ages; it did not reach finalf.verify. FIRST75newRED0/5 then
FIRST81GREEN5/0 demonstrate the correction: one preallocated512-event buffer,
nonblocking capture and cold correlation only after actual worker joins.
Corrected88:62facts/3peers/0misses,378events/126complete flows,0trace losses,
0pending/fault/busy/owner drops, maxliteral3090us, originalf.verify and joins PASS.
Producer held2507–2508us vs residence773–776us; receiver held1–2us vs residence
2393–2395us; Q24795 precedes observed send-return26941 by2146us. Bounds are
quantized-clock observations; no actual channel-return or old92ms-cause claim.
90strict Clippy/rustdoc and91format/fiveguards/strictOpenSpec/V12718files PASS.
93cleanup removed553512960allocatedbytes/3976generatedfiles and the empty
failed namespace; all compiled targets are absent. Source/Settings/realdata/
first-failure receipts remain. Report versions/v2/audits/top-position-queue-witness.md.
Original8.11 stays OPEN95/115: the unchanged standard still failed queue92123us.
Next is a NEW prospective causal scope, not another blind standard retry. The
fixed256flow/512event short recorder does not cover60seconds. Preserve original
stamps, gates, source semantics, fullArc, controls, RAM windows and L1000.
Order remains evidence-based causal work/minimal justified fix -> separately
admitted standard qualification ->complete8.11 review ->8.12 ->combined9.

### Historical frontier —8.11 latency finding; other F3 exits accepted;95/115

Authoritative progress: **95/115 complete,20 open**. Original8.7/8.8/8.9 and
full F3 production integration8.10 are independently accepted.8.10 evidence:
versions/v2/audits/top-position-runtime.md, acceptance41. Current82paths/
895protected;53newpure+FIRST3native PASS, exact P1 readback/observed-gate replay,
source-local missing/rejected access across Settings/capture, strict quality/
five guards/V1 and exact physical helper reversals. No real key/network used.

Next REQUIRED8.11: F3 fixture-default saturation, sustained async source/owner
workload, blocked-recorder isolation, enabled wire/readback costs, original
affected release/OFF equivalence and independent measured exit. Keep original
budgets/cadences/workloads. First service/partition component independently
ACCEPTED13: top-position-release-2026-11-14,6paths/975protected, both FIRST cases
PASS;650handoffs0alloc, owner/publicationp99=3us, original memory/latency gates,
strict/static/V1 and actual joins pass. Report versions/v2/audits/top-position-release.md.
Do not repeat it or accepted8.10 cases. Async7paths/979protected has FIRST
pure2/short PASS, but two60s load attempts FAIL. Diagnostic13 measures F3 queue
77124us/body55902us (limits50000/5000),652facts/0loss; trade60/0loss meets gates.
Cause is unproven; no more blind long retries. Strict06/failure-integrity14 pass,
not performance acceptance. Report versions/v2/audits/top-position-async.md.
Short timing diagnostic independently ACCEPTED10,4paths/984protected:
3s/62F3facts/3peers, flags0/missed0, actual joins. Same-event Ordinary115us
wall/15us CPU, ordinal1786->1787; the37us CPU maximum is a different event.
It does NOT explain the prior55.902ms breach or qualify async. No blind retry.
Independent recorder isolation ACCEPTED08,3paths/987protected: FIRST native
PASS35live/32stored/3recording-only losses,64trade rows/base persist before F3
release, actual joins/readback/cleanup and strict/static/V1. Report top-position-
recording-isolation.md under versions/v2/audits/. Do not rerun it.
Wire component ACCEPTED08,2paths/989protected: full3934B tp1 roundtrip,
10k encoding mean/p99=30.327/56.333us and cache1.678/3.709us meet original
250/50us limits; actual closures/strict/static/V1 pass. No repeated F3 cases.
All FIVE selected original release/OFF gates PASS once, exact six-section golden
f259ebf47f7bb6b94d9f30a27758c356e3413cd59d84643478e1663be2745b96 retained.
Closing09static found one inherited format line. Approved1edited/990protected
whitespace-only amendment keeps all tokens/oracles: owner/run299->300lines.
Selected gates independently ACCEPTED17: fresh12builds/13artifacts/15metadata/
16static verify the exact whitespace-only change,991current hashes/four physical
binaries, formatting/secrecy/V1/five guards. Strict quality is reused under that
verified disposition; five PASS cases were not rerun. Cleanup18 removed the whole
V2 target1158254592allocatedbytes after all workloads terminal. Only failed async
qualification plus dependent independent full8.11 review remain within8.11.
Further timing work needs paired same-event actual item-body boundaries/typed
identity/processing ordinal, separately manifested. No production patch is justified.
Actual-body witness is installed in eleven reviewed paths/987protected:
four existing hooks/registrations and seven test-only siblings. FIRST pure RED
2PASS/17FAIL -> FIRST GREEN19PASS, independently accepted; exact existing-body
reversal and unchanged pure oracles are recorded in17-integrated-source.json.
After user-requested idle cleanup20/21, fresh22 no-run build PASS and25 exact
inventory proves old841selectors unchanged plus19pure/2native,862unique total.
FIRST27short PASS62reported/3trade/63quality, independently accepted. FIRST29
instrumented profile FAIL: one driver period missed, maxlate114964us. It records
652F3/60trade/0loss, F3queue18666/body147us,1314correlated completions/flags0;
finalf.verify NOT reached. Old55.902msbody cause remains unknown.30strict and
31static/V1/fiveguards PASS. No retry, production fix or qualification claim.
Driver witness6/995 independently ACCEPTED33. FIRSTpure15GREEN, FIRSTshort27
and FIRSTinstrumented29profile PASS:600ticks650stress+2seeds60peers,0misses/
losses, F3queue25780/body3687us,1315completebodywitnesses/flags0. Exact gate
max57164us at tick438 is paired with full same-tick points.30strict/31static/
physicalV1/fiveguards PASS; old862selectors unchanged plus15pure/2native.
Report versions/v2/audits/top-position-driver-witness.md. Prior failures and
unknowncause remain historical; no production fix or diagnostic qualification.
Prospectively declared ZERO-edit/1001protected standard requalification06 FAILS:
652F3/60trade/0loss, original600tick/cadence checks pass first, F3queue92123us/
body1126us. Original50ms queue assertion fails; memory/explicitfinish reports not
reached. Failure-integrity07 independently accepted08, no retry or OS-cause claim.
Report versions/v2/audits/top-position-requalification.md.09cleanup removed
553279488allocatedbytes/3976generatedfiles and empty failed root, allcurrent
binary paths absent, source/realdata/compact proof preserved.95/115 remains.
Next QUEUE-only causal witness: original construction stamp persists before
actualenqueue and across retries; currentage includes producer-held plus receiver
wait. Do NOT reset timestamp/threshold. Reuse existing OwnerPoint observer and
observe send/pop as brackets (pop can precede sendreturn), plus exact original
queue-age reading/typed identity/fullArc. Discovery note10-next-queue-witness.md
in requalification evidence is NOT a source manifest or execution permission.
Queue witness18/994 is now independently ACCEPTED92 as short diagnostics only;
see the current evidence section above.46pure checks/four native roles,
90strict/91static PASS;93removed generatedtarget553512960allocatedbytes.
No new60s/standard run is admitted;256flow/512event capacity is short-only.
8.12/combined9 keep order and remain gated by complete8.11 review.
Report: versions/v2/audits/top-position-body-witness.md. Evidence directory:
top-position-body-witness-2026-11-15 under V2 audits.
Real-key live proof remains opt-in/unavailable. Then8.12 joint credential-family
failure isolation ->combined9. No narrower component substitutes for these gates.

User cache policy: generated build/temp outputs are ephemeral, removed after
validation batches while idle.42cleanup removed this batch’s entire V2 target;
current binary paths are absent and compact source/hash/run receipts remain.
Rebuild only when new validation requires execution, record fresh artifacts/
inventory and resource admission, and clean afterward. Source/Settings/real
market data/V1 remain preserved; no large history is required.

Same full Settings Arc, active RAM windows, optional/fresh OFF recording, Ctrl+P,
F1g/J/K, F2u/U/I, F3v/V/Y and L1000 remain. Global9.10file-ceiling/workspace/full
performance/live/combined audits are still required; no whole5E/goal completion
claim. Exact continuation: versions/v2/audits/RESUME.md.

### Historical8.7 / intermediate8.8 frontier — superseded

Authoritative progress: **92/115 complete,23open**. Original8.7 is independently
ACCEPTED102 (top-account-runtime-2026-11-14). Dedicated typed F2 source/custody,
full-Settings owner, cached two-period change, optional companion/replay, final
publication/access veto, passive ta1 view and usable CLOSED-only TP1 Settings
controls are implemented. Settings u/U/I stage enable/poll/max-age; a applies.
Ctrl+P and F1 g/J/K remain. F1/F2 policy refresh shares one absolute100ms allowance.
Credential is separate process-only capability; default Missing refuses before
sampler spawn/binding/I/O, and rejected access cannot heal through Settings/capture.
Actual runtime14/publication18/controls19/native3 PASS; dedicated lazy recorder6
was accepted separately. StrictClippy/rustdoc97, fiveguards98, final99/100 and
static101 pass.79source/800protected exact; V1 physical2718-file baseline unchanged.
No approved campaign was repeated. Historical89access failure/root is preserved;
only its test-driver Pending-maintenance/ownership defect was corrected and
failed selector95 rerun. No production lifecycle rewrite was required.

**Next8.8**, with its original fixture-default, opt-in credential live proof when
available, saturation, replay, benchmark, extension-off equivalence and independent
F2-exit gates. Do not repeat accepted8.7 cases without a concrete relevant change.
F3/8.9–8.11 and combined9 remain OPEN. Active RAM windows; recording optional/
freshOFF; no prediction/trading or old-session recovery scope. Contract/report:
versions/v2/contracts/top-account-runtime.md; versions/v2/audits/top-account-runtime.md.
Continuation: versions/v2/audits/RESUME.md.

Original8.8 first test-only service/saturation component independently ACCEPTED10
(top-account-release-2026-11-14): full32 preserving/peer plus650 mapper+owner
measurement PASS once, zero handoff allocations, owner-publication p99=2us,
original budgets and strict/scope/V1 checks PASS. Full8.8 remains OPEN92/115.
Actual asynchronous F2 component now independently ACCEPTED13
(top-account-async-2026-11-14): first real60s/burst PASS652facts/60canonical peers,
zero loss/missed ticks, queue max1474us and accounted live/high22,345,037/22,357,022bytes within
original ceilings; actual shutdown/receipt/root proofs, strict/scope/V1 PASS.
New startup helper corrects only a copied test driver's missing independent F2
acknowledgement; production already loops maintenance. Failed06receipt/root stay
preserved. Reuse accepted pure/short/long and first8.8 service cases.
Blocked F2 recorder component independently ACCEPTED13
(top-account-recording-isolation-2026-11-14):35live facts/32recorded/3exactlocal
recording losses, raw/change authoritative,64peer trades and base record flush
before F2release;35,499B owned residue removed after joins/readback. First single-
trade flush expectation failure remains preserved; corrected64-row stimulus
matches unchanged non-sampled writer. No production rewrite.
F2-enabled operator component independently ACCEPTED09
(top-account-wire-load-2026-11-14): full3942B ta1 frame round-trips, samefullArc,
encoding mean/p99=29.346/41.083us; actual cache=1.544/2.167us, within original
250/50us budgets. Strict/static/V1/cleanup PASS. Reuse both accepted components.
Remaining8.8: three affected original load/recorder gates, two current frozen OFF
variants and independent fullF2 exit; no full-script recampaign. Protected RPI,
canonical, base dataset and base245 operator proofs reused. Full8.8 OPEN92/115.

### Historical component frontier — superseded by current acceptance

Authoritative progress: **91/115 complete,24 open**. Task8.5 and the full F1 slice
are independently ACCEPTED11 in positioning-release-ring-2026-11-03 evidence.
Task8.4 remains accepted214. Full evidence matrix:
`versions/v2/audits/positioning-f1-exit.md`.

F1 now has accepted failure/lifecycle, preserving saturation, independent recording
loss, deterministic optional replay, actual asynchronous delivery, public collection,
performance and compatibility proofs. One real Binance BTCUSDT receipt preserves
ratio2.6166, provider fractions, clocks and provenance; raw is Authoritative, while
its single-period change correctly remains Warming. The real60s synthetic stress
proof delivers652facts/60canonical peers with zero loss. All seven remaining
original release steps pass once; exact frozen golden24/default26 are reused.
Actual native shutdown, absent temporary residue, strict Clippy, scope/boundaries,
V1 read-only and strict OpenSpec checks pass. First failures remain preserved.

Proof limits remain explicit: one public period is not sustained/all-source9.14;
queue maximum is a p99 upper bound where no distribution was sampled; original
memory exclusions and post-exit rather than peak-storage checks remain. The
selected release cases do not claim the entire original script was executed.
No successful F1 proof needs repeating without a new relevant change or failure.

Task8.6 is independently ACCEPTED26: top-account-contract component15 plus
sampled-credential-transport component26. Population/period RED/GREEN, safe opaque
credential, exact header,401/403,429, secret-safe diagnostics, cancellation,
absolute deadline, body bounds and independent fixture availability are proved.
Transport GREEN19tests PASS once plus credential3 characterization reused;
strict Clippy/rustdoc/boundary/OpenSpec and source/protected hashes PASS.
Report: versions/v2/audits/sampled-credential-transport.md. No real key/API call.

Next order:8.7 optional production F2 sampler/custody/controller, bounded change,
optional records/replay and passive row ->8.8 independent F2 exit ->8.9–8.11
separate F3 position population ->8.12 cross-family isolation ->combined9.
Actual adapter missing-key admission is accepted18. Task8.7 still must prove
runtime availability/publication and end-to-end secret exclusion.
Authenticated live proofs remain opt-in. Capture and review exact staged source
preimages before production integration. No kernel/controller/recorder rewrite
or new universal framework is authorized. Reuse accepted F1/pure/transport proofs.

Task8.7 adapter stage independently ACCEPTED18: versions/v2/audits/
top-account-worker.md, exact ten paths/794 protected. Actual8pure+7shared-admission+
6native=21PASS, strict Clippy/doc/guards PASS. Missing credential refuses before
thread/bind/I/O; real fixture header/parser, provenance, local401/403/429,
cancellation, deferral and exactly-once retirement pass. No real Binance key/call.
Next: one explicit runtime/domain/record/UI integration amendment retaining full
Settings Arc and existing additive seams. Full8.7/8.8 remain open. No blind rerun
of accepted transport/sampler/F1 proofs. User resumed on2026-11-14. Current
branch: codex/integrate-top-account-observation from consolidated main fa86059.

Current8.7 integration order: pure normalized F2 fact/series -> value-free quality
and qualified owner -> optional F2 record/context/replay -> actual source/runtime
publication -> passive operator row and actual OFF/ON/secrecy -> original8.8 exit.
Exact first domain scope: versions/v2/contracts/manifests/top-account-domain.md/
source.json, seven product paths plus two exact touch-map governance files/839
protected. Missing later links remain REQUIRED8.7,
not deferred or completed by a pure component. No universal framework migration.

Task8.7 pure F2 domain is independently ACCEPTED15 (top-account-domain-2026-11-14).
Distinct normalized fact and bounded two-period RatioChangeV1 preserve population,
canonical units, full Settings Arc and causal revisions. Actual22new+244broader
PASS/4ignored; strict Clippy/doc/boundaries/units/OpenSpec pass. Consolidated HEAD
omits V1: explicit pre-source filesystem guard now passes; old Git equivalence
is unavailable and not asserted. Exact source10/protected839 remain unchanged.
Report: versions/v2/audits/top-account-domain.md. Next: operational quality and
qualified owner, then optional causal records/replay and actual runtime/TUI
connections. Original8.7/8.8 stay OPEN91/115; no task completion by pure output.

Task8.7 pure quality/qualified-owner independently ACCEPTED28: versions/v2/contracts/manifests/top-account-owner.md/
source.json,13product+2governance paths/850 protected. Pure value-free operational
quality and qualified F2 owner retain full Arc, original request/application order,
generation-sticky original missing/rejected access fact and cached arithmetic.
Actual41new+266broaderPASS/4ignored; strict currentClippy/doc/guards PASS.
A pre-GREEN P2 at ordinal exhaustion has targetedRED18/GREEN23 and exactmoveproof.
Report: versions/v2/audits/top-account-owner.md. Then original
record/replay/runtime/operator integration remains REQUIRED; no whole-task closure
or generic kernel/framework migration follows from this domain stage.

Task8.7 pure optional record/context/owner replay independently ACCEPTED32:
versions/v2/audits/top-account-record.md, evidence/top-account-record-2026-11-14/.
Exact25source/867protected;33new+343broaderPASS/4ignored, strict quality/guards
PASS. Distinct payload16/17, optional T1 actual application/admission context and
metric7 preserve old bytes/ordering/fullArc. Replay reuses the accepted F2 owner,
checks each saved metric and retains original access refusal. No runtime or
native recorder integration is implied. Full8.7/8.8 remain OPEN91/115.

User resumed on2026-11-14 to complete original8.7; accepted components reused.
No pending parent workload or permission remains. Next: exact reviewed dedicated
lazy recorder admission, then source/runtime/publication and final ingress-context
replay, passive TUI, actual OFF/ON/secrecy, then original8.8 exits. Recording stays
optional/freshOFF; no accepted campaign should be repeated without a new cause.
Dedicated lazy-admission component now independently ACCEPTED24: versions/v2/audits/top-account-integration.md;6newnativePASS, strict/guardsPASS, sixsource/832protected. Remaining8.7 production integration proposed in versions/v2/contracts/manifests/top-account-runtime.md/source.json. Full8.7/8.8 still OPEN91/115. Continuation: versions/v2/audits/RESUME.md.

All modules retain the same complete immutable Settings Arc. Active windows stay
in RAM; recording is optional/freshOFF, saved preferences exact, old-session
recovery/journals/checkpoints deferred9. No prediction or trading scope is added.
Continuation: `versions/v2/audits/RESUME.md`.

### Historical component notes — superseded by the current frontier

The diagnostic now reproduces the failure:11 has176PASS/1FAIL/5ignored, ordered
phase stamps show abort-call completion155449us and handshake exit3147423us.
Independent diagnostic12 accepts this bounded localization, not successful
socket shutdown or a claim about native TLS internals. The exact eleven-path
positioning-rpi-tls-fix.md/source.json proposes an RPI-only explicit Rustls
connector, strict pinned roots/name verification and normal None/native routing
preserved. TDD policy RED and original fresh-process TLS GREEN precede widening;
all other F1 exits remain required. No correction source is authorized by proposal.

### Historical task8.4 integration stages — superseded by current status

The44-path integration scope in versions/v2/contracts/manifests/positioning-change-integration.md
and its source manifest connects the accepted series to existing F1 state,
operational qualification, optional immutable companion, M1 admission-time
recording, specific deterministic replay and snapshot-only GC1 console output.
Dependency order: domain authority -> specific codec/replay -> actual owner/
publication/TUI -> actual OFF/ON/compatibility/independent full8.4 exit. Settings,
source/controller and other families stay frozen; no new kernel framework.
Pure component accepted18 is reused. Domain StageA is independently accepted20.
StageB16 paths have production authority22/51; checked application order passes32
and the wider domain passes38 (240active/4ignored). G1 codec passes48 (six new
plus14 legacy pure cases) after SOURCE43/admission47. Dedicated lazy recording
and contextual semantic replay are implemented at SOURCE66 with source approval70.
Actual71 passes eight pure replay cases and four separately admitted native cases.
Clippy67/docs68/static69 pass; component independently ACCEPTED72, not full8.4 closure.
C has staged source authority73 for18 exact paths. C1 paired assessment API
has intendedRED77, SOURCE79/approval82, actual84twoPUREPASS plus240domainPASS/
4ignored. DomainstrictClippy85/docs86/static87 pass; C1 independentlyACCEPTED88.
C2 proceeds under73 plus a two-path diagnostic amendment91: repeated qualification
of already suppressed Ready/None retains SourceUnavailable only with nonauthoritative
raw; no number resurrection or weaker identity/finite guards. Exact refreshed
preimages are recorded. Compiled93 has two qualifier and four publication PURE
regressions; the optional snapshot field is present with output still None.
Order: qualifier diagnostic proof -> paired immutable publication/final ingress ->
modern record-once and legacy raw fallback -> GC1/passive console -> actual OFF/ON
and original full8.4 exit. All source/codec/arithmetic/Settings/other-family scope
remains bounded; no phase or task is closed by this amendment.
C2A is independently ACCEPTED103 at97/101 (qual2, pub4, domain242/4ignored,
paired2PASS; strict98/99/static102PASS). C2B record-once is implemented111 after
109native metric-countRED;115actual pipeline ON/OFFnative1PASSeach and6PUREPASS.
112Clippy/113docs/116static pass; one precise old enabled-test metric expectation
evolved under104 with exactreversepreimage, all raw/OFF/count/bounds preserved.
C2B independently ACCEPTED118. Publication-context component is independently
ACCEPTED139 at source132/results136: qualifier9/runtime7/publication-replay6/
owner-replay8 PASS, plus244 domain PASS/4ignored; strict133/134/static137/138 pass.
The immutable snapshot retains the actual ingress generation/authority used in
publication; conditional replay reconstructs raw fields and float bits before
qualification. Layout6104->6120 bytes (+16), not full-budget/performance acceptance.
No per-tick archive or old-session recovery is required.
C3 GC1/passive console is independently ACCEPTED171 at source167/results169.
Actual7 GC1/5 regression/10 runtime/4 old-raw/53 observation-view cases PASS;
strict164/165/static170 pass, protected723 exact. First GC1 version1 has28fields;
rawga1 unchanged, old sections own the original byte budget. Next: actual C4
two-period/OFF-ON/legacy/retained-publication-context proofs and original full8.4
exits. Those remain incomplete; no performance or full-task acceptance follows.
Full8.4 stays OPEN88/115;
8.5/F2/F3/combined9 retain their original exit gates, and old-session restore
remains deferred9. The optional M1 stores actual apply time, never silently
substituting receive time. No narrower8.4 closure follows from an intermediate
component or recording-disabled proof alone.


### Historical task8.3 acceptance — superseded by the current frontier

Authoritative progress: **88/115 complete,27open**. Goal ACTIVE. Independent
operator review73 accepts actual71 Unix GREEN (one pass, no timeout), after
66 behavioral RED exposed532.3865ms and a test-only accepted-socket mode fix68.
Production transport stayed unchanged; every original bound/assertion remains.
Controller89, owner39, contract23, custody/quality, Settings16, legacy08 and
optional-recording13 jointly satisfy8.3, including raw persistence/replay.
Do not repeat these accepted components or their native workloads.

Next8.4: versioned descriptive RatioChangeV1, bounded two-period predecessor,
causal revision/generation semantics and deterministic semantic replay. Review
exact paths/preimages before production edits; theory and RED precede behavior.
Then8.5 must close TLS09, busy teardown/shutdown failure, source live/load and
original compatibility budgets before F2/F3. F1,5E and the whole goal remain open.
Active windows stay in memory; recording optional/freshOFF; old-session recovery
remains deferred9. Full Settings Arc, CLOSED edits, Ctrl+P and L1000 remain.
Proof/continuation: versions/v2/audits/positioning-operator.md and RESUME.md.

## Historical work order — superseded by the current frontier

Authoritative progress: **88/115 complete,27open**. Supported phase: Roadmap5E.
Slices A-E and8.1/8.2/8.3 are accepted. Task8.4 is active (A/B accepted, C underway); F2/F3 not started.

The actual F1 controller/runtime component is independently ACCEPTED89 at
SOURCE74:25 source paths (eight existing/seventeen new),157 protected predecessors
and lock exact. It connects successful Ctrl+P epochs, latest full Settings Arc,
dedicated lifecycle, original-request custody, preserving delivery/exact ack,
bounded retirement and generation-aware publication. Reuse it; no controller,
owner, parser, sampler, Settings or codec reimplementation is required.

Current proof:73pure31 +76native2 +79owner5/custody10 =48 selected cases PASS.
78strict/81docs/85ORIGINAL frozen equivalence/86actual build/87scoped checks PASS.
The six-section settings/kernel/evidence/queues/wire/dataset golden remains
f259ebf47f7bb6b94d9f30a27758c356e3413cd59d84643478e1663be2745b96.
This is component acceptance, not full runtime/adapter, live or performance proof.
Report/continuation: versions/v2/audits/positioning-controller.md and RESUME.md.

Next:8.4 pure component ACCEPTED18 at source14, actual17:15purePASS,
1separatelyadmittedlegacyfilePASS and227widerdomainPASS/4ignored; strict/static
checks pass. Only positioning.rs registration, new pure module/tests/theory and
approved literal governance classifications changed. No production owner,
Settings, adapter, record or console integration is claimed. Next exact reviewed
amendments must connect operational quality, versioned immutable output, optional
records, deterministic semantic replay and passive TUI before8.4 can close.
Report: versions/v2/audits/positioning-change.md.8.5 then closes F1 before F2/F3
and combined task9; all original exit requirements remain.

Retained: TLS09 measured2.014426s vs1.250s; isolated15 did not repair it.8.5 needs
bounded phase instrumentation, no blind retry/warmup/threshold changes. Busy
teardown plus shutdown failure still needs a dedicated regression.9.10 retains
five older size findings plus an existing RPI fixture424->427 (+3isolated-field
lines, reverse-patch SHA exact), without waiver/global ceiling PASS. New Rust and
touched production stay<=300; no unrelated old-test migration.

Active operation/context windows stay **in memory**, expired contributions leave,
and cold startup refills from current observations. Recording optional/freshOFF;
saved preferences exact. Old-session recovery/native restoration stays DEFERRED9,
not an acquisition prerequisite. No archive deletion, prediction or live-order
work. Full immutable Settings Arc, CLOSED controls, Ctrl+P and normalL1000 remain.

## 1. Authority and scope

This is the only active product roadmap. V1 is closed reference material:
inspect it only for characterization, replay, and proven formulas. Do not add
new V1 code, tests, UI, or behavior. Every active implementation belongs under
versions/v2/.

V2 is a local-first, simulation-only, headless decision system. The console
renders market and domain state only from versioned snapshots and is never a
trading authority. It is also the deliberately small operator input surface
for Settings candidates and typed session/public-data lifecycle commands; the
headless runtime validates and owns every resulting state transition.

## 2. Non-negotiable rules

1. Settings are explicit, versioned, persisted, and immutable while a session
   is open.
2. Ingestion, canonical state, continuous Position Risk, and supervision never
   wait for storage, recovery, diagnostics, or rendering.
3. Intelligence proposes; Execution evaluates; Risk can veto; only final
   Decision may request Shadow execution.
4. Missing, stale, disputed, or late authority is explicit. No hidden neutral
   value, one-basis-point fallback, or invented horizon is allowed.
5. Every module requires tests, a public contract, a failure policy, and
   latency/queue evidence.
6. Live execution is unreachable and disabled by default.
7. The console never calculates trading logic or mutates domain state locally.
   Its only write-side authority is sending typed Settings, session, and
   public-market-data lifecycle commands through the runtime control port.

### V2 evolution and extension contract

V2 evolves through a **stable kernel plus additive extensions**. This contract
applies to every phase, module, source, metric, model, Risk rule, execution
adapter, dataset, replay path, and operator view; it is not limited to market
data or Roadmap 5E.

The stable kernel is the behavior already closed by an earlier roadmap gate:
public contracts, Settings authority, the canonical and supervision critical
path, existing adapters, bounded handoffs, persisted schemas and readers,
semantic replay, and versioned operator snapshots. Later work may consume that
kernel or attach to an explicit extension seam. It may not silently replace,
relocate, reinterpret, or make the kernel depend on the new capability.

Every production change is classified before implementation as exactly one of:

1. **Additive extension** — the default. A new independently disableable owner
   consumes a stable port or snapshot and publishes a versioned output.
2. **Compatible contract evolution** — an existing boundary gains an
   append-only version or optional capability while prior behavior and readers
   remain valid. This requires characterization and equivalence proof.
3. **Kernel replacement** — an exceptional redesign of closed behavior. It
   requires a separate OpenSpec change, explicit operator approval, migration
   and rollback plans, and new closure evidence. It cannot be hidden inside a
   feature, cleanup, source integration, or file-size task.

Before changing production code, each implementation slice MUST record a
change manifest containing the new capability, inputs, typed outputs, semantic
owner, exact existing files allowed to change and why, downstream consumers,
failure boundary, queue and latency budget, persistence/replay effect,
disable/rollback path, and compatibility proof. Discovering a required touch
outside that manifest stops the slice until its OpenSpec artifacts are amended
and reviewed. "Cleanup while here", broad renames, unrelated moves, and
opportunistic rewrites are forbidden.

New sources and capabilities are delivered as complete vertical slices, one at
a time. A slice is not complete after parsing alone: its normalized contract,
bounded ownership, Settings provenance, failure isolation, online operator status,
tests and measured runtime effect must close before the
next slice depends on it. Shared infrastructure is introduced only from a
proven need in the first slice, remains smaller than its consumers, and cannot
require migrating a working owner merely to obtain uniformity.
Online acceptance must work with recording disabled. Existing optional storage
and replay compatibility remain required when touched; complete old-session
recovery is explicitly deferred to Roadmap9 by the2026-10-29 human decision.

The architectural form is a functional core inside an imperative shell:
external I/O, scheduling, retries, and bounded queues stay in adapters and
services; normalized inputs are immutable; domain reductions are deterministic
and free of I/O; owned bounded state may mutate internally for performance but
cannot mutate or degrade its upstream observations. Cross-source calculations
join normalized snapshots, never adapters or provider payloads. A value is
calculated once by one owner and reused by persistence, replay, the console,
and later analytical layers.

Every extension has an independent availability and failure domain. Disabling,
failing, saturating, or rolling back an extension MUST leave the established
kernel behaviorally equivalent to its frozen baseline. Existing golden replay,
wire/dataset readers, critical-path latency, queue bounds, and authority tests
are mandatory non-regression evidence. Append-only does not mean adding fields
to every shared structure: prefer a companion versioned contract or sidecar
record when a global change would force unrelated consumers to change.

This stability works in both directions: a later lower-layer adapter must satisfy
the versioned normalized fact/metric contracts so analysis and decision consumers
do not change algorithms merely because the provider changed. Units, formula,
population/region, clock/window, source identity, quality and failure meaning are
part of each interface. Same field/type names are insufficient compatibility.
Use versions/v2/contracts/analysis-metric-interfaces.md for the metric inventory.
Missing capabilities never become0 or silently alter a model's feature schema.
Alternative markets/providers remain deferred; no portability framework is built
now, and a conforming source does not inherit predictive admission from Binance.

```mermaid
flowchart LR
  X[External source or new capability] --> A[Typed boundary adapter]
  A --> E[Independent bounded extension owner]
  E --> N[Versioned immutable snapshot]
  N --> P[Persistence and replay]
  N --> O[Read-only operator projection]
  N --> U[Later V2 consumers]

  K[Closed V2 stable kernel] --> S[Stable ports and snapshots]
  S --> E
  K --> C[Canonical and supervision critical path]

  R[Rule: kernel never depends on an extension]
  R -. governs .-> E
  R -. protects .-> C
```

## 3. Dependency graph

~~~mermaid
flowchart TD
  P0[V2-0 Close V1 and inventory] --> P1[V2-1 Foundation contracts]
  P1 --> P2[V2-2 Settings and session boundary]
  P2 --> P3[V2-3 Bounded headless coordinator]
  P3 --> P4[V2-4 Market data and canonical state]
  P4 --> P5[V2-5 Horizon profiles]
  P5 --> P5A[V2-5A Market observability]
  P5A --> P5B[V2-5B Institutional market evidence]
  P5B --> P5BT[V2-5B.22 Telemetry correctness closure]
  P5BT --> P5C[V2-5C Internal measurement units]
  P5C --> P5D[V2-5D Market-data integrity closure]
  P5D --> P5E[V2-5E Market observation completeness]
  P5E --> P6R[V2-6 Research and independent-layer plan]
  P6R --> P6G{Explicit implementation decision}
  P6G -->|Approved slices only| P6[V2-6 Thesis and opportunity]
  P6 --> P7[V2-7 Entry and Position Risk]
  P7 --> P8[V2-8 Execution and Shadow]
  P8 --> P9[V2-9 Audit and replay]
  P9 --> P10[V2-10 Read-only console]
  P10 --> P11[V2-11 Offline acceptance gate]
  P1 -. contracts .-> P3
  P2 -. snapshot .-> P3
  P3 -. lag .-> P4
  P6 -. candidate .-> P7
  P7 -. authority .-> P8
  P9 -. snapshots .-> P10
~~~

The critical path is linear. Parallel work is allowed only after its input
contract is frozen and cannot change earlier authority.

## 4. Ordered phases

### V2-0 — Close V1 and freeze migration

Deliverables: classify every reusable module as reuse, adapt, freeze, or retire;
record consumers, owner, known limitations, characterization coverage, and
rollback condition; archive V1 planning; establish the V2 source boundary.

Exit gate: no active V1 work remains and every migration candidate has test
evidence, a V2 port, an owner, and a rollback condition.

### V2-1 — Foundation contracts and governance

Create the V2 workspace and framework-neutral contracts for normalized events,
monotonic revisions, settings identity, assessment envelopes, authority,
readiness, freshness, failure codes, latency, and ports for market input,
publication, persistence, replay, Risk, Execution, and Shadow.

Add architecture checks, deterministic fixtures for normal/transient/
persistent/stale/missing-payoff/negative-utility scenarios, ADRs, and auditor
records.

Exit gate: V2 core compiles without exchange, storage, or console dependencies
and synthetic input can drive the contracts.

### V2-2 — Settings and session boundary

This is the first operator-facing implementation slice. It establishes the
foundational Settings boundary: venue, currency-pair selector, market type,
execution mode, capital, margin/leverage, notional limits, one operational
forecast/holding profile, fast/slow context windows, initial risk budgets,
explicit fees, and kill-switch policy. Runtime
safety settings are separate. Advanced market-data, execution, and position-
supervision policy fields remain explicit extension work owned by their
downstream phases; they MUST NOT be silently defaulted when those phases begin.

Required behavior: stage edits only while CLOSED; validate the complete
candidate; persist atomically with revision/fingerprint; load into memory on
OPEN; reject edits while OPEN; close without stopping ingestion/supervision;
use a validated venue catalog instead of free text; inject through SettingsPort.
The full candidate, not a field-specific patch, is the unit of authority:
staged values never configure consumers, accepted/applied/loaded identities are
observable, selector edits preserve unrelated values, and fields awaiting Risk
or Execution remain explicitly `persisted, deferred` until those consumers exist.
Every settings-aware internal module receives the same immutable shared
snapshot instance and reads its owned fields directly from that complete
object. A reduced configuration object is not an internal authority. Only an
external adapter may receive a translated boundary DTO, and that DTO records
the source settings revision/fingerprint while restart decisions compare only
the adapter-owned projection.

Exit gate: restart, lock, selector, revision, fingerprint, atomicity, and
injection tests pass; pointer-identity tests prove Runtime, Market, and Context
share and atomically replace one snapshot; settings never block canonical
processing.

### V2-3 — Bounded headless coordinator

Process normalized event -> canonical state -> market/book -> features ->
thesis -> opportunity -> execution -> Entry/Position Risk -> Decision ->
Shadow lifecycle.

The coordinator owns ordering, stage envelopes, deadlines, and explicit
degradation. The critical path keeps canonical state and open-position
supervision in memory and never waits on a consumer. Derived work uses separate
bounded queues:

```text
normalized event
  -> canonical state          critical, no queue wait
  -> Position supervision     critical, no queue wait
  -> publication queue        bounded, coalesced
  -> persistence queue        bounded, can degrade
  -> diagnostics queue        bounded, can drop
```

Each queue exposes capacity, depth, high-water mark, saturation, drops, and
coalesced items. A slow console, storage adapter, recovery worker, or
diagnostic consumer never delays canonical state or supervision. When a queue
is full, the runtime preserves the critical path, applies its declared drop or
coalescing policy, and publishes a visible degradation reason.

Exit gate: delayed-worker tests prove bounded memory, no canonical blocking,
explicit degradation, and measured ingress/canonical/stage lag.

### V2-4 — Market data and canonical state

Adapt public read-only behavior behind V2 ports in this order: market-input
contracts; Binance WebSocket and snapshot adapters; normalized trades/depth/
mark-price events; sequence/gap classification; asynchronous recovery; local
order-book reconstruction; freshness/book validity; bounded market state and
provenance; runtime snapshot and TUI evidence. Binance payloads never leave the
adapter, and Intelligence/Risk never consume raw exchange payloads.

Roadmap 4 must explicitly prove:

- the adapter is asynchronous, bounded, reconnectable, and isolated from the
  domain;
- snapshots and deltas reconstruct one sequence-valid book for L1/L5/L10/L20;
- gaps, stale data, and unavailable authority fail closed and recover without
  blocking canonical ingestion or supervision;
- subscriptions, depth, freshness, missing-data, disagreement, and gap policy
  are persisted Settings and editable only while the session is closed;
- each accepted market-settings revision reconfigures the canonical
  symbol/depth owner, invalidates incompatible evidence, restarts an active
  adapter for a fresh snapshot, and rejects late events from the prior symbol;
- runtime and TUI expose source, sequence, age, validity, recovery, and reason
  from snapshots rather than recomputing them;
- real public-data smoke tests remain read-only, credential-free, and unable to
  reach a live order path.
- the operator surface makes live/offline mode, source, validity, stale state,
  recovery, reason, and safe next action visible with stable aligned columns
  and rows; these presentation principles carry forward to every later phase.

Exit gate: V2 replay matches the characterized reference within declared
tolerances, including valid deltas, gaps, stale data, reconnects, and
unavailable book authority; a bounded public-data smoke test confirms the same
contracts in operation.

### V2-5 — Operational horizon and multi-scale context

Persist one `OperationProfile` as the only authority for target, stop, timeout,
maximum holding, decision cadence, cost, uncertainty, and expiry. The operator
configures the operation horizon only. A versioned `ContextWindowPolicy` derives
the fast market context for order flow, spread, depth, liquidity, and
deterioration, and the slow market context for volatility regime, persistence,
and structural conditions. Derived context windows are visible and
reproducible, but are not independently editable or able to authorize an entry.

Keep `lookback window`, `forecast horizon`, `holding limit`, and `decision
cadence` as distinct concepts. Measure the effective signal life and candidate
coverage instead of assuming that a fixed number of minutes is predictive.
Changing the operation horizon selects a policy-derived context configuration;
it must not leave stale fast/slow windows from the previous operation horizon.
Use multi-scale volatility aggregation as context, informed by HAR-RV, without
mistaking it for proof of directional profitability. Order-flow evidence must
remain freshness- and depth-aware, consistent with microstructure research.

Exit gate: the operation/context contract, readiness and coverage measures,
signal-life analysis, barrier-authority tests, unavailable-payoff behavior,
cost/uncertainty reconciliation, and read-only operator evidence pass. No
context window may create an entry authority or hide an unavailable payoff.

### V2-5A — Real-market observability slice

Pull forward only the market/book foundation of the later console phase now
that Roadmaps 4 and 5 expose stable source snapshots. Publish one bounded,
versioned `MarketVisualSnapshot` owned by the runtime with current trade, mark,
mid, microprice, an explicitly referenced price change, spread, depth
imbalance, realized-volatility context, a coalesced price series, and a bounded
order-book ladder with cumulative quote depth.

The canonical pipeline emits one reusable processed market observation. A
capacity-one non-blocking bypass feeds a secondary visual projector; late
visual consumers lose frames rather than delaying canonical processing,
supervision, or later decision modules. Snapshot clients read a published
cache and never lock runtime state.

Render a dedicated Market workspace with a current-price header, price
direction, a primary bid/ask ladder, proportional depth bars, context metrics,
provenance, freshness, sequence validity, gaps, and recovery reasons. Do not
allocate operator space to an observed-price chart: current price and referenced
change already communicate the operational fact, while the remaining region is
reserved for versioned Thesis, Opportunity, and Risk snapshots only after those
modules exist. The console may scale depth bars and select a viewport, but it
must not calculate market features, health, opportunity, targets, utility, or
trading authority. The runtime keeps the bounded series transport-compatible
until a separate snapshot-schema migration removes or repurposes it.
Settings distinguishes the editable selected pair/depth from the canonical
runtime-applied pair/depth. Market reports applied depth, received rows, and
the balanced row viewport actually visible in the current terminal area.
Runtime health combines critical-path state, latency distributions,
supervision, and bounded downstream queues in one workspace; duplicate
queue/lag navigation is not retained.

Exit gate: valid, stale, gap, unavailable, detach/reattach, narrow-terminal,
and rendering-backpressure tests pass; the visual payload remains bounded; a
credential-free Binance public-data smoke test proves that displayed prices
and depth come from the declared runtime source; no decision authority is
added.

### V2-5B — Institutional market evidence collection

Status: complete. Collection, Binance 2026 route compatibility, and the
corrective telemetry closure have passed. Live inspection had found aliased
ingress/canonical clocks, zeroed latency samples, missing per-source
distributions, and one hardcoded TUI current value; tasks 5B.22-5B.28 now
replace those defects with distinct clocks, bounded distributions, explicit
readiness, append-only wire compatibility, and presentation-only rendering. The
original collection-quality proof is recorded in the
[collection-quality report](../../versions/v2/audits/roadmap-5b-collection-quality.md)
and [auditor review](../../versions/v2/audits/roadmap-5b-review.md). The
September 2026 live validation found that Binance routes depth/book traffic
through `/public` and aggregate trades, mark/index/funding, and partial
liquidations through `/market`. Roadmap 5B.21 now splits and independently
observes those bounded routes, exposes unavailable reasons in compact TUI
layouts, and requires both route families in the credential-free smoke proof.
The collection implementation remains complete, but the later cross-layer
integrity audit introduced Roadmap 5D as the current implementation frontier.
Predictive admission remains blocked until 5D closes and Roadmap 6.0a later
passes.

Extend collection before building Thesis or Opportunity. The scope is a small,
defensible set of public microstructure evidence families used in institutional
market analysis, not an indicator catalog:

1. executed aggressor flow from futures trades;
2. liquidity additions, withdrawals, depletion, replenishment, and order-flow
   imbalance from sequence-valid depth changes;
3. derivatives pressure from mark, index, premium/basis, funding, and sampled
   open interest;
4. explicitly partial forced-liquidation evidence;
5. synchronized Binance spot/perpetual trade and reference-price confirmation;
6. volatility and activity context already owned by Roadmap 5.

External source adapters normalize transport facts only. A separate bounded
`Market Evidence` stage consumes canonical, point-in-time-aligned observations
and publishes versioned evidence families for future Intelligence. The order
book remains the owner of sequence-valid liquidity state; Market Evidence does
not duplicate the book, predict direction, create targets, or authorize entry.
Reductions in public depth SHALL remain cause-uncertain unless available trade
evidence supports a narrower classification. Liquidation snapshots and polled
open interest SHALL expose their sampling limitations rather than claim
complete event coverage.

Every source and evidence family must declare hypothesis, theoretical source,
unit, expected useful horizon, update cadence, provenance, freshness, coverage,
point-in-time availability, missing-data behavior, and known limitations. The
system measures event and receive timestamps, sequence/gaps, source age,
cross-source join skew, observed/expected cadence, drops/coalescing, queue and
processing latency, memory bounds, and recorder lag. High-volume normalized
events are recorded asynchronously in reproducible dataset segments with
manifests; this dataset recording is distinct from the later decision-audit
ledger.

Latency measurements preserve five distinct facts: source event time, local
receive time, canonical acceptance time, evidence-ready time, and persistence
time. Source-receive lag, local canonical-processing latency, end-to-end age,
evidence-processing latency, and recorder lag are separate bounded
distributions. Each reports current, count, capacity, p50/p95/p99/maximum, and
`NO_SAMPLES`, `WARMING`, or `READY`. Clock skew or missing samples are explicit
unavailable states rather than numeric zero.

The initial boundary is Binance Futures plus Binance Spot for the configured
pair. Cross-exchange feeds, options, on-chain data, social/news sentiment, and
derived candle indicators remain deferred. Roadmap 5B also deferred
long/short-account ratios as primary evidence; Roadmap 5E may collect them only
as explicitly sampled Binance provider aggregates, without predictive or entry
authority. A source being commonly discussed or visually appealing is not
enough for admission. Future Intelligence may consume an evidence family only
after point-in-time temporal validation and ablation show incremental
information beyond the simpler baseline; collection itself makes no
profitability claim.

Exit gate: deterministic fixtures, RED-to-GREEN unit/contract tests, replay,
source-disconnect and partial-data tests, rate-limit/backoff tests, bounded-load
tests, dataset-manifest verification, operator evidence, and credential-free
public smoke tests pass. Every family exposes quality and limitation status;
canonical processing and supervision remain non-blocking; no predictor,
target, Risk rule, or execution authority is added. Distinct clock semantics,
bounded per-source/stage percentile windows, empty/warming authority, wire
round trips, and TUI rendering define the completed Roadmap 5B exit gate.

### V2-5C — Canonical internal measurement units

Status: complete. Settings normalize before snapshot construction, schema V6
persists canonical microseconds, supported V5 records migrate and rewrite once,
and no internal consumer receives operator seconds/milliseconds or owns a
Settings conversion. Canonical policy/context/observation/operator contracts,
external DTO translation, TUI formatting, guardrails, and the amended auditor
review pass. A later cross-layer integrity audit found sequence, canonical-book,
temporal-window, dataset, and authority defects outside the unit-conversion
scope; Roadmap 5D is therefore the implementation frontier before Roadmap 6.

Freeze one versioned measurement contract before Thesis, Risk, and Execution
introduce more quantitative boundaries. Internal time points and durations use
microseconds; relative price moves and economic costs use basis points;
probabilities and coverage use fractions or explicitly named basis-point
coverage; price means quote asset per base asset; quantity means base asset;
notional and cash amounts mean quote asset. Rates MUST identify both numerator
and time basis. Counts, sequence numbers, revisions, and queue capacities are
dimensionless integers rather than measurements.

Operator input and exchange payloads may retain human/provider units only at
their external boundary. Settings normalize once before constructing the
persisted immutable snapshot; exchange adapters normalize before publishing a
domain event. Internal modules receive canonical units directly and must not
own Settings conversion accessors. External adapter DTOs may translate from
canonical units while preserving source identity. Internal public fields must
use a semantic measurement type or an explicit canonical unit-qualified name.
Evidence and operator snapshots use a closed unit identifier; arbitrary unit
strings and panel-owned domain conversions are forbidden. Wire and dataset
records retain their declared schema compatibility and measurement-contract
version.

Exit gate: a repository-wide inventory covers every production V2 crate;
conversion and invalid-value tests pass; direct duplicate conversion constants
and ambiguous public scalar fields are rejected by an architecture guard;
evidence/wire/dataset round trips preserve typed units; TUI labels are derived
only from snapshot unit metadata; replay and bounded hot-path tests show no
authority or latency regression.

### V2-5D — Market-data integrity closure

Status: complete. Offline, live, replay, crash, and adversarial-load evidence is
green after remediation of every finding through the sixth independent review.
The seventh independent review returned PASS with no actionable P0, P1, or P2
finding. This corrective prerequisite after Roadmap 5C is closed by the
`close-market-data-integrity-gaps` OpenSpec change. A later operator decision
introduced Roadmap 5E as the next ordered data-only completeness gate before
Roadmap 6. No predictive, Risk, Entry, Execution, or live-order authority is
granted by Roadmap 5D and no Roadmap 6 implementation is claimed.

Closure evidence and the independent PASS are recorded in
[`versions/v2/audits/roadmap-5d-validation.md`](../../versions/v2/audits/roadmap-5d-validation.md).

Close the acquisition-to-authority chain as one ordered program rather than a
set of isolated patches:

1. freeze characterization fixtures and shared compatibility contracts;
2. preserve full Binance USD-M `U/u/pu` sequencing, source generations,
   loss-aware bounded admission, and automatic asynchronous resnapshot;
3. replace display-depth truncation with one exact source-backed canonical book
   retaining up to 1,000 levels per side, then derive L1/L5/L10/L20/L50/L100/
   L500/L1000 and price-distance views with actual coverage;
4. process every canonical event immediately but build time context only from
   deterministic operation-policy cadence samples, with event-driven evidence
   kept separate;
5. write immutable typed capture runs and collision-free segments with
   per-source/per-generation gap lineage and deterministic replay;
6. grant evidence authority only from measured freshness, continuity,
   temporal/rank coverage, warm-up, and source limitations; then remove
   duplicated or fabricated public metrics through versioned compatibility;
7. prove the complete chain under replay, restart, queue loss, bounded load,
   credential-free live data, and read-only operator observation.

The operator-selected depth is presentation only, not capture, canonical,
context, or evidence authority. A view-only Settings change rebuilds only the
terminal projection at the safe closed-session boundary; it does not reconnect
Binance, discard the canonical L1000 book, reset cadence/evidence, reduce
analytical depth, or change the source subscription. The runtime reports
retained, requested, and terminal-visible depth separately. L1000 means up to
1,000 source-backed levels per side; it never claims knowledge beyond the
exchange snapshot boundary, and deeper data receives no automatic predictive
authority.

Implementation order is strict:

```mermaid
flowchart TD
  A[Characterization and contract freeze]
  B[Loss-aware U/u/pu sequencing and recovery]
  C[Exact canonical L1000 book and views]
  D[Cadence-correct fast/slow context]
  E[Append-safe typed datasets and replay lineage]
  F[Coverage-conditioned authority]
  G[Metric/operator compatibility cleanup]
  H[Full validation and auditor gate]

  A --> B --> C --> D --> E --> F --> G --> H
  B -. generation and losses .-> E
  C -. exact grid and depth coverage .-> E
  D -. sample identity and time coverage .-> E
  E -. reproducibility .-> F
```

No production slice starts until the previous slice freezes its public
contract and passes RED-to-GREEN unit, integration/replay, non-blocking,
bounded-memory/lag, and auditor evidence. Test-fixture preparation may overlap
only when it cannot guess an unfrozen downstream contract.

Exit gate: a dropped or invalid depth event cannot remain hidden; recovery
produces a new valid source generation or stays explicitly unavailable; the
canonical book preserves exact venue-grid identity and up to L1000 independently
of its views; a 10-minute operation policy can represent its complete derived
2-minute fast and 60-minute slow windows at 5-second cadence; evidence-only
events cannot duplicate market context; restart or Settings reapplication
cannot overwrite datasets; typed records and manifests reproduce book,
cadence, coverage, authority, and unavailable reasons; low coverage cannot be
authoritative; all affected paths remain bounded and non-blocking; the TUI
only renders runtime facts; no live order path or predictive authority is
added. Roadmap 5E and every later phase remain blocked if any P0 or P1 finding
is open, regardless of legacy test count or a shallow one-event-per-source
smoke pass.

### V2-5E — Market observation completeness and descriptive metrics

Status: in progress; the current work order at the top supplies the authoritative
task count. Stable-kernel foundation and vertical slices A-E are closed. Slice E
independent exit evidence: versions/v2/audits/evidence/slice-e-closure-2026-10-30/
01-independent-slice-e-exit.md. Task8.1 source ledgers and manifests are accepted;
F1 adapter work is current. F1 closes before F2, then F3, then task9 combined gates.

Active operation/context windows remain in memory. Optional recording is fresh-
default OFF and saved preferences remain exact. Old-session restoration and its
unfinished native campaigns are deferred to Roadmap9. This scope is authoritative;
it does not defer combined causal fixture replay9.3 or current isolation/budget
proofs. Full Settings and Ctrl+P remain. Roadmap6 stays blocked until all5E exits.

Earlier staged reviews are preserved verbatim in
versions/v2/audits/evidence/slice-e-closure-2026-10-30/roadmap-phase-5e-historical-reviews.md;
their earlier task counts/rejections/next steps are historical.

This
phase is owned by the `complete-market-observation-foundation` OpenSpec change. It
extends the data foundation after 5D without reopening 5D's closed sequence,
L1000, cadence, dataset, replay, or authority proofs. Roadmap 6 remains blocked
until all Roadmap 5E slices and combined gates pass.

Roadmap 5E is governed by the project-wide V2 evolution and extension contract.
The normal L1000 path, current evidence owners, coordinator priority,
open-interest poller behavior, schema 2/3 readers, and existing operator
snapshot are frozen kernel inputs. New sources attach through sibling adapters,
companion versioned contracts, independent bounded owners, and optional
snapshot sections. No current parser, poller, recorder, or evidence owner is
split, moved, or migrated merely to make the new work look uniform.

Roadmap 5E removes ambiguity between four different kinds of value:

1. `DIRECT_MARKET_EVENT`: normalized book, trade, or forced-order observations;
2. `PROVIDER_AGGREGATE_SAMPLE`: mark/index, funding, open interest, provider
   basis, and long/short values calculated or sampled by Binance;
3. `V2_DERIVED_METRIC`: a finite descriptive value calculated once by a
   versioned V2 formula from causally available normalized inputs;
4. `QUALITY_METADATA`: bounded operational health and authority for a source
   or metric, never market behavior or predictive evidence.

Every value carries its class, venue/family, pair, event or sample time, local
receive time, Settings revision/fingerprint, schema/version, canonical unit,
availability, coverage, and source limitation. The class is persisted and
transported; consumers do not infer it from a field name.

Data class and acquisition disposition are orthogonal. Every 5E slice and the
final validation report maintain a source-delivery ledger with these explicit
lanes:

| Delivery lane | Roadmap 5E treatment |
| --- | --- |
| Existing stable-kernel input | Reuse without migration; normal L1000 remains canonical and is never duplicated for 5E |
| Existing accepted provider fact | Add only a narrow post-accept bridge; this applies where accepted trades, references, current OI, or forced orders already carry the required semantics |
| New external online source | Add an independently bounded sibling WebSocket adapter or REST sampler; RPI depth and absent reference/positioning provider facts use this lane |
| Historical external source | Persist as dataset/backfill with actual receive time; historical OI cannot rewrite an online snapshot |
| V2-derived metric | Calculate once from causally available normalized inputs with a versioned formula and single owner |
| Operational quality/authority | Publish freshness, cadence, coverage, continuity, loss, saturation, recovery, rate-limit, readiness, and limitations as metadata, never as market behavior |

This acquisition ledger does not add a class beyond the closed four, reopen
completed phases, or authorize a common-adapter rewrite. It determines whether
a slice bridges an existing fact or collects a genuinely new provider fact,
and keeps both paths separate from V2 calculations and quality metadata. Every online-eligible row
declares its immutable snapshot destination, cadence, maximum age, join-skew
policy when relevant, readiness conditions, unavailable reasons, and later
consumers. Intelligence and other later layers consume that snapshot; they do
not call adapters, parse Binance payloads, inspect source-owner mutable state,
or calculate missing 5E values on demand.

Collection priority is strict:

1. preserve current Binance identity and completeness facts: `st`/`ps`, normal
   depth that excludes RPI, independently sequenced RPI-inclusive depth, and
   aggregate trades with total and non-RPI quantity;
2. preserve distinct spot trade, Futures trade, mark, index, funding-policy,
   open-interest, provider-basis, and partial-liquidation facts;
3. add global-account, top-trader-account, and top-trader-position ratios only
   as independently sampled provider aggregates with their exact population,
   period, credential requirement, rate-limit state, and availability;
4. calculate only checked RPI participation, spot/perpetual basis, mark/index
   premium, open-interest change, observed partial-liquidation intensity, and
   same-type long/short change as V2-derived descriptive metrics.

Within each priority, every identified Binance candidate must end in one
auditable state: collected online, bridged from an existing accepted fact,
restricted to dataset/backfill, explicitly unavailable with a provider reason,
or deferred with a reviewed value, cost, and limitation rationale. “Not wired
yet” and silent omission are not valid closure states.

Normal and RPI-inclusive books remain separate sequence/recovery owners. RPI
deltas are never added to normal depth as an overlay, and an RPI failure cannot
invalidate a still-valid normal L1000 book. Liquidation data always retains the
provider's one-update-window snapshot limitation. Historical provider samples
retain actual receive time and cannot be inserted backward into an already
published online state. Credential-required top-trader sources are optional
families whose absence cannot stop credential-free market collection; API keys
remain external adapter secrets and never enter Settings, logs, snapshots,
SQLite, Parquet, or diagnostics.

Slice D reserves quote amount/notional for V2's causally marked
`current OI × mark price`. Binance historical `sumOpenInterestValue` remains a
separately typed provider-reported value because its currency/unit is not
asserted by the provider contract. No absolute OI delta is published; relative
change uses signed `Ratio`. Historical sampling
is transport-independent from companion recording: recorder unavailability
causes exact dataset loss and unavailable history status, never online state
mutation or a network restart. The frozen current poller retains its global
adapter restart coupling, and the companion generation advances after every
actual successful poller recreation.
OI relative change has the formula-specific signed `Ratio` domain
`[-1,+infinity)`; source and persistence owners validate it without weakening
the generic normalized-ratio contract. Historical batches retain exact
row-loss attribution even when a complete batch is dropped before runtime
expansion, and online operator state exposes only historical dataset identity,
counts and quality—not historical numeric market values.

High-rate WebSocket observations and REST sampled aggregates use reserved,
family-partitioned bounded lanes with fair scheduling. Loss lineage, overflow
authority, generation, recovery, freshness, and companion-recorder pressure
remain local to the affected family and its declared dependants. No global 5E
queue or loss lane may allow one high-rate source to revoke unrelated
authority. Parsing and unit normalization happen once at the external
boundary. Pure metric owners update only affected bounded state; unrelated
events do not rescan L1000 or reparse provider payloads. Persistence and the
operator surface reuse one runtime-owned versioned metric snapshot. The TUI
shows aligned groups for direct events, Binance aggregates, and V2 metrics, but
does not calculate formulas or quality.

Compatibility mapping begins only after the canonical runtime guard has been
released. The handoff is bounded O(1), allocation-free after setup, and cannot
perform reducer work, encoding, storage, I/O, or a blocking status read.
Observation status is published from an immutable cache outside the canonical
lock through lock-free or fail-fast access.

Settings compatibility is explicit rather than incidental. Legacy V6 records
retain their exact 42-field bytes and legacy fingerprint; decoding injects a
disabled observation policy. Pre-Slice-C non-default policies retain exact
canonical V7 bytes and hash; V7 restore injects both Slice-C samplers as
disabled and injects the four cadence/freshness defaults. Any non-default
Slice-C sampler policy uses 67-field additive canonical V8 bytes and a
separate named hash domain, never generic `Debug` output. The operator wire
similarly remains byte-identical at schema-2 245 fields while Slice-C Settings
are at compatibility defaults. Non-default Slice-C sampler Settings use strict
schema 3 with 257 fields for twelve selected/applied values. Either schema may
add one strictly validated `obs1:<byte-length>:<lowercase-hex-payload>`
appendix, yielding only 246 or 258 fields. The new decoder accepts old wire;
an old console intentionally rejects appendices and schema 3.

Implementation order is strict and vertical. Shared contracts and the single
extension seam are frozen first; then each source family closes end to end
before the next source may depend on it:

```mermaid
flowchart TD
  A[Freeze kernel plus change manifests]
  B[Additive contracts plus extension seam]
  C[UM or CM identity plus non-RPI trade slice]
  D[Independent RPI book slice]
  E[Reference and existing OI adapter slice]
  F[Partial liquidation slice]
  G[Positioning sampler slices]
  H[Cross-source descriptive metrics]
  I[Full load/live proof plus independent audit]

  A --> B --> C --> D --> E --> F --> G --> H --> I

  C -. each slice includes .-> J[Contract + owner + dataset + replay + TUI]
  D -. each slice includes .-> J
  E -. each slice includes .-> J
  F -. each slice includes .-> J
  G -. each slice includes .-> J
```

Every production slice begins with RED characterization, unit, or contract
evidence and turns that narrow proof green before integration. Each then passes
the wider workspace suite, compatibility/replay, failure injection, bounded
saturation, and latency/allocation evidence. The executable combined-load
contract runs for 60 virtual seconds, injects a five-second 2x-over-10x burst,
blocks one companion writer, and requires at least 125% measured service-rate
margin. It uses these initial per-family 10x rates and capacities: executed
trades 20,000/s and 8,192 items; RPI depth 1,000/s and 512 items; streaming
references 200/s and 128 items; partial liquidations 200/s and 128 items; and
each sampled family 10/s and 32 items. Measurements must report p95, p99, and
maximum separately for post-accept handoff CPU service, handoff wall clock,
reducer processing, queue age and high-water, per-family fairness, allocations,
and retained memory. Wall-clock maxima include host scheduling and remain
reported evidence; the attributable maximum gate uses per-thread CPU time.

Acceptance ceilings are: post-accept handoff CPU p99 below 50 microseconds and
CPU maximum below 250 microseconds, wall-clock p99 below 50 microseconds, and
zero steady-state allocations; reducer
p95 below 1 millisecond, p99 below 2 milliseconds, and maximum below 5
milliseconds; queue-age p99 below 50 milliseconds and maximum below 250
milliseconds; and no more than 64 MiB retained by the complete 5E observation
foundation under the declared workload. These provisional capacities may only
be changed from measured evidence and must never weaken family isolation.

Exit gate: every source-delivery-ledger row has an explicit acquisition or
deferral disposition; every observation has one data class and semantic owner;
Binance market-family/pair and RPI facts survive normalization; normal and RPI books
recover independently; provider samples preserve population, cadence,
credential, freshness, and limitation; the finite metric set has formulas,
canonical units, deterministic tests, and incremental bounded state; typed
capture/replay reproduces all supported families and exact loss effects; the
online snapshot keeps provider facts, V2 metrics, and quality metadata
separately traceable and is the only 5E boundary consumed by later layers; the
operator surface only renders versioned snapshots; credential-free live data,
opt-in credential fixtures, release benchmarks, strict quality guards, and an
independent audit pass with no open P0/P1 finding; disabling all 5E extensions
reproduces the frozen 5D behavior, replay results, critical-path authority, and
performance budgets. Options, additional venues,
indicators, prediction, Risk, Entry, Execution, and live orders remain deferred.

### V2-6 — Thesis and online opportunity

Status: IMPLEMENTATION IN PROGRESS after2026-12-03 approval. Book6.B0..6.B7
and technical slices through6.5.1 are closed.6.0c protocol is authorized/frozen;
6.5.2 available-cohort attempt closed INCONCLUSIVE with no real fit/comparison.
6.5.3 qualification and6.6 independent review/fixes are closed; genuine predictive
evidence/trusted admission and6.2.2 remain. Phase6 is47/48, OPEN. Base0-5E and public RPI/funding follow-up are closed;
the collection boundary is tagv1.0.0. Preserve its owners, contracts, units,
Settings authority, L1000, recordingOFF and accepted proofs.

6.0 is a read-only audit of existing extension seams and exact input availability.
It explicitly replaces the old instruction to remove shared runtime locking.
No migration, lock/queue rewrite, new collector or canonical reconstruction is
part of6. A confirmed missing input gets a narrow separately reviewed compatible
manifest; a kernel replacement requires a separate explicit decision.

The closed initial calculation scope is in layer-plan section 2A. Reuse exactly
six predictors: spread, depth imbalance, fast/slow volatility, executed imbalance
and latest-pair quote liquidity change. Add descriptive sign agreement/conflict,
B0/B1/C1 horizon-return center and q10/q50/q90, explanation and delayed scoring.
Do not claim a structural trend classifier, duplicate book votes, profit chance
or target/stop first-passage probabilities. The five descriptive book modules below extend this phase; other research
candidates remain deferred. Admission and implementation gates remain unchanged.

Research and delivery order:
1. Review primary papers and public institutional publications; distinguish
   contemporaneous explanation, next-tick prediction and the selected horizon.
   Deliver the finite calculable-feature inventory, limits and recommendations.
2. Let the operator approve/reject specific implementation slices and proposed
   validation budgets. Planning-complete status is not implementation approval.
3. Add independent analysis contracts and a replaceable pure analysis owner,
   composed only at the outer runtime service. Base crates never import the
   concrete analysis implementation. Every internal participant keeps the same
   complete immutable Settings Arc; selectors/artifacts are session-pinned.
4. Reuse EvidenceSnapshot, context/market and qualified observation publications.
   Read four existing groups first: book, context, executed flow and liquidity.
   No UI parsing, duplicate formulas, inferred event continuity or hidden L20
   analytical truncation. Implement planned 6.B0..6.B7 sequentially with exact
   definitions in the book plan; a missing full-depth seam requires a narrow
   compatible manifest. Event-exact OFI/MLOFI remains deferred.
   2026-12-08 planned (not started): event-exact OFI, microprice and queue
   depletion are proposed as Layer B inputs in
   versions/v2/contracts/two-layer-edge-plan.md; each needs its own approval.
5. Compare only B0/B1/C1 initially; fit/calibrate/score chronologically. A separate
   technical gate proves bounded implementation; a later statistical gate admits
   individual horizon-specific predictive inputs. Collection quality is not alpha.
6. Publish descriptive thesis (scenario/invalidation) and, only when admitted,
   opportunity ranges with expiry, uncertainty and conflicting evidence. Missing
   data/model/payoff remains explicit. Terminal-return quantiles do not imply
   target/stop/timeout first-passage probabilities.
7. Attach a default-disabled bounded analysis lane and snapshot-only TUI view.
   Late, failed or saturated analysis cannot block acquisition or supervision.
   Cost reconciliation remains a later typed consumer;7 owns Risk and8 owns
   execution economics/Shadow. No order authority is added here.

Proposed small modules, paths and per-module acceptance/TDD are in
versions/v2/contracts/roadmap-6-analysis-plan.md. Research/source applicability
and rejection rationale are in versions/v2/research/roadmap-6-analysis-research.md.
Project proposals for review: at most16 fields/six first-experiment inputs;
500 nonoverlapping held-out origins across three later blocks; >=1% pinball
improvement over the simple comparator with positive95% block-confidence
interval;75–85% observed coverage for an80% range plus width/interval score.
These numbers are not paper results, predictive proof or campaign authorization.
Insufficient evidence ends INCONCLUSIVE. No mandatory raw archive is introduced.

Engineering proposals: p95<5ms/p99<10ms,20ms local deadline,8MiB new online
ownership, one pending/running/result slot each. Preserve existing base budgets.
Per-slice RED/GREEN and one affected ring; local clock tests<=5s, new handoff
proof<=10s parent, new-layer measurement<=20s, no automatic unchanged retry or
full historical/workspace/load campaign. No test/build is run for this planning
delivery. Real empirical validity may require days, not a short CI loop.

Exit gate after implementation approval: versioned replaceable boundary, causal
admission, deterministic semantic proof, bounded failure isolation, explicit
predictive ACCEPTED/REJECTED/INCONCLUSIVE, understandable TUI, compatibility and
independent review. Fast deterioration does not silently rewrite structural
thesis; missing or poor economics remains WATCH/NO_TRADE in the future consumer.
Planning/report completion alone never closes the implementation phase.

### V2-7 — Entry Risk and Position Risk

Position Risk runs on every canonical event while open. Entry Risk runs on
configured cadence or material transitions. Independently test stale data,
book validity, spread/depth, volatility, loss budget, concentration, signal
age, response deadline, kill switch, and position hazard.

Exit gate: every veto is isolated and Risk p95/deadlines are measured; delayed
optional work cannot disable protection.

2026-12-08 planned (not started): Risk engine improvements R1-R6 and exit
management E1-E5 in versions/v2/contracts/two-layer-edge-plan.md sections 7
and 9: safety/economics separation with venue-resident protection, one
calibrated expected-utility criterion (reward/risk becomes a diagnostic),
in-trade re-forecast exits with partials, uncertainty-aware sizing, veto
governance, and operator hard limits (x10, 2.5 % per trade, daily/weekly stops).
V1 risk is ported by behavior and contract, never edited.

### V2-8 — Execution economics and Shadow

Keep fees, spread, slippage, impact, management/timeout erosion separate.
Target, stop, and timeout are outcomes, not costs. Quantity obeys loss budget,
notional, leverage semantics, depth, and venue constraints. Simulation is the
only execution adapter.

2026-12-08 planned (not started): a Shadow-only maker fill/markout simulator
for entry and exit timing may be planned in parallel with 6.2.2 because its
book/trade input contract is frozen; see versions/v2/contracts/two-layer-edge-plan.md
sections 7-10. No order authority.

Exit gate: cost reconciliation, sizing, fill model, lifecycle, partial actions,
timeout, and replay pass; no live order path is reachable.

### V2-9 — Audit and deterministic replay

Deferred market-history scope from5E: complete checkpoint/processing-journal/
registry publication, cross-capture inherited-state restoration, durable full/
suffix replay, and remaining queued/running/orphan/replacement native fault and
resource campaigns. Reassess their necessity against the actual later research
use case before resuming; do not automatically restart every historical proposal.
Existing artifacts are compatibility/reference inputs, not a claim of completion.

Persist settings identity, ordered event revisions/hashes, stage assessments,
authority, costs, barriers, sizing, vetoes, lifecycle actions, lag, and queue
state. Live diagnostics and historical replay remain separate.

Exit gate: a stored decision reproduces classification and unavailable/veto
reasons within declared numeric tolerances.

### V2-10 — Read-only console/TUI

Only after snapshot and lag contracts stabilize, build the htop/ctop/lazydocker
style console. Views: session/settings, market/book/freshness, operation/context,
thesis, opportunity, Risk, Shadow positions, events, queues, lag, and audit.

Exit gate: rendering, resize, and stale snapshots cannot affect canonical
processing; every blocked state shows a reason.

### V2-11 — Offline acceptance and bounded Shadow campaign

Freeze objective, symbols, settings, evidence, and finite duration before
running. Require replay equivalence, cost/lifecycle reconciliation,
lag/queue/memory/freshness health, natural side coverage, explicit NO_TRADE
classification, no live execution, and auditor approval or rejection.

Exit gate: every prior phase passes. More trades alone never passes.

2026-12-08 planned (not started): an additional preregistered economic
criterion, net bps per trade after fees and adverse selection, per
versions/v2/contracts/two-layer-edge-plan.md. It does not alter 6.0c.

### Deferred future work — Alternative markets and source replacement

Status: DEFERRED, not an active phase or a prerequisite for completing6.
Entry: the current base and analysis/decision-facing contracts are validated,
then the operator explicitly selects/prioritizes the instrument/provider.
Order: capability inventory -> narrow adapter manifest -> normalization and
conformance TDD -> applicable upper-layer compatibility -> separate model
revalidation and rollback acceptance. Tasks F.1–F.5 are parked in the existing
rebuild-headless-market-workstation change; they must not start automatically.

The substitution boundary is a versioned semantic interface for normalized facts
and metrics. Preserve meanings/units, instrument identity, clocks, sequence scope,
quality, capabilities and failure behavior so changing the lower implementation
does not rewrite analysis/decision algorithms. A provider-specific field must
not leak into a common required metric. Crypto-only funding/RPI can be absent;
required missing input affects only dependent outputs, never a fabricated zero.
Explicit schema evolution handles genuine incompatibility; unchanged names alone
are not compatibility. Predictive validity must be demonstrated for each market;
software compatibility does not transfer a Binance model's profitability.
No alternate provider, universal connector framework or new market is implemented
now. Existing Binance behavior and source/provenance/Settings authority remain.

## 5. Lag and capacity contract

Report source-receive lag, canonical-processing latency, end-to-end age,
evidence-processing latency, recorder lag, and future stage latency as separate
bounded distributions with current, count, capacity, readiness, and
p50/p95/p99/maximum. Also report deadline misses, queue depth/capacity/
high-water/saturation, coalescing, drops, persistence lag, source cadence/
coverage, cross-source join skew, freshness, supervision age, memory, and
worker counts.

Exchange wall-clock skew must be explicit. Empty windows are `NO_SAMPLES`,
thin windows are `WARMING`, and neither state is accepted as measured zero.

Initial budgets: feature p95 <5 ms, Risk p95 <1 ms, Decision p95 <2 ms,
accepted-event p99 <250 ms, maximum lag <1 s. A missed budget blocks new
entries and raises a diagnostic; it never pauses ingestion or supervision.

## 6. Definition of done

A phase requires its contract, failing or characterization test, wider tests,
replay evidence, failure policy, latency/queue/memory evidence, architecture
check, auditor record, deferred-risk list, and a usable operator surface for
every user-visible capability. The surface must have deterministic snapshot
tests and a manual usability pass that confirms state, lock, provenance, and
failure reasons are understandable. Only then is its OpenSpec task checked.

## 7. Current frontier

Roadmaps0-5E and the public RPI/funding follow-up are closed. Base tagv1.0.0
preserves Settings/session authority, bounded coordination, Binance acquisition,
canonical L1000 recovery, context windows, operator snapshots, evidence collection,
canonical units and integrity closure. Phase-specific evidence and limitations
remain recorded above; older frontier notes are historical. The current work
order at the top is authoritative.

Roadmap6 implementation is authorized. The 24-task book extension is CLOSED;
model/estimator work and statistical approval6.0c remain OPEN. Follow the current
work order at the top and the attachment report; older planning-only records do
not revoke implementation authorization. No archive/reconstruction/source rewrite
is needed for the next analytical modules.
