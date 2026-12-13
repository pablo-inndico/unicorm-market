//! The running level of the spot-perpetual basis, so the basis piece can
//! vote on how far the basis moved from it rather than on its level.
//!
//! Definition: `level` is an exponentially weighted mean of the basis
//! readings on exchange time with time constant `basis.baseline_us`;
//! `shift = basis - level`, in basis points.
//! Formula: on a reading `b` taken `dt` after the previous one,
//! `level <- level + (1 - exp(-dt / tau)) (b - level)`.
//! Source: the basis between a perpetual and its spot holds a standing
//! level set by funding and carry (Ackerer, Hugonnier and Jermann, 2023,
//! "Perpetual futures pricing"); a lead of one market over the other shows
//! as a departure from that level, not as the level itself.
//! Hypothesis: the level alone says nothing about the next move; on the
//! run of 2026-12-13 the raw basis stood near -5 bps and the piece voted
//! down at every reading. A shift away from the level is what may lead.
//! Validation: the direction scoreboard of a shadow run with the key on,
//! against the same run's history with it off.
use v2_entry_signals::pieces::{Frozen, Measured};

use crate::{Measurement, RollingState};

/// The running level of the basis.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BasisLevel {
    level: Option<f64>,
    first_us: u64,
    last_us: u64,
}

impl BasisLevel {
    /// Adds a reading `basis` taken at `now_us` under time constant `tau_us`.
    pub fn add(&mut self, now_us: u64, basis: f64, tau_us: u64) {
        if !basis.is_finite() || tau_us == 0 {
            return;
        }
        match self.level {
            None => {
                self.level = Some(basis);
                self.first_us = now_us;
            }
            Some(level) if now_us > self.last_us => {
                let dt = (now_us - self.last_us) as f64;
                let weight = 1.0 - (-dt / tau_us as f64).exp();
                self.level = Some(level + weight * (basis - level));
            }
            Some(_) => {}
        }
        self.last_us = self.last_us.max(now_us);
    }

    /// `basis - level`, warming up until `tau_us` has been observed.
    #[must_use]
    pub fn shift(&self, basis: Frozen<f64>, now_us: u64, tau_us: u64) -> Frozen<f64> {
        let ready = self
            .level
            .filter(|_| now_us.saturating_sub(self.first_us) >= tau_us);
        basis.then(|value| match ready {
            Some(level) => Measured::Ready(value - level),
            None => Measured::WarmingUp,
        })
    }
}

impl RollingState {
    /// Adds the basis `record` read to the running level, when the level
    /// is on. Read at the next instant only.
    pub fn remember_basis(&mut self, record: &Measurement, tau_us: u64) {
        if let Some(basis) = record.picture.basis_bps {
            self.basis.add(record.instant_us(), basis, tau_us);
        }
    }
}

#[cfg(test)]
#[path = "basis_spec.rs"]
mod spec;
