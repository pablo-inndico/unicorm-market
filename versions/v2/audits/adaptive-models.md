# Adaptive periodic models — engineering delivery

2026-12-04. Authorized scope: contracts/manifests/adaptive-models.md. This report
covers the additive SHADOW lifecycle, not genuine predictive admission6.2.2.
Original static study remains INCONCLUSIVE. No real-source campaign, model alpha,
Risk/Entry/execution authority, commit or tag was created by this work.

## Delivered behavior

| Area | Actual behavior |
| --- | --- |
| Settings | Default OFF; same complete immutable Arc everywhere; schema11 appends4fields; unchanged defaults preserve legacy bytes/hash; edits/apply require CLOSED |
| Learning data | At most4096 compact recent rows in memory; six existing native features; no deep/native history or new raw archive |
| Outcomes | Truthful consumer origins, current context/flow/liquidity provenance; only timely endpoints mature; generation/loss/gaps censor; late predictions/fits cannot be backdated |
| Fit/calibration | Earlier128mature fit rows and128later calibration rows; purge interval overlap; existing ridge1 solver and shared ordered native inference arithmetic |
| Active/candidate | Immutable B0 SHADOW reference initially, one frozen C1 candidate;30min due ticks coalesce while it is evaluated |
| Screening | Same later nonoverlapping origins/outcomes for both versions;10pairs by default; >=1% mean pinball improvement and75–85% central80coverage; engineering screen only |
| Replacement | Whole-model nonwaiting parent/Settings checked publication; old evaluation keeps original model; old-epoch cache cannot publish or render current |
| Resources | One256KiB-stack learning thread;16MiB whole requested-owner ledger, including bounded rows,3model credits and4MiB scratch/stack/transient reserve; native loan<=2MiB; online lane remains<=8MiB |
| UI/control | Existing ANALYSIS1 optional learning telemetry, same operator connection; Settings F11; Analysis learning page; F10 and Ctrl+P retained |
| Restart | In-memory rows/models are discarded; native windows and learning warm up again. File artifact loader remains separately CLOSED-only |

```mermaid
flowchart LR
    BASE[Existing normalized data / native metrics] --> CACHE[Existing analysis cache]
    CACHE --> ONLINE[Online descriptive composition]
    CACHE -. nonwaiting loan .-> ROWS[Compact delayed rows]
    ROWS --> FIT[Earlier fit / later calibration]
    FIT --> CAND[Frozen candidate]
    CAND --> PAIR[Common later outcomes]
    ACTIVE[Immutable active snapshot] --> PAIR
    PAIR -->|engineering screen / exact parent| ACTIVE
    ACTIVE --> ONLINE
    ONLINE --> WIRE[Existing ANALYSIS1 / TUI]
    PAIR -. SHADOW lifecycle .-> WIRE
```

The30min setting schedules attempts, not a guaranteed switch. With H10min,
ten nonoverlapping comparisons require roughly100min AFTER candidate sealing,
plus the wait for qualified inputs. Native context warm-up and128/128mature rows
are separate. Prices/descriptions keep updating during that time. No multi-day
experiment or storage campaign starts automatically. Custom horizon/retention/
count combinations can remain warming or expire without enough comparisons;
absence of qualified evidence retains the active, never lowers thresholds.

## Literature and limits

[Delayed feedback](https://proceedings.mlr.press/v28/joulani13.html),
[delayed-label evaluation](https://link.springer.com/article/10.1007/s10618-019-00654-y),
[nonstationary regression](https://www.jmlr.org/papers/v16/moroshko15a.html) and
[forgetting/excitation](https://arxiv.org/abs/2003.03523) support the separation of
prediction, later feedback and adaptation. See theory/adaptive-models.md for
formulae, hypothesis, objective and what is NOT transferred from these papers.

Periodic rolling ridge is our specific bounded method; it is not LASER or RLS.
30min,2h,128/128,10pairs and the improvement/coverage thresholds are versioned
project policies. The literature does not establish their optimality or BTCUSDT
profitability. Overlapping fit rows are not independent test observations. The
screen is not a repeated95% significance test; synthetic engineering success
cannot create accepted predictive admission. A real causal evaluation of the
whole adaptation procedure against a fixed reference remains required.

## Finite verification

New isolated adaptive-model-proof targets cover42 distinct cases. Accepted older
fixture libraries compile as dependencies, but their test bodies/campaigns were
not rerun. The only old test helper edit adds `model: None` to the evolved
composition constructor; it changes no assertion or fixture semantics.

| Evidence | Result / limit |
| --- | --- |
| New policy/math/preparation/publication/rows/learner |19distinct passes; canonical units, immutable identity, delayed outcomes, causality and candidate coalescing |
| Actual online/cache/learning driver |4distinct passes, including blocked learning work while16online publications advance and stale epoch completion rejection |
| Independent regressions |9passes for6findings: exact-current lineage, inner artifact ownership, ordered arithmetic, sealing clock, known cache/fence revocation vs ordinary publication progress, late loss before maturity and OFF retained-model credit |
| Additional temporal/resource/status |6passes: delayed inference, inner retired lease, oversized native loan, invalid enabled retention, TRAINING visibility, paused fit age |
| Existing wire and actual renderer |3passes: optional compatibility, typed CLOSED edits and wide/compact/resize rendering |
| One bounded online cohort |64samples; p95=85us, p99=115us; online requested peak3994249B. Actual online boundary with synthetic shallow native fixture, not Binance/L1000/release/RSS qualification |
| Source checks | Actual service/console and new fixture Clippy with warnings denied; V2 units/architecture/nonblocking/stable-kernel guards and strict OpenSpec |

Every new executable ran under the existing owned10s process guard. No timeout
or unbounded retry loop. Source-bound receipts preserve intermediate failures:
missing API compilation, a preparation fixture using unqualified C1 scope,
missing source metadata in a synthetic frame, too-small oversized-input fixture,
a new revocation fixture initially mismatching its H300 native scope against H600 synthetic seed, and actual behavioral REDs. The first display compile failed on lock metadata,
so it is infrastructure evidence, not a numerical RED. One initial integration
case passed while the old-epoch UI status failed; only the failed case reran.
A64-sample timing cohort is measurement, not RED/GREEN feature proof.

Sealed receipts, source hashes, independent findings/closure and cleanup are in
[evidence/adaptive-models-2026-12-04](evidence/adaptive-models-2026-12-04/).
All new production modules are below300lines; existing Settings/TUI owners have
thin hooks and retain previously existing size debt. V1 and acquisition owners
remain frozen. The owned temporary build directory is removed after sealing.

## Remaining work

6.A covers engineering only. Original6.2.2 stays OPEN. Before any numerical
production forecast: preregister a bounded real-clock protocol for the changing
procedure, collect truthful qualifying examples, compare with a fixed baseline,
report omissions/serial dependence and obtain genuine procedure-level admission.
Do not rerun accepted technical suites or weaken criteria to manufacture PASS.
No automatic real capture/training admission, Risk7, economics8 or live orders.
