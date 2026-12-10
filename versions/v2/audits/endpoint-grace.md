# Half-cadence endpoint grace for the calendar v3 campaign (2026-12-08)

The user chose "Margen de 2,5 s" on a decision card on 2026-12-08. This is a
source change only: no capture was launched and nothing was compiled on the Mac.

## Evidence

A label's endpoint was the last reference observed no later than
`deadline = origin observation + 600 s`, and its data age could not exceed one
cadence (5 s). Context publications follow the same 5 s grid as origins, so the
600 s publication lands within a few milliseconds of the deadline. When it was
observed even slightly late, the endpoint fell back to the publication 5 s
earlier, and that publication's age was just over 5 s, which gives
`StaleEndpoint`.

Sealed runs, from `labels.jsonl`:

| Run | Labels | Matured | Lost the race (StaleEndpoint + matured on the previous reference) |
| --- | ---: | ---: | ---: |
| study-1796571859487568000 | 2813 | 1607 | 46 % |
| study-1796649620187513000 | 2787 | 1444 | 48 % |
| study-1796672402640857000 | 2539 | 2103 | 7 % |

The share depends on the origin observation lag. Its median was 25 ms in
study-1796649620187513000 and 135 ms in study-1796672402640857000. That makes
the share a property of timing noise, not of the market. Losing 40 % of test
labels makes the 500 test rows unreachable.

## Change

- `ForwardEvaluator::with_endpoint_grace`. With grace `g`:
  - A reference observed up to `deadline + g` can become the endpoint.
  - A label is final only after `deadline + g`.
  - Endpoint age is the distance from the deadline, measured on either side.
  - Boundary and held-out overlap purges use `deadline + g`, so no label
    crosses a role boundary or overlaps a held-out label.
- `StatisticalStudy::new` applies `g = decision cadence / 2` (2.5 s) only to
  `adaptive-live-calendar-study-v3`. Every other protocol keeps `g = 0` and the
  exact earlier rule.
- `header.json` records `endpoint_grace_us`.

Unchanged:

- The horizon (600 s), the cadence, the age bound (one cadence), Settings, and
  counts.
- Forecasts, which are made at the origin and never see the endpoint.
- Test stride. At 605 s it is longer than 600 + 2.5 s, so held-out labels
  still never overlap.

## Tests (new only, RED → GREEN)

- `tests/endpoint_grace.rs`, 4 cases:
  - Grace matures the late horizon reference. This was RED.
  - A label is not final before its grace ends. This was RED.
  - Without grace, the race still gives StaleEndpoint. Control.
  - A reference beyond the grace never becomes the endpoint. Control.
- `tests/calendar_protocol.rs`: v3 studies take half a cadence and the sampled
  v2 protocol takes 0. This was RED.
- `calendar_v3_real_loss_and_foreign_settings_remain_unsafe` was revised on
  purpose: it now advances to `deadline + grace` before asserting the
  exclusion.

Results:

- `v2-market-analysis`: all 43 test binaries pass.
- `v2-runtime-service` (`roadmap-6-analysis`): 1254 pass. The failures are the
  same set as in the earlier receipts.
- Clippy and rustfmt report nothing on the touched lines.

Receipts are in `evidence/endpoint-grace-2026-12-08/`.
