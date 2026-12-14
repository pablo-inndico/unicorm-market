# Periodic adaptation with delayed outcomes — provenance and hypothesis

2026-12-04. Hypothesis: a bounded recent-window linear model may track changing
feature/return relationships better than a frozen model. This is a testable
proposal, not an established BTCUSDT advantage or a guarantee of profitability.

## Primary sources and limits

- Joulani,Gyorgy,Szepesvari (2013), [Online Learning under Delayed Feedback](https://proceedings.mlr.press/v28/joulani13.html): prediction and later feedback are distinct events. Adopt truthful delayed labels; do not transfer its regret guarantees to our crypto pipeline.
- Grzenda et al. (2019), [Delayed labelling evaluation for data streams](https://link.springer.com/article/10.1007/s10618-019-00654-y): evaluation must account for label availability and the predict-then-learn order. Adopt frozen predictions before actual maturity, with no retrospective repair.
- Moroshko,Vaits,Crammer (2015), [Second-Order Non-Stationary Online Learning for Regression](https://www.jmlr.org/papers/v16/moroshko15a.html): explicitly studies changing regression relationships and forgetting/reset strategies under stated assumptions. Motivates adaptation; our periodic rolling ridge is not their algorithm.
- Goel,Bruce,Bernstein (2020), [RLS with variable-direction forgetting](https://arxiv.org/abs/2003.03523): explains forgetting and loss of excitation. Motivates conservative behavior with weak/collinear recent data; we do not claim an RLS implementation or its convergence theorem.

Cadence30min,retention2h,128fit/128calibration and10paired screening rows are
versioned project defaults. No cited paper establishes these as optimal. Three
nonoverlapping10min intervals fit in30min; they are not automatically independent.
Frequent overlapping training origins do not increase independent test evidence.

## Defined calculations

For each qualified origin, outcome y=10000*(mid_endpoint/mid_origin-1) bps.
Endpoint must already have been observed by origin+H, age<=decision cadence.
Features x retain their six native canonical units; no local unit rescaling.
Only the fit solver performs numerical conditioning: fit-only means/population
RMS scales, zero scale=1. Solve the EXISTING objective

    mean((y - intercept - beta_z dot z)^2) + sum(beta_z^2)

with unpenalized intercept,ridge1,then algebraically export native coefficients.
No calibration/test statistics enter that conditioning. The single numerical
kernel is shared with static-v1; no formula duplication. On strictly later
calibration rows compute residual y-center; offsets are ceil(n*tau) order
statistics for tau=.1,.5,.9. Freeze artifact before any candidate comparison.

For common future outcomes reuse existing pinball, coverage,width and interval
score definitions. Screening compares paired mean pinball, not direction votes.
Coverage75–85% and >=1% mean improvement are engineering screening rules only;
ten samples do not establish calibrated uncertainty or positive economics.
Repeated ordinary95% tests would not be a valid continuous approval process.

## Validation methodology

Validate the adaptive procedure as a chronological sequence: predict using the
then-current immutable version, record identity/input, observe later outcome,
score original prediction, then allow learning. Compare against a matched frozen
reference and report all abstentions/gaps/versions and serial dependence. Never
reuse promotion examples to claim an untouched final test. A procedure change
requires versioned preregistration; rejected/inconclusive evidence remains so.
Until actual admission, all adaptive numerical predictions are research-only
and production opportunity remains NotAdmitted. Runtime safety and scientific
validity are separate acceptance gates.
