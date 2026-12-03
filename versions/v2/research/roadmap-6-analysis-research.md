# Roadmap 6 research: an independent market-analysis layer

Date: 2026-12-02. Status: research and implementation proposal for operator review.
Baseline: local tag `v1.0.0`, commit `44fa177af702e00c2a8b7f0f400b438649491042`.
No production code, dependency, Settings schema, capture or trading change is
authorized by this report. The operator decides whether to implement the proposal.

## 1. Decision in plain language

The data foundation can supply an analysis experiment. It has not established a
tradable forecast. Start with a small comparison of existing book/context evidence
against the same evidence plus executed flow and liquidity dynamics. Build a
replaceable consumer, not another market-data pipeline. Reuse measurements that
already have owners. Do not implement every calculation in this inventory.

The important limitation is horizon: explaining a price change during an interval,
forecasting the next price change, and forecasting a ten-minute return are three
different tasks. Papers on the first two do not establish the third. No paper or
public fund commentary gives this system a profitability guarantee.

## 2. What the literature actually supports

The following are primary author/publisher sources checked on the report date.
Results on equities are research hypotheses for BTCUSDT, not transferred evidence.
Formula and engineering choices below are our proposals unless explicitly attributed.

| ID / source | Supported finding | Limit and project consequence |
| --- | --- | --- |
| S1: Cont, Kukanov, Stoikov, *The Price Impact of Order Book Events*, preprint2010 / journal2014 ([author paper](https://arxiv.org/abs/1011.6402)) | Short-interval price changes relate to best-quote order-flow imbalance and depth. | Predominantly contemporaneous price formation in50 US stocks. Useful motivation for flow/depth measurements; not proof of a lagged BTC forecast. |
| S2: Gould, Bonart, *Queue Imbalance as a One-Tick-Ahead Price Predictor*, preprint2015 ([author paper](https://arxiv.org/abs/1512.03492)) | Logistic queue-imbalance forecasts outperform a null on10 Nasdaq stocks, with different performance by tick regime. | The target is the next mid-price movement. Do not present its probability as a ten-minute return or barrier-hit probability. |
| S3: Xu, Gould, Howison, *Multi-Level Order-Flow Imbalance*,2019 ([author paper](https://arxiv.org/abs/1907.06230)) | More depth levels improved out-of-sample fit of a contemporaneous mid-price relationship for six stocks. | Supports evaluating depth beyond L1, not treating every L1000 level as useful or equally weighted predictive information. |
| S4: Kolm, Turiel, Westray, *Deep Order Flow Imbalance*,2023 ([publisher abstract](https://doi.org/10.1111/mafi.12413)) | Stationary order-flow inputs performed better than many raw-book inputs in the115-stock study. Effective forecasts lasted roughly two average price changes. | Publication abstract reviewed; proprietary LOBSTER study data not available here. Prefer compact inputs and measure signal life; deep learning is not the starting requirement. |
| S5: Corsi, *A Simple Approximate Long-Memory Model of Realized Volatility*,2009 ([publisher abstract](https://doi.org/10.1093/jjfinec/nbp001)) | HAR-RV combines volatility components across time scales. | Supports volatility context, not direction. Existing fast/slow ratios are a versioned project policy, not a HAR-RV theorem or a fitted HAR-RV model. |
| S6: Gneiting, Raftery, *Strictly Proper Scoring Rules, Prediction, and Estimation*,2007 ([author PDF](https://sites.stat.washington.edu/raftery/Research/PDF/Gneiting2007jasa.pdf)) | Proper scoring rules evaluate forecast distributions; calibration and concentration both matter. | Use quantile/interval scoring for ranges and Brier scoring only for a separately defined directional event. Hit rate alone is inadequate. |
| S7: Arnott, Harvey, Markowitz, *A Backtesting Protocol in the Era of Machine Learning*,2018 working paper /2019 publication ([author PDF](https://people.duke.edu/~charvey/Research/Published_Papers/SSRN-id3275654.pdf)) | Research design, limited financial data and selection effects require disciplined validation. | Freeze hypotheses and chronology before testing; finite trials, untouched evaluation and an explicit inconclusive result. This is not a license for unbounded historical collection. |

The sources justify candidate families and validation methods. They do not supply
our coefficients, thresholds, exchange-specific calibrations or acceptance numbers.
We did not reproduce the published empirical experiments in this planning task.

## 3. Public institutional practice, with attribution boundaries

| Organization / primary publication | Publicly documented practice | What we adopt; what it does not establish |
| --- | --- | --- |
| Man AHL / Oxford-Man, [Simulating Financial Markets at the Atomic Level](https://www.man.com/insights/simulating-financial-markets) | Studies microstructure, matching and simulation of fills/impact; references LOB forecasting research. | Respect feed granularity and execution realism. Our aggregated public depth does not reveal individual queue positions; this is not disclosure of Man's live alpha. |
| Man Group, [Overfitting and Its Impact on the Investor](https://www.man.com/insights/overfitting-and-its-impact-on-the-investor),2015 discussion | Discusses false discovery, replicability and the limits of theory-only justification. | Keep hypotheses, rejected trials and independent challenge. No claim that a cited formula is profitable because Man discussed it. |
| Acadian, [Machine Learning in Quant Investing: Revolution or Evolution?](https://www.acadian-asset.com/investment-insights/systematic-methods/machine-learning-in-quant-investing-revolution-or-evolution),2019 | Describes domain-informed preparation, controlled validation, simpler comparators and turnover considerations. | Compare incremental information and interpretability before complexity. Its equity examples do not validate our crypto horizon. |
| Two Sigma, [AI in Investment Management:2026 Outlook, Part II](https://www.twosigma.com/articles/ai-in-investment-management-2026-outlook-part-ii/),2026-01-21 | Discusses overfitting, regime shifts, hypothesis proliferation and research/production discipline. | Limit trials and preserve causal evaluation. This is practitioner commentary, not a published BTCUSDT strategy or reproducible proprietary model. |

These are managers' public explanations of research practice. Their internal
signals, execution advantages and current portfolios are not public evidence here.
Our architecture and initial priorities are an inference from those practices and
the papers, not an assertion that we have copied a large fund's system.

## 4. Existing data versus calculations we could investigate

Legend: REUSE = published measurement exists; CANDIDATE = new analysis-only
calculation after approval; CONDITIONAL = required input/access/proof is missing;
CONTEXT = useful descriptive condition, no directional authority by default.

| Priority / family | Data already acquired | Existing result or candidate definition; unit | Disposition, cost and limitation |
| --- | --- | --- | --- |
| P0 price/liquidity baseline | Valid normal book and context | Mid `(bid+ask)/2`; spread, weighted quote price, depth imbalance and coverage | REUSE. Existing owner computes these; analysis does not recalculate for a screen. The field called microprice in current context is a queue-weighted quote proxy, not evidence of a fitted stochastic future-price estimator. |
| P0 executed pressure | Accepted Futures aggressor aggregates | Signed quote flow, buy/sell imbalance, activity and concentration | REUSE from `EvidenceSnapshot`. O(1) selection; aggregate trades are not individual fills or trader identities. S1/S4 motivate testing, not a guaranteed forward edge. |
| P0 liquidity response | Sequence-valid canonical updates | Existing quote-depth changes, addition/reduction, depletion/replenishment | REUSE existing liquidity family. Reduction cause remains uncertain. Its `multi_level_ofi_quote` definition is not automatically S1's exact event OFI or S3's vector MLOFI. |
| P0 volatility/activity | Existing fast/slow context | Realized-volatility proxy, spread/depth regime and coverage | REUSE as conditioning information. No direction from volatility alone; no square-root-time scaling into an unsupported horizon forecast. S5. |
| P1 depth bands and slope | Canonical L1000, subject to a suitable immutable analytical view | Sum quote depth within declared price-distance bands; imbalance `(D_bid-D_ask)/(D_bid+D_ask)`; marginal depth by band | CANDIDATE. O(K) on bounded published depth, never scan on the canonical thread. Missing band coverage is unavailable. Display L5/L20 is not the input; retaining L1000 does not prove an exported L1000 analysis port exists. |
| P1 event OFI / vector MLOFI | Normalized price/size changes, only if a continuity-preserving event input is exposed | Apply the documented event definition and causal normalization; distinct formula ID | CONDITIONAL. Coalesced snapshots lose transitions. Do not reconstruct exact OFI from them or rename the existing quote-change metric. A new narrow bounded input port needs its own manifest; no book reconstruction or new Binance collector. S1/S3. |
| P1 price response to flow | Existing flow, mid and depth with aligned clocks | Forward return conditional on flow/depth; fitted response/residual | CANDIDATE. Separate contemporaneous explanation from lagged prediction. Reuse stored compact evaluation rows; fit outside the market path, inference bounded by feature count. |
| P1 spot/perpetual confirmation | Spot/perpetual trades and reference observations | Existing basis, skew and synchronized confirmations; optional later lagged response | REUSE descriptive values; extra predictive transform CANDIDATE. Same-venue prices do not establish cross-exchange arbitrage. Never join a later-received value into an earlier assessment. |
| P1 derivatives context | Mark/index, funding rate/policy, current OI, provider basis | Existing premium, basis and comparable relative OI change | CONTEXT. Funding policy bounds are not a return forecast or cashflow. Current OI retains provider-unit uncertainty. Historical OI is dataset-only; no online predecessor. Do not manufacture absolute USD exposure. |
| P2 observed liquidations | Public partial forced-order snapshots | Reuse observed-side amount/intensity and quality | CONTEXT/collected-only initially. Repeated cumulative snapshots do not identify unique market volume or even a guaranteed lower bound; no total-market cascade claim. |
| P2 account/position ratios | Global accounts; optional authenticated top-account/top-position inputs | Existing source-specific ratios and qualified changes | Collected-only initially. Distinct populations and five-minute periods; no institutional identity, position exposure or directional edge follows. Credential-live top series remain conditional. |
| P2 RPI information | Separate normal and RPI-inclusive books, plus optional non-RPI execution quantity | Reuse qualified RPI execution share; investigate aligned book differences only if both views qualify | CONDITIONAL/context. RPI-inclusive is not RPI-only; crossed levels may be hidden. Independent update IDs cannot be subtracted or joined as one sequence. Missing nq is not zero RPI. |
| Deferred stochastic microprice / queue model | Queue transition observations and fitted calibration, not just a weighted mean | Calibrated future quote estimator or next-move probability | New model hypothesis and labels required. Weighted mid alone is not a calibrated probability. S2's next-tick target does not supply ten-minute barriers. |
| Deferred deep models / Hawkes / market-making policies | Additional modeling and calibration would be required | Candidate model families, not mandatory indicators | No initial implementation. Extra complexity needs a distinct hypothesis and incremental evidence; market making, fills and inventory belong to later execution/Risk work. |
| Not identifiable from our feeds | No individual order IDs/participants or complete liquidation tape | Exact cancellations versus executions, queue position, hidden intentions, complete liquidations, cross-venue opportunities | REJECT these claims with current inputs. More arithmetic cannot recreate unobserved facts. |

This finite inventory distinguishes possible research from a development backlog.
The first experiment uses four reused groups: book, context, executed flow and
liquidity. It does not activate every collected source or implement P1/P2 by default.

Operator clarification 2026-12-03: the closed initial calculation scope is now
specified in section 2A of the [layer plan](../contracts/roadmap-6-analysis-plan.md).
B1 uses existing spread, latest depth imbalance, fast volatility and slow
volatility. C1 adds existing executed buy/sell imbalance and latest-pair quote
liquidity change. New outputs are input admission, descriptive sign agreement/
conflict, conditional return center, calibrated q10/q50/q90, explanation and
delayed evaluation. The plan fixes their formulas, endpoint sampling and limits.
These six inputs are a project proposal, not a literature-established optimal
selection. The subsequent operator clarification adds five descriptive book
modules to the Roadmap6 plan before predictor implementation: profile by distance,
band imbalance, concentrations/interior gaps, sampled same-price persistence and
fixed-region depletion/recovery. The [book plan](../contracts/order-book-analysis-plan.md)
defines formulas, units, per-band completeness, source limits, same full Settings,
finite TDD and separate family-by-family predictive trials. These modules are
planned calculations, not demonstrated alpha or extra B0/B1/C1 inputs. Remaining
research candidates stay deferred, including exact event OFI and slope models.

Additional checked motivation: Large's [LSE replenishment study](https://users.iems.northwestern.edu/~armbruster/2007msande444/large-06.pdf)
models event intensities; Xu et al.'s [Chinese-stock resiliency study](https://arxiv.org/abs/1602.00731)
examines spread/depth/intensity around market orders. They motivate a temporal
liquidity question, not our exact sampled-episode formula, concentration threshold,
cadence or BTC horizon skill. Concentration share, interior spacing and occupancy
proxy are explicitly project definitions; predictive usefulness remains unproven.

## 5. Proposed first experiment and measurable acceptance

The following numbers are initial PROJECT PROPOSALS for operator review, not
values established by the cited papers or an authorization to run a campaign.

The primary target is a future mid-return in canonical bps:
`r_H(t) = 10000 * (mid(t+H)/mid(t) - 1)`. Forecast horizon H comes from the accepted
operation profile; the fast/slow lookbacks are not extra forecast horizons.
Endpoint sampling tolerance is declared from the source cadence before evaluation;
an invalid/gapped endpoint gives no label, never zero or interpolation across loss.
Neither a mean nor terminal-return quantiles imply TP/SL first-passage probabilities.

| Item | Proposal |
| --- | --- |
| B0 reference | Zero directional center; return spread/range estimated only on an earlier calibration slice. No assumed50% probability for events whose class rate is not established. |
| B1 simple comparator | At most four causal book/context inputs; a regularized linear conditional-center baseline and independently calibrated residual quantiles. No fitted model is required merely to display descriptive context. |
| C1 only first challenger | B1 plus at most two existing executed-flow/liquidity inputs. At most16 declared features across the layer contract, six in this experiment. B0/B1/C1 are the only initial trials. |
| Chronology | Fit, calibrate, then score on three later chronological blocks. Freeze feature version, inputs, target and hyperparameters first. Purge label intervals overlapping a later block; do not assume a purge also removes serial dependence or report random shuffled CV. |
| Minimum evidence | At least500 valid nonoverlapping test origins across the three blocks, with counts, exclusions, abstention and regime representation reported. This is a screening floor, not a guarantee of statistical power or independence. Fit/calibration sizes and block dependence are preregistered before any campaign. |
| Range skill | At least1% lower mean pinball loss than B1 on the frozen quantiles, positive block-bootstrap95% interval for the paired improvement, and improvement in at least two of three later blocks. Also report interval score; widening ranges cannot buy a false pass. Bootstrap1000 fixed-seed block resamples, never individual-event IID resamples. |
| Calibration | For an advertised80% interval, observed coverage75–85%, with dependence-aware uncertainty and width/interval score shown. Unsupported regimes stay unavailable. Do not apply these numbers to a different event or advertise confidence merely from evidence agreement. |
| Ablation | Preregister removal of each candidate family as a diagnostic comparison on matched eligible origins, not extra selectable challengers. If extra information is not demonstrated, retain that family as collected-only. A reduced variant selected from those results is NOT validated on that same holdout; it needs a newly registered experiment and fresh later evaluation. B0/B1/C1 remains the only initial model-selection trial set. |
| Outcome | ACCEPTED_FOR_RESEARCH, REJECTED or INCONCLUSIVE. A complete test suite cannot turn INCONCLUSIVE into predictive validation. Insufficient data ends the bounded study with its disposition. |

At a ten-minute horizon,500 disjoint test intervals alone cover at least83h20m;
fit/calibration and exclusions add time. WebSocket messages do not count as
independent ten-minute outcomes. A short CI test cannot establish this empirical
gate. This duration is disclosed before deciding whether to fund the experiment.

Prospective evaluation can retain only bounded compact feature/outcome rows in
RAM and aggregate diagnostics. It does not require saving raw depth/trades,30GB,
or restoring old sessions. Retention limits and campaign duration must be approved
before collection. Restart can make evidence insufficient; do not silently enable
historical recording to avoid that fact. No collection is started in this report.

There is no validated ten-minute predictor or fitted artifact delivered here.
Descriptive thesis may be ADVISORY. Predictive range/probability remains unavailable
until its own horizon gate passes. Full net economics and strategy activation
remain dependent on Roadmaps7–8; this experiment cannot authorize an order.

## 6. Recommendation to the operator

Approve only a first thin implementation if the independent boundary and the
small B0/B1/C1 experiment are acceptable. Keep advanced calculations deferred.
Alternatively keep collecting/presenting data and reject predictive implementation
until a feasible evaluation budget exists. Both are valid decisions; neither needs
the data foundation to be rewritten.

The [layer and TDD plan](../contracts/roadmap-6-analysis-plan.md) defines modules,
dependency direction, budgets, tests and the implementation gate. Canonical work
order remains [the roadmap](../../../openspec/project/roadmap.md).
