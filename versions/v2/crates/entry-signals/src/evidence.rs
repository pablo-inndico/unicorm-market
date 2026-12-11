//! One piece of directional evidence as an immutable value.
//!
//! Definition: a piece observes the market and concludes "up", "down" or
//! "no vote", with a conviction in `[0, 1]`, for one rung of the horizon
//! ladder, usable for a stated time after it was observed.
//! Rationale: fusion can only be transparent if every piece speaks the same
//! language in the same units, and a decision can only be reproduced if its
//! inputs cannot change after they were built.
//! Validation: construction invariants in `evidence_spec.rs`; the predictive
//! value of each piece is measured separately by the direction scoreboard.
use crate::Direction;

/// Why evidence could not be built.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvidenceError {
    StrengthOutOfRange,
    UnnamedPiece,
    NoValidityWindow,
    VoteWithoutStrength,
    ValidityOverflow,
}

/// What kind of market fact a piece reads.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum EvidenceFamily {
    OrderFlow,
    Liquidity,
    Derivatives,
    ForcedFlow,
    Regime,
    Excitation,
    Structure,
    /// How large accounts are positioned.
    Positioning,
}

/// Rung of the horizon ladder a piece speaks for.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum HorizonRole {
    Thesis,
    Context,
    Risk,
    Timing,
}

/// Why a piece gives no vote.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Abstention {
    WarmingUp,
    NoSignal,
    InputInvalid,
    /// The measurement is older than its validity window.
    StaleInput,
}

/// Whether evidence may still be used at a reading instant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Freshness {
    NotYetObserved,
    Fresh,
    Stale,
}

/// Conviction of a vote: a fraction in `[0, 1]`, never a percent.
///
/// A piece derives it from its own measurement; no piece and no fusion step
/// multiplies it by a hand-set weight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strength(f64);

impl Strength {
    /// No conviction: the strength of an abstention and of stale evidence.
    pub const NONE: Self = Self(0.0);

    /// Rejects a value that is not finite or lies outside `[0, 1]`.
    pub fn new(fraction: f64) -> Result<Self, EvidenceError> {
        if fraction.is_finite() && (0.0..=1.0).contains(&fraction) {
            Ok(Self(fraction))
        } else {
            Err(EvidenceError::StrengthOutOfRange)
        }
    }

    /// The fraction in `[0, 1]`.
    #[must_use]
    pub const fn fraction(self) -> f64 {
        self.0
    }
}

/// Fixed identity of a piece: its name, what it reads, the ladder rung it
/// speaks for and how long one reading stays usable, in microseconds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EvidenceDescriptor {
    piece: &'static str,
    family: EvidenceFamily,
    role: HorizonRole,
    valid_for_us: u64,
    /// Span of market history the piece observed; zero when undeclared.
    window_us: u64,
}

impl EvidenceDescriptor {
    /// Rejects a blank name and a zero validity window.
    pub fn new(
        piece: &'static str,
        family: EvidenceFamily,
        role: HorizonRole,
        valid_for_us: u64,
    ) -> Result<Self, EvidenceError> {
        if piece.trim().is_empty() {
            return Err(EvidenceError::UnnamedPiece);
        }
        if valid_for_us == 0 {
            return Err(EvidenceError::NoValidityWindow);
        }
        Ok(Self {
            piece,
            family,
            role,
            valid_for_us,
            window_us: 0,
        })
    }

    /// The same piece, declared to have observed `window_us` of history.
    #[must_use]
    pub const fn observing(mut self, window_us: u64) -> Self {
        self.window_us = window_us;
        self
    }

    #[must_use]
    pub const fn window_us(&self) -> u64 {
        self.window_us
    }

    /// The same family and validity under another name and role.
    pub(crate) fn on_rung(
        self,
        piece: &'static str,
        role: HorizonRole,
    ) -> Result<Self, EvidenceError> {
        Ok(Self::new(piece, self.family, role, self.valid_for_us)?.observing(self.window_us))
    }
}

/// What a piece concluded.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Conclusion {
    Vote(Direction, Strength),
    Abstained(Abstention),
}

/// One immutable piece of directional evidence.
///
/// Built once by a validating constructor; it has no setter. Times are
/// exchange event times in microseconds since the Unix epoch. The settings
/// fingerprint names the parameters the piece was computed under.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Evidence {
    descriptor: EvidenceDescriptor,
    conclusion: Conclusion,
    observed_at_us: u64,
    expires_at_us: u64,
    settings_fingerprint: u64,
}

impl Evidence {
    /// A directional vote. A vote without strength is an abstention and is
    /// rejected, as is a validity window that overflows the clock.
    pub fn vote(
        descriptor: EvidenceDescriptor,
        direction: Direction,
        strength: Strength,
        observed_at_us: u64,
        settings_fingerprint: u64,
    ) -> Result<Self, EvidenceError> {
        if strength == Strength::NONE {
            return Err(EvidenceError::VoteWithoutStrength);
        }
        let expires_at_us = observed_at_us
            .checked_add(descriptor.valid_for_us)
            .ok_or(EvidenceError::ValidityOverflow)?;
        Ok(Self {
            descriptor,
            conclusion: Conclusion::Vote(direction, strength),
            observed_at_us,
            expires_at_us,
            settings_fingerprint,
        })
    }

    /// An explicit "no vote" with its reason.
    #[must_use]
    pub fn abstain(
        descriptor: EvidenceDescriptor,
        reason: Abstention,
        observed_at_us: u64,
        settings_fingerprint: u64,
    ) -> Self {
        Self {
            descriptor,
            conclusion: Conclusion::Abstained(reason),
            observed_at_us,
            expires_at_us: observed_at_us.saturating_add(descriptor.valid_for_us),
            settings_fingerprint,
        }
    }

    /// Span of market history the piece observed; zero when undeclared.
    #[must_use]
    pub const fn window_us(&self) -> u64 {
        self.descriptor.window_us
    }
    #[must_use]
    pub fn descriptor(&self) -> EvidenceDescriptor {
        self.descriptor
    }
    #[must_use]
    pub fn piece(&self) -> &'static str {
        self.descriptor.piece
    }
    #[must_use]
    pub fn family(&self) -> EvidenceFamily {
        self.descriptor.family
    }
    #[must_use]
    pub fn role(&self) -> HorizonRole {
        self.descriptor.role
    }
    #[must_use]
    pub fn observed_at_us(&self) -> u64 {
        self.observed_at_us
    }
    /// Last instant, inclusive, at which the evidence is fresh.
    #[must_use]
    pub fn expires_at_us(&self) -> u64 {
        self.expires_at_us
    }
    #[must_use]
    pub fn settings_fingerprint(&self) -> u64 {
        self.settings_fingerprint
    }
    /// The reason, when the piece gave no vote.
    #[must_use]
    pub fn abstention(&self) -> Option<Abstention> {
        match self.conclusion {
            Conclusion::Abstained(reason) => Some(reason),
            Conclusion::Vote(..) => None,
        }
    }

    /// Whether the evidence may be used at `now_us` (exchange event time).
    #[must_use]
    pub fn freshness_at(&self, now_us: u64) -> Freshness {
        if now_us < self.observed_at_us {
            Freshness::NotYetObserved
        } else if now_us > self.expires_at_us {
            Freshness::Stale
        } else {
            Freshness::Fresh
        }
    }

    fn fresh_vote_at(&self, now_us: u64) -> Option<(Direction, Strength)> {
        match (self.conclusion, self.freshness_at(now_us)) {
            (Conclusion::Vote(direction, strength), Freshness::Fresh) => {
                Some((direction, strength))
            }
            _ => None,
        }
    }

    /// The side voted for; `None` for an abstention and for evidence that is
    /// stale or not yet observed at `now_us`.
    #[must_use]
    pub fn vote_at(&self, now_us: u64) -> Option<Direction> {
        self.fresh_vote_at(now_us).map(|(direction, _)| direction)
    }

    /// The conviction usable at `now_us`; none without a fresh vote.
    #[must_use]
    pub fn strength_at(&self, now_us: u64) -> Strength {
        self.fresh_vote_at(now_us)
            .map_or(Strength::NONE, |(_, strength)| strength)
    }

    /// Strength signed by side, a ratio in `[-1, 1]`: positive for up.
    #[must_use]
    pub fn signed_strength_at(&self, now_us: u64) -> f64 {
        self.fresh_vote_at(now_us)
            .map_or(0.0, |(direction, strength)| {
                direction.sign() * strength.fraction()
            })
    }
}
