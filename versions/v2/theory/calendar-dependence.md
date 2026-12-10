# Calendar-dependent forecast comparison

## Question and source applicability

Compare the existing adaptive forecasting procedure with its fixed B1 reference
on common genuine future outcomes. Source reconstruction and statistical error
dependence have different meanings: an exact liquidity pair must use one raw
generation, whereas successive valid forecast errors retain their calendar
distance even when raw generations differ. No missing metric or label is filled.

[Shao (2010), The Dependent Wild Bootstrap](https://publish.illinois.edu/xshao/files/2012/11/JASA-DWB.pdf)
defines dependent multipliers for smooth means and treats irregular observation
times under stationarity, weak-dependence and moment assumptions. This motivates
preserving actual distances instead of compacting observed rows or assuming IID
errors. [Doukhan, Lang, Leucht and Neumann (2015)](https://www.fmi.uni-jena.de/fmi_femedia/18172/dependent-wild-bootstrap-empirical.pdf)
discuss dependent Gaussian multipliers and missing observations under regularity
conditions. Neither paper makes arbitrary outcome-dependent censoring ignorable.

[Giacomini and White (2006)](https://economia.uc3m.es/jgonzalo/teaching/PhdTimeSeries/GiacominiWhite.pdf)
supports distinguishing a forecasting method, including its estimation policy,
from a single static fitted artifact. V3 uses its own inference construction;
it does not claim to implement their conditional predictive-ability test.

## Project construction and units

Let d_i=L_B1(y_i)-L_adaptive(y_i), the already computed mean pinball loss
difference in basis points. For bandwidth h=L times the canonical origin stride,
generate a Gaussian Brownian increment field on the sorted union of t_i and
t_i+h, with increment variance dt/h. Set W_i=B(t_i+h)-B(t_i). Elementary overlap
of the increment intervals gives unit variance and Bartlett covariance
max(1-|t_i-t_j|/h,0). The same field spans all strata; padding is random-number
construction, never future market data. Missing calendar positions stay missing.

For stratum b, mean d_b=sum(d_i)/n_b. One centered replicate perturbation is
e*=sum_b (n_b/500) sum_i[(d_i-d_b)W_i]/n_b. Use the same weights on coverage
indicators. A basic interval is [mean(d)-q_0.975(e*),mean(d)-q_0.025(e*)]. Loss
improvement bounds are bps, not percentage gains. The separate original point
gate remains (mean_loss_B1-mean_loss_adaptive)/mean_loss_B1 >=0.01.

Bandwidths10/20,1000 replicates each, the fixed seed, empirical indices24/974,
stratum counts166/167/167 and envelope acceptance are preregistered PROJECT
choices. They are not numerical recommendations or finite-sample guarantees
from the papers. Both lower bounds must be positive. Coverage perturbations
are never clipped; intersecting the final confidence set with[0,1] uses the known
parameter space and preserves the unclipped bounds for audit.

## What is not established

Validity depends on the selected error/availability process, not only on latent
market returns. Conditional verifiable-pair accuracy does not establish skill
for unavailable endpoints or a universal market population. Stratum centering
does not solve arbitrary within-stratum drift, long memory or informative
censoring. Unit proofs establish implementation/causality only; a new separately
authorized empirical cohort is still required. No old scores choose bandwidth,
model, seed or reduced cohort. Invalid source pairs, source outages and foreign
Settings keep their original safety behavior.
