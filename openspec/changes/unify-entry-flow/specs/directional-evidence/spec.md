## Purpose

One immutable value for a piece of directional evidence, so every piece votes
in the same units and fusion needs no hand-set weights.

## ADDED Requirements

### Requirement: Evidence SHALL be an immutable validated value

Evidence SHALL carry piece identity, family, horizon role, vote (up, down or
abstain), strength in `[0, 1]`, observation time and validity window in
microseconds. It SHALL have no setter.

#### Scenario: Out-of-range strength
- **WHEN** a strength outside `[0, 1]` or not finite is supplied
- **THEN** construction is rejected

#### Scenario: Abstention carries no strength
- **WHEN** a piece abstains
- **THEN** its strength is zero

#### Scenario: Stale evidence carries no vote
- **WHEN** evidence is read at an instant after its validity window, or before its observation time
- **THEN** it yields no vote

### Requirement: Every piece SHALL be a pure function of one frozen input

#### Scenario: Same input, same evidence
- **WHEN** a piece is evaluated twice on the same input snapshot
- **THEN** it returns equal evidence
