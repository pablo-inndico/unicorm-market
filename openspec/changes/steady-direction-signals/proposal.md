# Steady direction signals

## Why

On 2026-12-13 BTC rose about 87 bps between 18:10 and 19:25 Madrid time, and
fusion proposed one long, at the local top. The recorded measurements show why:

- The ten-minute pieces never switched side, but each vote lasted a median of
  4 to 6 seconds. `trend@thesis` was on 18 % of the time. A reading near its
  threshold, or a move whose spread check changes second by second, turns the
  vote on and off. Fusion needs thesis and context on in the same second, so
  it found no thesis 70 % of the time.
- The flat ten-minute channel sat at its upper edge during the rise and voted
  short 24 times.

The operator approved, on 2026-12-13, holding slow votes and reading the
channel along its slope, measured before they are switched on.

## What changes

- **Held slow votes** (`entry-signals::pieces::engine`, `direction-host::held`):
  under `fusion.hold_slow_votes` (off by default), a Thesis or Context piece
  that voted keeps its side while its reading keeps that sign, below its
  threshold or unconfirmed. It lets go at zero, on the other sign, on warm-up,
  invalid or stale input. The exit is zero: no new parameter.
- **Sloped channel** (`entry-signals::channel_line`, `channel`): a window whose
  least-squares line moved more than its own straightened width leans. Its
  edges are read along the line. A leaning channel is not faded, and no edge
  is faded against the lean of the outer window. No new parameter.

Timing keeps its role: it still has to point the thesis way in the same
second. With a held thesis that comes within seconds, so no change is made to
fusion.

## Out of scope

Fusion rules, Risk rules, the entry flow and live execution.
