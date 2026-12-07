# Reconstruction-aware calendar procedure — v3

2026-12-06. Explicit operator scope: DEFINE AND IMPLEMENT with bounded NEW TDD.
NO live validation, readiness probe, capture, restart or model admission now.
Existing v1/v2 protocols and every sealed outcome remain unchanged. V3 is
`adaptive-live-calendar-study-v3`; its inference identity is
`calendar-bartlett-dwb-v1`. Old two outcomes never enter a v3 cohort.

## Frozen population, clocks and acceptance

SAME full Settings Arc and saved bytes: rev1/hash871e780ecaa5e7b6, BTCUSDT/H10min,
fast120s/slow3600s, book/adaptiveON, recordingOFF, active-window-v1. No new setting,
source, feature, model, unit or native formula. Keep128 earlier common fit,
128 later calibration, first166/167/167 chronological common test pairs=500,
three36h test strata, four-hour bootstrap with60s seal gap,112h maximum and30s
startup/source watchdogs. Actual forecast/model is frozen before its outcome.

Keep >=1% ratio-of-mean pinball improvement over fixed B1, positive95% paired
absolute-loss improvement bound, improvement in>=2/3 strata and observed coverage
75–85% for the80% interval. B0/C1/ablations stay diagnostics; the registered
adaptive procedure is primary. No winner/model/seed/cohort search or IID fallback.

Raw generation equality is required INSIDE each native liquidity predecessor
pair and each native input's own validity contract. It is not an assumption that
future prediction errors become independent when an adapter is recreated.
Retain all three actual source epochs; never relabel, bridge invalid pairs,
restore censored labels, renew source clocks or relax expiry/late-origin guards.

## Calendar-dependent Gaussian multiplier inference

Replace v2's generation-constant run bootstrap ONLY for v3. At each selected
scheduled time t_i, delta_i = loss_B1 - loss_adaptive, in bps. Keep missing slots
at their original times, with no outcome/improvement term. Selection remains
chronological and quality-based, never selected by a return or score.

Preregister two bandwidths h=L*origin_stride_us, L=10 and20,1000 fixed-seed
replicates EACH. Construct ONE Gaussian field over ALL three strata, including
the actual intervening gaps: W_i=B(t_i+h)-B(t_i), where Brownian increments have
variance dt/h. Sorted unique start/end knots need at most1284 entries. Thus
Cov(W_i,W_j)=(1-|t_i-t_j|/h)_+; no circular wrapping or per-stratum independence.
Box-Muller Gaussian innovations use the existing SplitMix64 construction and
STUDY_BOOTSTRAP_SEED xor L; no dependency or tuned randomness is introduced.

Within stratum b use its observed mean and centered losses. Replicate perturbation
is sum_b (n_b/500) sum_i_in_b[(delta_i-mean_b)*W_i]/n_b. The SAME weights apply
to centered coverage indicators. Basic confidence bounds use original mean minus
perturbation quantiles[974] and[24]. Never clip perturbations. Coverage's final
confidence set may intersect[0,1] AFTER quantiles; retain unclipped bounds too.
The envelope takes the smaller improvement lower bound/larger upper bound of
L10 andL20, so BOTH must pass. No favorable-bandwidth selection.

Inference requires finite values, exact scheduled lattice/stratum membership,
all500 quotas, all three nonzero source generations and stable owner routes.
Retain every selected pair, including isolated fragments. Do not turn gaps into
adjacency or stop just because a raw generation changed. Genuine source failure,
missing counts, numerical failure or deadline/resource exhaustion still ends
explicitly. V2 early-stop behavior remains unchanged.

Report selected/scheduled counts, selected-prefix span, longest unselected gap,
occupied disjointL20 cells, actual epochs, reason-coded unavailable slots versus
quota-unused slots, both sensitivity bounds and the inference policy. These are
observed support, not a declaration that capacity equals observations.

## Scope and methodological limits

The target remains paired accuracy on verifiable forecast/outcome cases. Weak
dependence/moment conditions must hold for the availability-selected loss process;
locally stable inference within strata is an assumption. The method does not
prove missing-at-random, handle arbitrary informative censoring or guarantee
finite-sample95% coverage, market-wide profitability or future stationarity.
Report these limitations; old empirical labels may not tune the new design.
Sources and project-specific choices: ../../theory/calendar-dependence.md.

## Implementation and finite proof order

1. New protocol constructor and population/version pin; legacy constructors fixed.
2. NEW causal RED for raw-epoch churn and sparse chronological support under the
   old inference delegation; implement the isolated bounded multiplier module.
3. Reuse scoring, fit/calibration, timeline, private report-derived admission,
   existing native worker/sink/connection; explicit opt-in deployment selector.
4. NEW deterministic kernel/interval, gap/route/negative/numerical/memory and one
   artificial-clock full-study/private-admission proof. Never run old bodies.
5. Scoped static/compile checks, independent review, cleanup and exact handoff.

At most20 new Rust/Python cases, <=10s per group; compile<=600s/1GiB target/jobs2,
incrementalOFF. No Release deployment or actual study execution. Existing16MiB
research,8MiB online,16MiB learner,512/64MiB RSS,16+4MiB disk and256KiB logs stay.
Only upper analysis contracts/evaluator and thin existing opt-in service/control
plumbing change; no acquisition/core/connector/TUI rewrite, new socket or queue.
Empirical6.2.2 remains OPEN until separately authorized fresh evidence passes
and ordinary current opportunity handoff is verified.

## Explicit future selection; not an execution instruction

The existing controller accepts `--mode study --calendar` ONLY for a later
separately authorized fresh run. It pins `V2_LIVE_STUDY_PROTOCOL` to the v3
identity before any process launch or directory creation. `--sampled` remains
v2, neither flag remains v1, and combining flags or using either in readiness
mode is rejected. The same existing research actor, native port, full applied
Settings, sink and report-derived private admission are used. No extra transport
or automatic migration of old evidence is introduced. Source inventory includes
this manifest, its theory and the new controller proofs. No command is run now.
