# Design: steady direction signals

## Where each part lives

| Part | Module | Why |
|---|---|---|
| Hold rule | `entry-signals::pieces::engine` (`DirectionPiece::holding`) | The one rule that turns a reading into a vote |
| Memory of the last votes | `direction-host::held` (`HeldVotes`, `RollingState::remember_votes`) | The host owns the state between instants; the pieces stay pure |
| Remembering after each measurement | `runtime-service::direction_observation` | The owner that measures is the one that keeps the state |
| Key `fusion.hold_slow_votes` | `operation-settings` | Immutable, fingerprinted settings |
| Channel line | `entry-signals::channel_line` | Pure geometry of the window, used by `channel` |

## Hold rule

A Schmitt trigger whose exit is zero. A vote starts when the move is confirmed
(spread over its window) and `|v| >= threshold`. Once started, it is kept while
`v` has the same sign, with strength `min(|v| / saturation, 1)`. It is
released at `v = 0`, on the other sign, on warm-up, invalid or stale input. The
fusion's `family_min_net` still applies to the kept strength. The channel piece
is not held. Reproducibility holds: the memory is the previous measurement of
the same event sequence.

## Sloped channel

`b` is the least-squares slope of the mids on their index. Moving each mid
along it to the newest step straightens the window. The window leans when
`|b| x (n - 1)` exceeds the straightened width; otherwise it is read flat, as
before. Edges, touches and squeeze are read on the straightened mids, and the
channel of a moment ago is carried along its line before a break is judged.
The outer window leans by the same rule.

Edge votes: none in a leaning channel, and none against a leaning outer window.

## Measured before switching on (in-sample, 7.7 h of 2026-12-13)

These numbers chose the rules; they must be confirmed on the next run.

- **Channel**, replayed on the recorded mids, one per second:
  - flat channel (old): 4 vote episodes, 3 right after 5 minutes;
  - fading the edges of leaning channels as well: 15 episodes; all 9 of those
    inside a leaning channel went against the vote;
  - the rule kept (no fade in a leaning channel): 6 episodes, 4 right, +4.7
    bps after 10 minutes.
- **Hold**, approximated on the recorded votes. Sub-threshold signs are not
  recorded, so a vote is held until the other side votes: an upper bound.
  Thesis with both short and mid context on the same side:
  - 15:41–18:11 (fall): 2 % of instants as read, 27 % held; held episodes 29,
    +11.0 bps after 10 minutes, 86 % right; as read, 31 episodes, −8.6 bps.
  - 18:11–19:24 (rise): 3 % as read, 52 % held, aligned long.

## Validation

The next run with `fusion.hold_slow_votes = true` and `channel.enabled = true`
measures fusion candidates, their virtual paths against the clock control, and
channel rebounds, as in `channel-aware-entry`.
