## ADDED Requirements

### Requirement: Held slow votes
Under `fusion.hold_slow_votes`, a Thesis or Context piece that voted at the previous instant SHALL keep its side while its reading keeps that sign, and SHALL let it go at zero, on the other sign, or on warm-up, invalid or stale input.

#### Scenario: A rise concentrated at the end of the window
- **WHEN** a ten-minute move is not spread over its window and the piece voted up at the previous instant
- **THEN** it votes up with hold on, and says nothing with hold off

### Requirement: The channel is read along its slope
A window whose least-squares line moved more than its straightened width SHALL lean, with its edges read along the line. A leaning channel SHALL NOT be faded, and no edge SHALL be faded against the lean of the outer window.

#### Scenario: A rising channel
- **WHEN** price swings 20 bps around a line rising 60 bps in ten minutes
- **THEN** the channel is about 20 bps wide, leans up, and neither edge votes
