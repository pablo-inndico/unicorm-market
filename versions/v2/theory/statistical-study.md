# Fixed research fit, calibration and dependence

Owner/version: separate pure StatisticalStudy, b0-b1-c1-ridge-study-v1; compact
provenance hash v2. This is the preregistered experiment's numerical specification,
not another native indicator or a validated strategy. No observed market outcomes
were inspected to choose these formulas/thresholds.

## Fit-only conditioning and ridge

All x are the six unchanged native scalars. Select earlier eligible fit rows only.
For active columns compute fit mean mu_j and population RMS deviation
sigma_j=sqrt(mean((x_j-mu_j)^2)); use scale1 for exactly constant columns. Let
z_j=(x_j-mu_j)/sigma_j and centered response y-mean(y). Minimize

`mean((y-mean(y)-sum(beta_z_j*z_j))^2) + 1.0*sum(beta_z_j^2)`.

The intercept is unpenalized. Solve `(Z'Z/n + I) beta_z = Z'(y-mean(y))/n`
in a fixed<=6-dimensional system with partial pivoting. Reject nonfinite data/
arithmetic or an absolute pivot below1e-12; do not tune lambda or switch solvers
using test outcomes. Export native coefficients beta_j=beta_z_j/sigma_j and
beta0=mean(y)-sum(beta_j*mu_j). No source input or runtime Settings changes unit;
conditioning occurs only inside the earlier numerical fit and is algebraically
absorbed into native coefficients. B0center remains0 with no fitted predictors.

The diagonal ridge construction follows Hoerl and Kennard1970,
[original article](https://homepages.math.uic.edu/~lreyzin/papers/ridge.pdf).
Mean-loss normalization,lambda1,solver/conditioning,zero-variance policy and sample
sizes are PROJECT choices; the paper does not establish them or crypto skill.

## Later residual calibration and diagnostics

For the fixed earlier fit, calibration residual e=y-c(x) on the next128 eligible
origins. Sort residuals once; offset_tau is rank ceil(n*tau), tau=(0.1,0.5,0.9).
At a later origin freeze q_tau=c(x)+offset_tau. No test residual or outcome enters
that fit/calibration. Reuse the [endpoint/scoring definitions](forward-evaluation.md):
return10000*(M_H/M0-1), pinball, coverage, width and central80% interval score.

Primary comparison is only B0/B1/C1. Four diagnostic C1 refits omit book(0,1),
volatility(2,3),executedflow(4),liquidity(5). They keep identical original eligibility
and outcomes. Zero coefficients encode model removal, never imputed market data.
Testing a subsequently selected reduced variant on these same outcomes is forbidden.

## Paired run-weighted circular blocks

Use the fixed3 held-out chronological blocks. Within each, partition matched
origins into contiguous runs with exact H+cadence spacing and unchanged native
route/generation tuple. Require EVERY run length>=10, otherwise INCONCLUSIVE.
For each of1000 SplitMix64 fixed-seed replicates, separately resample each run to
its ORIGINAL length using uniform circular starts and blocks of10; truncate the
last block. Pair model losses with the same sampled indices. Each run retains
its empirical weight and each origin has equal marginal inclusion. Circular
wrapping is confined to the same run; no gap/epoch/time-block is bridged.

Replicate statistic is mean(B1 pinball-C1 pinball) over all matched origins;
coverage statistic is the resampled covered fraction of C1's80% interval.
Ordered replicate ranks25/975 define the declared95% percentile intervals.
This is a conditional block-bootstrap diagnostic under within-run weak-dependence/
approximate-stationarity assumptions, not proof they hold or a guarantee that
length10 is adequate for every regime. There is no individual-origin IID fallback.

Block-based time-series resampling/end correction is documented by the primary
[R boot tsboot implementation manual](https://stat.ethz.ch/R-manual/R-patched/RHOME/library/boot/html/tsboot.html),
which cites Kunsch1989 and Davison/Hinkley1997. Our run stratification, fixed seed,
L10,1000replicates,percentile ranks and gates are PROJECT policies, not values
endorsed by that source or large funds. No R dependency/parallel worker is added.
An independent pre-empirical review corrected an implementation that would have
excluded short runs and distorted weights; all supported observations are now
retained, or uncertainty is unavailable. No market result motivated that repair.

Stable running means retain finite positive-score averages without overflowing
their raw sums. Score overflow/absence and unsupported uncertainty stay explicit.
Admission thresholds and terminal outcomes are in the public contract. A passed
synthetic witness tests the algorithm only. The current real-data availability
attempt is INCONCLUSIVE and supplies no evidence of predictive or economic edge.
