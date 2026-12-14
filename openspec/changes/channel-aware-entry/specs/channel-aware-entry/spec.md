## Purpose

Let the existing fusion and Risk use local channels, and enter maker at their
edges, without a separate decision path.

## ADDED Requirements

### Requirement: The channel SHALL vote as one more piece of evidence

`channel_edge` SHALL be a Structure family Thesis piece that goes through
`fuse` with no weight.

#### Scenario: Rebound confirmed by another family
- **WHEN** the mid is at the low edge of an intact channel and a Liquidity or Order flow piece also votes Up
- **THEN** fusion may name Up under its unchanged rule

#### Scenario: Outward pressure blocks the rebound
- **WHEN** the mid is at the low edge and the flow families vote Down strongly enough that Up falls below the minimum side share
- **THEN** fusion does not name Up

#### Scenario: No channel, no vote
- **WHEN** the channel is narrower than `channel.min_width_bps`, broken, or short of touches
- **THEN** `channel_edge` abstains

### Requirement: Edge pressure SHALL shape the target

#### Scenario: Holding far edge
- **WHEN** the fused strength toward the trade is below `channel.breakout_strength`
- **THEN** the target lies before the far edge by `ε`

#### Scenario: Far edge giving way
- **WHEN** the fused strength toward the trade is at least `channel.breakout_strength`
- **THEN** the target is the volatility target, even beyond the far edge

### Requirement: The entry leg SHALL be chosen in the plan and judged by Risk

#### Scenario: Maker on a rebound
- **WHEN** the plan is a rebound from the edge the mid sits on
- **THEN** Risk evaluates it with a maker entry leg, and Shadow rests a limit at the touch

#### Scenario: Risk veto places nothing
- **WHEN** Risk vetoes the maker plan
- **THEN** no order rests and the veto is recorded as today

#### Scenario: Not filled
- **WHEN** no trade prints through the limit by `passive.tick_quote` within `channel.rest_us`
- **THEN** the order is cancelled at zero cost and the port is free again
