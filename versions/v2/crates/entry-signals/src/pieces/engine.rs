//! The one rule that turns a signed measurement into directional evidence.
use v2_operation_settings::{LadderSettings, OperationSnapshot, VoteScale};

use crate::{
    Abstention, DecisionInstant, Direction, Evidence, EvidenceDescriptor, EvidenceError,
    EvidenceFamily, EvidencePiece, HorizonRole, Strength,
};

/// A measurement as it stood when it was frozen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Measured<T> {
    Ready(T),
    /// Its window or sample is not complete yet.
    WarmingUp,
    /// It was read from an input that cannot be trusted.
    Invalid,
}

/// One measurement frozen with the exchange time it was observed at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frozen<T> {
    measured: Measured<T>,
    observed_at_us: u64,
}

impl<T> Frozen<T> {
    #[must_use]
    pub const fn new(measured: Measured<T>, observed_at_us: u64) -> Self {
        Self {
            measured,
            observed_at_us,
        }
    }

    /// The measurement when it is ready; `None` while it warms up or is
    /// invalid.
    #[must_use]
    pub const fn ready(&self) -> Option<&T> {
        match &self.measured {
            Measured::Ready(value) => Some(value),
            Measured::WarmingUp | Measured::Invalid => None,
        }
    }

    /// The same instant with the measurement derived by `derive`; a
    /// warming or invalid input stays what it is.
    #[must_use]
    pub fn then<U>(self, derive: impl FnOnce(T) -> Measured<U>) -> Frozen<U> {
        let measured = match self.measured {
            Measured::Ready(value) => derive(value),
            Measured::WarmingUp => Measured::WarmingUp,
            Measured::Invalid => Measured::Invalid,
        };
        Frozen::new(measured, self.observed_at_us)
    }
}

/// Name, family and ladder rung of a piece.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PieceIdentity {
    pub name: &'static str,
    pub family: EvidenceFamily,
    pub role: HorizonRole,
}

/// A piece frozen for one decision.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DirectionPiece {
    descriptor: EvidenceDescriptor,
    scale: VoteScale,
    signed: Frozen<f64>,
    /// Whether the move it reads is spread over its window.
    confirmed: bool,
    /// The side it voted for at the previous instant, when it keeps it.
    held: Option<Direction>,
    settings_fingerprint: u64,
}

impl DirectionPiece {
    pub(crate) fn new(
        identity: PieceIdentity,
        scale: VoteScale,
        signed: Frozen<f64>,
        settings: &OperationSnapshot,
    ) -> Result<Self, EvidenceError> {
        let descriptor = EvidenceDescriptor::new(
            identity.name,
            identity.family,
            identity.role,
            scale.valid_for_us(),
        )?;
        Ok(Self {
            descriptor,
            scale,
            signed,
            confirmed: true,
            held: None,
            settings_fingerprint: settings.fingerprint(),
        })
    }

    #[must_use]
    pub const fn settings_fingerprint(&self) -> u64 {
        self.settings_fingerprint
    }

    /// The same frozen measurement, family and vote rule read on another
    /// rung of the horizon ladder under `name`. The host builds one of
    /// these per rung from a measurement taken over that rung's window.
    pub fn on_rung(self, name: &'static str, role: HorizonRole) -> Result<Self, EvidenceError> {
        let descriptor = self.descriptor.on_rung(name, role)?;
        Ok(Self { descriptor, ..self })
    }

    /// The same piece when the move it reads is `spread` over its window.
    /// When the move is concentrated in a part of the window, a ready
    /// measurement starts no vote. A warm-up and an invalid input stay
    /// what they are.
    #[must_use]
    pub fn confirmed(self, spread: bool) -> Self {
        Self {
            confirmed: self.confirmed && spread,
            ..self
        }
    }

    /// The same piece holding the side it voted for at the previous
    /// instant: while its reading keeps that sign it votes that side,
    /// below its threshold or unconfirmed, with strength `min(|v| /
    /// saturation, 1)`; it lets go when the reading is zero or crosses to
    /// the other side, warms up, is invalid or stale. A Schmitt trigger
    /// whose exit is zero: a ten-minute reading no longer switches on and
    /// off at its threshold second by second.
    #[must_use]
    pub fn holding(self, held: Option<Direction>) -> Self {
        Self { held, ..self }
    }

    /// The role the piece speaks for.
    #[must_use]
    pub const fn role(&self) -> HorizonRole {
        self.descriptor.role()
    }

    /// The same piece, declared over the history it observed.
    ///
    /// `nominal_us` is the window its measurement is defined over and
    /// decides the role: a Thesis piece defined over less than
    /// `ladder.thesis_us`, or a Context piece over less than the shortest
    /// context rung, cannot speak for that role and is re-assigned to Risk
    /// when its window reaches the fast risk rung and to Timing otherwise.
    /// `observed_us` is how much history existed; the evidence declares
    /// the smaller of the two, so a young state cannot pass for a long
    /// window.
    #[must_use]
    pub fn observing(self, nominal_us: u64, observed_us: u64, ladder: &LadderSettings) -> Self {
        let descriptor = self.descriptor.on_ladder(nominal_us, ladder);
        Self {
            descriptor: descriptor.observing(nominal_us.min(observed_us)),
            ..self
        }
    }
}

impl DirectionPiece {
    fn abstain(&self, reason: Abstention, instant: DecisionInstant) -> Evidence {
        Evidence::abstain(
            self.descriptor,
            reason,
            instant.exchange_time_us(),
            self.settings_fingerprint,
        )
    }

    /// The vote of a usable measurement: the sign gives the side and
    /// `min(|v| / saturation, 1)` the strength; below the threshold there
    /// is no signal.
    fn vote(&self, value: f64, instant: DecisionInstant) -> Evidence {
        let magnitude = value.abs();
        let direction = if value > 0.0 {
            Direction::Up
        } else {
            Direction::Down
        };
        let starts = self.confirmed && magnitude >= self.scale.threshold();
        let kept = value != 0.0 && self.held == Some(direction);
        if !(starts || kept) {
            return self.abstain(Abstention::NoSignal, instant);
        }
        let fraction = (magnitude / self.scale.saturation()).min(1.0);
        Strength::new(fraction)
            .and_then(|strength| {
                Evidence::vote(
                    self.descriptor,
                    direction,
                    strength,
                    self.signed.observed_at_us,
                    self.settings_fingerprint,
                )
            })
            .unwrap_or_else(|_| self.abstain(Abstention::InputInvalid, instant))
    }
}

impl EvidencePiece for DirectionPiece {
    fn descriptor(&self) -> EvidenceDescriptor {
        self.descriptor
    }

    fn evidence_at(&self, instant: DecisionInstant) -> Evidence {
        let now_us = instant.exchange_time_us();
        let Some(age_us) = now_us.checked_sub(self.signed.observed_at_us) else {
            return self.abstain(Abstention::InputInvalid, instant);
        };
        match self.signed.measured {
            Measured::WarmingUp => self.abstain(Abstention::WarmingUp, instant),
            Measured::Invalid => self.abstain(Abstention::InputInvalid, instant),
            Measured::Ready(value) if !value.is_finite() => {
                self.abstain(Abstention::InputInvalid, instant)
            }
            Measured::Ready(_) if age_us > self.scale.valid_for_us() => {
                self.abstain(Abstention::StaleInput, instant)
            }
            Measured::Ready(value) => self.vote(value, instant),
        }
    }
}

#[cfg(test)]
#[path = "engine_spec.rs"]
mod spec;
