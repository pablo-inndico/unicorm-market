//! Fusion of the directional evidence valid at one decision instant.
use v2_operation_settings::{FusionSettings, LadderSettings, OperationSnapshot};

use crate::{DecisionInstant, Direction, Evidence, EvidenceFamily, HorizonRole, Strength};

/// Why the fusion proposes no trade.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NoTrade {
    /// The instant was taken under other settings than the rule's.
    ForeignSettings,
    NoThesis,
    NoContext,
    ThesisContextConflict,
    RiskOpposes,
    TimingNotAligned,
    TooFewFamilies,
}

/// A side with its strength, or no trade with its reason.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FusedOutcome {
    Trade {
        direction: Direction,
        strength: Strength,
    },
    NoTrade(NoTrade),
}

/// The decision of the fusion at one instant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fused {
    outcome: FusedOutcome,
    instant_us: u64,
    settings_fingerprint: u64,
}

impl Fused {
    #[must_use]
    pub const fn outcome(&self) -> FusedOutcome {
        self.outcome
    }
    #[must_use]
    pub const fn instant_us(&self) -> u64 {
        self.instant_us
    }
    #[must_use]
    pub const fn settings_fingerprint(&self) -> u64 {
        self.settings_fingerprint
    }
}

/// Net of one role: the mean of its family nets, and the families that
/// took each side.
#[derive(Default)]
struct RoleNet {
    families: Vec<(EvidenceFamily, f64, f64)>,
}

impl RoleNet {
    fn add(&mut self, family: EvidenceFamily, signed: f64) {
        match self.families.iter_mut().find(|entry| entry.0 == family) {
            Some(entry) => {
                entry.1 += signed;
                entry.2 += 1.0;
            }
            None => self.families.push((family, signed, 1.0)),
        }
    }

    /// Each family's mean signed strength, zero below the family gate.
    fn family_nets(&self, keys: &FusionSettings) -> impl Iterator<Item = (EvidenceFamily, f64)> {
        self.families.iter().map(|(family, sum, count)| {
            let net = sum / count;
            let sided = net.abs() >= keys.family_min_net;
            (*family, if sided { net } else { 0.0 })
        })
    }

    /// The mean of the family nets, `None` below the role gate.
    fn net(&self, keys: &FusionSettings) -> Option<f64> {
        if self.families.is_empty() {
            return None;
        }
        let sum: f64 = self.family_nets(keys).map(|(_, net)| net).sum();
        let net = sum / self.families.len() as f64;
        (net.abs() >= keys.role_min_net && net != 0.0).then_some(net)
    }
}

/// The context rung a window of `window_us` speaks for: the longest one it
/// covers, shortest rung first; `None` when it covers none.
#[must_use]
pub fn context_rung(window_us: u64, ladder: &LadderSettings) -> Option<usize> {
    let covered = ladder
        .context_us()
        .into_iter()
        .filter(|rung| window_us >= *rung);
    covered.count().checked_sub(1)
}

/// Fuses `evidence` at `instant` under `settings`.
///
/// Rule: only votes that are valid at the instant, not observed after it
/// and taken under the same settings count. A vote counts for the thesis
/// only if its piece observed at least `ladder.thesis_us` of history, and
/// for the context only over at least the shortest context rung. Inside a role each family
/// states the mean signed strength of its pieces; the role states the mean
/// of its families. Each context vote belongs to the longest context rung
/// its window covers; the thesis must take a side, at least
/// `min_context_rungs` rungs must take it too and none the other;
/// risk may only veto; timing must point the same way to trigger and never
/// chooses. At least `min_families` different families must side with the
/// decision. The strength is that of the weakest of thesis, context and
/// timing. No piece has a weight.
#[must_use]
pub fn fuse(
    evidence: &[Evidence],
    instant: DecisionInstant,
    settings: &OperationSnapshot,
) -> Fused {
    let now_us = instant.exchange_time_us();
    let fingerprint = settings.fingerprint();
    let keys = &settings.direction.fusion;
    let fused = |outcome| Fused {
        outcome,
        instant_us: now_us,
        settings_fingerprint: fingerprint,
    };
    let refuse = |reason| fused(FusedOutcome::NoTrade(reason));
    if instant.settings_fingerprint() != fingerprint {
        return refuse(NoTrade::ForeignSettings);
    }
    let mut thesis = RoleNet::default();
    let mut context: [RoleNet; 3] = Default::default();
    let (mut risk, mut timing) = (RoleNet::default(), RoleNet::default());
    for item in evidence {
        let counts = item.settings_fingerprint() == fingerprint
            && item.observed_at_us() <= now_us
            && item.vote_at(now_us).is_some();
        // A slow role is spoken for only over a window that long.
        let ladder = &settings.direction.ladder;
        let rung = context_rung(item.window_us(), ladder);
        let long_enough = match item.role() {
            HorizonRole::Thesis => item.window_us() >= ladder.thesis_us,
            HorizonRole::Context => rung.is_some(),
            HorizonRole::Risk | HorizonRole::Timing => true,
        };
        if !(counts && long_enough) {
            continue;
        }
        let role = match item.role() {
            HorizonRole::Thesis => &mut thesis,
            HorizonRole::Context => &mut context[rung.unwrap_or(0)],
            HorizonRole::Risk => &mut risk,
            HorizonRole::Timing => &mut timing,
        };
        role.add(item.family(), item.signed_strength_at(now_us));
    }
    let Some(thesis_net) = thesis.net(keys) else {
        return refuse(NoTrade::NoThesis);
    };
    let sided: Vec<f64> = context.iter().filter_map(|rung| rung.net(keys)).collect();
    if sided.iter().any(|net| net * thesis_net < 0.0) {
        return refuse(NoTrade::ThesisContextConflict);
    }
    if sided.len() < keys.min_context_rungs {
        return refuse(NoTrade::NoContext);
    }
    // The context is as strong as its weakest agreeing rung.
    let context_net = sided
        .iter()
        .fold(f64::INFINITY, |weakest, net| weakest.min(net.abs()));
    if risk.net(keys).is_some_and(|net| net * thesis_net < 0.0) {
        return refuse(NoTrade::RiskOpposes);
    }
    let Some(timing_net) = timing.net(keys).filter(|net| net * thesis_net > 0.0) else {
        return refuse(NoTrade::TimingNotAligned);
    };
    let mut siding: Vec<EvidenceFamily> = Vec::new();
    for role in [&thesis, &risk, &timing].into_iter().chain(&context) {
        for (family, net) in role.family_nets(keys) {
            if net * thesis_net > 0.0 && !siding.contains(&family) {
                siding.push(family);
            }
        }
    }
    if siding.len() < keys.min_families {
        return refuse(NoTrade::TooFewFamilies);
    }
    let weakest = thesis_net
        .abs()
        .min(context_net.abs())
        .min(timing_net.abs());
    let direction = if thesis_net > 0.0 {
        Direction::Up
    } else {
        Direction::Down
    };
    match Strength::new(weakest.min(1.0)) {
        Ok(strength) => fused(FusedOutcome::Trade {
            direction,
            strength,
        }),
        Err(_) => refuse(NoTrade::NoThesis),
    }
}

#[cfg(test)]
#[path = "fusion_spec.rs"]
mod spec;

#[cfg(test)]
#[path = "fusion_window_spec.rs"]
mod window_spec;
