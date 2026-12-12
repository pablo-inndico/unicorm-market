//! The agreement reading of one fusion: how the votes of the instant are
//! split, as plain statistics of the present.
//!
//! Definition: over the slow slots (the thesis and each context rung) every
//! family states the mean signed strength `m` of its pieces. With
//! `up = sum(max(m, 0))` and `down = sum(max(-m, 0))` over every family of
//! every slow slot:
//! `long_share = up / (up + down)`, `short_share = down / (up + down)`,
//! `conflict = 1 - |long_share - short_share|`; all three are zero when
//! nothing voted. The net of a role is the mean of its family nets, a
//! family below `fusion.family_min_net` counting as zero. The context
//! pressure is `sum(|net|) / 3` over the rungs whose net has the sign of
//! the thesis net (`for`) and over those with the other sign (`against`).
//! Units: nets are ratios in `[-1, 1]`; shares, conflict and pressures are
//! fractions in `[0, 1]`.
//! Rationale: the share of the voting strength on each side is how much of
//! the slow evidence agrees, family by family; no piece has a weight and
//! the risk and timing roles, which never choose the side, are left out of
//! the shares. These are agreement shares of the live readings. They are
//! not probabilities, are fitted to nothing and are calibrated by nothing.
use v2_operation_settings::FusionSettings;

use crate::EvidenceFamily;
use crate::units::{Fraction, Ratio};

/// The agreement of the votes at one instant. Immutable.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Agreement {
    pub(crate) thesis_net: Option<Ratio>,
    pub(crate) context_nets: [Option<Ratio>; 3],
    pub(crate) risk_net: Option<Ratio>,
    pub(crate) timing_net: Option<Ratio>,
    pub(crate) long_share: Fraction,
    pub(crate) short_share: Fraction,
    pub(crate) conflict: Fraction,
    pub(crate) context_for: Fraction,
    pub(crate) context_against: Fraction,
}

impl Agreement {
    /// Net of the thesis role; `None` when no thesis piece voted.
    #[must_use]
    pub const fn thesis_net(&self) -> Option<Ratio> {
        self.thesis_net
    }
    /// Net of each context rung, shortest rung first.
    #[must_use]
    pub const fn context_nets(&self) -> [Option<Ratio>; 3] {
        self.context_nets
    }
    #[must_use]
    pub const fn risk_net(&self) -> Option<Ratio> {
        self.risk_net
    }
    #[must_use]
    pub const fn timing_net(&self) -> Option<Ratio> {
        self.timing_net
    }
    /// Share of the slow voting strength that points up.
    #[must_use]
    pub const fn long_share(&self) -> Fraction {
        self.long_share
    }
    /// Share of the slow voting strength that points down.
    #[must_use]
    pub const fn short_share(&self) -> Fraction {
        self.short_share
    }
    /// Zero when every slow vote agrees, one when they split evenly.
    #[must_use]
    pub const fn conflict(&self) -> Fraction {
        self.conflict
    }
    /// Graded strength of the context rungs on the side of the thesis.
    #[must_use]
    pub const fn context_for(&self) -> Fraction {
        self.context_for
    }
    /// Graded strength of the context rungs against the thesis.
    #[must_use]
    pub const fn context_against(&self) -> Fraction {
        self.context_against
    }
}

/// Votes of one role, family by family.
#[derive(Default)]
pub(crate) struct RoleNet {
    families: Vec<(EvidenceFamily, f64, f64)>,
}

impl RoleNet {
    pub(crate) fn add(&mut self, family: EvidenceFamily, signed: f64) {
        match self.families.iter_mut().find(|entry| entry.0 == family) {
            Some(entry) => {
                entry.1 += signed;
                entry.2 += 1.0;
            }
            None => self.families.push((family, signed, 1.0)),
        }
    }

    /// Each family's mean signed strength, zero below the family gate.
    pub(crate) fn family_nets(
        &self,
        keys: &FusionSettings,
    ) -> impl Iterator<Item = (EvidenceFamily, f64)> {
        self.families.iter().map(|(family, sum, count)| {
            let net = sum / count;
            let sided = net.abs() >= keys.family_min_net;
            (*family, if sided { net } else { 0.0 })
        })
    }

    /// The mean of the family nets, `None` below the role gate.
    pub(crate) fn net(&self, keys: &FusionSettings) -> Option<f64> {
        let net = self.raw_net(keys)?;
        (net.abs() >= keys.role_min_net && net != 0.0).then_some(net)
    }

    /// The mean of the family nets before the role gate; `None` when no
    /// piece of the role voted.
    pub(crate) fn raw_net(&self, keys: &FusionSettings) -> Option<f64> {
        if self.families.is_empty() {
            return None;
        }
        let sum: f64 = self.family_nets(keys).map(|(_, net)| net).sum();
        Some(sum / self.families.len() as f64)
    }
}

impl RoleNet {
    /// Voting strength of the families on each side: `(up, down)`.
    fn sides(&self) -> (f64, f64) {
        let means = self.families.iter().map(|(_, sum, count)| sum / count);
        means.fold((0.0, 0.0), |(up, down), mean: f64| {
            (up + mean.max(0.0), down + (-mean).max(0.0))
        })
    }
}

/// The reading of the four roles at one instant.
pub(crate) fn read(
    thesis: &RoleNet,
    context: &[RoleNet; 3],
    risk: &RoleNet,
    timing: &RoleNet,
    keys: &FusionSettings,
) -> Agreement {
    let slow = std::iter::once(thesis).chain(context);
    let (up, down) = slow.fold((0.0, 0.0), |(up, down), role| {
        let (role_up, role_down) = role.sides();
        (up + role_up, down + role_down)
    });
    let total = up + down;
    let share = |side: f64| if total > 0.0 { side / total } else { 0.0 };
    let (long_share, short_share) = (share(up), share(down));
    let conflict = if total > 0.0 {
        1.0 - (long_share - short_share).abs()
    } else {
        0.0
    };
    let thesis_net = thesis.raw_net(keys);
    let context_nets = [0, 1, 2].map(|rung| context[rung].raw_net(keys));
    // Graded pressure: the rungs with the thesis and those against it.
    let pressure = |with: bool| {
        let thesis = thesis_net.unwrap_or(0.0);
        let sided = context_nets.iter().flatten();
        let side = sided.filter(|net| (*net * thesis > 0.0) == with && *net * thesis != 0.0);
        side.map(|net| net.abs()).sum::<f64>() / context_nets.len() as f64
    };
    Agreement {
        thesis_net,
        context_nets,
        risk_net: risk.raw_net(keys),
        timing_net: timing.raw_net(keys),
        long_share,
        short_share,
        conflict,
        context_for: pressure(true),
        context_against: pressure(false),
    }
}
