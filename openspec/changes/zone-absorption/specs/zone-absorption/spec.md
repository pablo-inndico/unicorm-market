## ADDED Requirements

### Requirement: Pressure on a visited band
While the price visits a band, the host SHALL measure the aggressor notional pushed into it, its rate per second, the displayed depth of the side being hit and, once the push reaches `zones.min_hold_quote`, the refill ratio `(depth_now - depth_open + pushed) / pushed`.

#### Scenario: A band refilled as fast as it is hit
- **WHEN** buyers take 500 quote from the asks of a band and its asks show the same depth afterwards
- **THEN** the refill ratio is 1 and the push rate is 500 over the seconds of the visit

#### Scenario: A band that drains
- **WHEN** 400 quote is taken and the asks fall by 400
- **THEN** the refill ratio is 0

### Requirement: Zones remember how much they put back
Each tested visit SHALL leave the share of its hits replaced, in `[0, 1]`, in the day memory of its band, and the zone map SHALL report its mean as `refill_share`.

### Requirement: Refill strength is off until validated
Under `zones.refill_strength`, off by default, the heat of a band SHALL be weighed by `(refilled + 1) / (refill_visits + 2)` instead of its hold share.

#### Scenario: Two bands with the same heat and holds
- **WHEN** one band replaced every hit of four tested visits and the other none
- **THEN** with the key off both have the same strength, and with it on the draining band keeps a fifth of the other's heat

### Requirement: The touch report
`v2-flow-report` SHALL print a ZONE TOUCHES table of tested visits, rejected or broken 3 bps past an edge within five minutes, by refill ratio, push rate and zone.
