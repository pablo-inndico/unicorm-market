# Zone absorption

## Why

On 2026-12-13 the operator observed that the price oscillates between hot
zones, that some zones are passed as if they were not there, and that a
strong push into a zone that is absorbed at about the speed it arrives tends
to turn. The recorded measurements agree in part. Over 547 touches of a hot
zone on 12 and 13 December:

- The zone strength, and the counts of visits that held or broke, did not
  tell a turn from a break (44 to 46 % turned in every group).
- A zone with thinner depth than usual broke 69 % of the time.
- When the existing absorption piece voted against the push, the zone turned
  52 % of the time, against 42 % when it was silent.

Nothing measured the speed of the push against the speed at which the zone
was replenished. The operator approved, on 2026-12-13, measuring it, keeping
it per zone, and validating it in Shadow before it weighs on a decision.

## What changes

- **Pressure on a visit** (`direction-host::pressure`): while the price
  visits a band, the aggressor notional pushed into it, its rate in quote
  per second, the displayed depth of the side being hit and the refill
  ratio `(depth_now - depth_open + pushed) / pushed`.
- **Refill memory per band** (`direction-host::bands`, `band_tally`): each
  tested visit leaves the share of its hits it replaced, in `[0, 1]`, in the
  day memory of its band; the zone map reports the mean as `refill_share`.
- **Refill strength** (`entry-signals::zones`): under `zones.refill_strength`
  (off by default), a band's heat is weighed by `(refilled + 1) /
  (refill_visits + 2)` instead of the share of its visits that held.
- **Record v4** (`direction-store`): the record keeps the pressure and the
  refill share of each zone; v3 records still read.
- **Status and report**: `status.json` shows both; `v2-flow-report` prints a
  ZONE TOUCHES table of tested visits by refill ratio, push rate and zone.

## Out of scope

Fusion rules, Risk rules, the entry flow and live execution. The refill
reading informs; it does not vote.
