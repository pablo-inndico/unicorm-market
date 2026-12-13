# Design

## Definition and formula

A visit to a band starts when a trade prints in it after a trade in another
band; it is entered from below (`from = +1`, buyers push into the asks of the
band) or from above (`from = -1`, sellers push into its bids). During it:

- `pushed`: aggressor notional pushing into the band, quote units;
- `push_rate = pushed / elapsed`, quote per second;
- `depth_open`, `depth_now`: displayed depth of the side being hit at the
  first and the latest book of the visit, quote units;
- `refill_ratio = (depth_now - depth_open + pushed) / pushed`, read once
  `pushed >= zones.min_hold_quote`.

Without new orders the displayed depth falls by what is taken, so the ratio
is the share of the taken notional put back: 1 when every lot taken was
replaced, above 1 when the band grew under the push, 0 when it drained by what
was taken, below 0 when orders were also pulled. A tested visit leaves
`min(max(ratio, 0), 1)` in the band's day memory. The zone map reports the mean
as `refill_share`, and under `zones.refill_strength` weighs heat by the rule of
succession on it.

## Sources

- Obizhaeva and Wang (2013), "Optimal trading strategy and supply/demand
  dynamics", Journal of Financial Markets 16(1): resilience, the finite speed
  at which a book recovers from a trade.
- Bouchaud, Bonart, Donier and Gould (2018), "Trades, Quotes and Prices",
  ch. 18: hidden and latent liquidity replenishing a level as it is hit.

## Limits

Cancellations and new orders are not told apart in the displayed depth, so the
ratio is net. A gap in the book forgets the depth of the visit in course.

## Validation

`v2-flow-report` ZONE TOUCHES: each tested visit is read at its last reading;
within five minutes of its start the price REJECTED the band when it went 3 bps
back past the near edge and BROKE it when it went 3 bps past the far edge. The
table compares rejection rates by refill ratio, by strong push (top third of
push rates) with and without refill, and by the refill share the zone map held.
The 3 bps and five minutes are fixed before any run and not tuned. Exit gate:
on a clean run of about 24 hours, visits with refill ratio at least 1 under a
strong push are rejected clearly more often than draining ones, with enough
decided visits in each group, before `zones.refill_strength` is switched on.
