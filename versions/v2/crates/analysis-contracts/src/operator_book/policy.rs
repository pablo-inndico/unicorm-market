use super::*;
use v2_runtime_core::{BookAnalysisPolicy, SessionState, SettingsCandidate};

/// Human/operator boundary only. Internal owners always retain the full Arc.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BookPolicyWire {
    pub enabled: bool,
    pub band_edges_bps: Vec<BasisPoints>,
    pub sample_cadence_us: DurationMicros,
    pub concentration_min_share: Ratio,
    pub persistence_min_coverage_bps: u16,
    pub depletion_trigger_fraction: Ratio,
    pub recovery_fraction: Ratio,
}
impl Default for BookPolicyWire {
    fn default() -> Self {
        Self::from(&BookAnalysisPolicy::default())
    }
}
impl From<&BookAnalysisPolicy> for BookPolicyWire {
    fn from(p: &BookAnalysisPolicy) -> Self {
        Self {
            enabled: p.enabled,
            band_edges_bps: p.band_edges_bps.clone(),
            sample_cadence_us: p.sample_cadence_us,
            concentration_min_share: p.concentration_min_share,
            persistence_min_coverage_bps: p.persistence_min_coverage_bps,
            depletion_trigger_fraction: p.depletion_trigger_fraction,
            recovery_fraction: p.recovery_fraction,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum BookEdit {
    Toggle,
    Bands,
    Cadence,
    Concentration,
    Coverage,
    Depletion,
    Recovery,
}
impl BookEdit {
    pub fn stage(self, whole: &mut SettingsCandidate, session: SessionState) -> Result<(), String> {
        if session != SessionState::Closed {
            return Err("book settings are locked while session is OPEN".into());
        }
        let next = self.prepare(
            &whole.book_analysis,
            whole.operation_profile().policy.fast_window_us,
        )?;
        whole.book_analysis = next;
        Ok(())
    }
    /// External operator edit preparation only; never a module configuration.
    /// Validates the bounded changed policy off the runtime lock. Apply validates ALL Settings.
    pub fn prepare(
        self,
        current: &BookAnalysisPolicy,
        fast_window_us: DurationMicros,
    ) -> Result<BookAnalysisPolicy, String> {
        if current.band_edges_bps.len() > 8 {
            return Err("oversized staged policy".into());
        }
        let mut next = current.clone();
        let p = &mut next;
        match self {
            Self::Toggle => p.enabled = !p.enabled,
            Self::Bands => {
                let presets = [
                    vec![1., 2., 5., 10., 25.],
                    vec![5., 10., 25., 50., 100.],
                    vec![10., 25., 50., 100., 250.],
                ];
                let i = presets
                    .iter()
                    .position(|x| x == &p.band_edges_bps)
                    .map_or(0, |i| (i + 1) % presets.len());
                p.band_edges_bps = presets[i].clone();
            }
            Self::Cadence => {
                p.sample_cadence_us = cycle(p.sample_cadence_us, &[100000, 250000, 500000])
            }
            Self::Concentration => {
                p.concentration_min_share = cycle(p.concentration_min_share, &[0.25, 0.5, 0.75])
            }
            Self::Coverage => {
                p.persistence_min_coverage_bps =
                    cycle(p.persistence_min_coverage_bps, &[9000, 9500, 10000])
            }
            Self::Depletion => {
                p.depletion_trigger_fraction = cycle(p.depletion_trigger_fraction, &[0.2, 0.3, 0.5])
            }
            Self::Recovery => p.recovery_fraction = cycle(p.recovery_fraction, &[0.9, 0.95, 1.]),
        }
        if !next.valid(fast_window_us) {
            return Err("invalid book policy for operation horizon".into());
        }
        Ok(next)
    }
}
fn cycle<T: Copy + PartialEq>(value: T, choices: &[T]) -> T {
    choices[choices
        .iter()
        .position(|x| *x == value)
        .map_or(0, |i| (i + 1) % choices.len())]
}
