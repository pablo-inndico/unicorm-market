//! Calendar DWB uncertainty; no metric, price, source identity or model is rebuilt.
use super::live_bridge::LivePairedScore;
use super::*;
mod support;
mod weights;
#[derive(Clone, Copy, Debug, Default)]
/// Observed chronological support; slots and epochs are counts, spans are microseconds.
/// Prefix ends at the quota's last selected slot, or the full schedule if insufficient.
pub struct CalendarSupport {
    pub selected: usize,
    pub scheduled_slots: usize,
    pub prefix_slots: usize,
    pub selected_span_us: u64,
    pub longest_unselected_gap: usize,
    pub occupied_l20_cells: usize,
    pub post_quota_slots: usize,
    pub observed_epoch_changes: [usize; 3],
}
#[derive(Clone, Copy, Debug)]
/// One preregistered bandwidth's basic intervals; coverage bounds are fractions.
/// Raw coverage bounds precede the final intersection with the parameter space.
pub struct CalendarBand {
    pub length: usize,
    pub improvement: StudyImprovementInterval,
    pub coverage: StudyCoverageInterval,
    pub raw_coverage_bounds: [f64; 2],
}
#[derive(Clone, Debug)]
/// Conservative envelope of both mandatory bandwidths, with auditable support.
/// This is uncertainty for verifiable paired outcomes, not model admission.
pub struct CalendarInference {
    pub policy: &'static str,
    pub improvement: StudyImprovementInterval,
    pub coverage: StudyCoverageInterval,
    pub bands: [CalendarBand; 2],
    pub support: [CalendarSupport; 3],
}
/// Paired absolute pinball improvement in bps, not a percentage-improvement CI.
pub fn calendar_paired_intervals(
    pairs: &[LivePairedScore],
    protocol: &FrozenStudyProtocol,
) -> Result<Option<CalendarInference>, InputReason> {
    if protocol.policy_version() != CALENDAR_LIVE_STUDY_VERSION {
        return Err(InputReason::WrongDefinition);
    }
    let support = calendar_support(pairs, protocol)?;
    if support
        .iter()
        .zip(STUDY_TEST_ROWS)
        .any(|(s, n)| s.selected < n)
    {
        return Ok(None);
    }
    let a = band(pairs, protocol.origin_stride_us(), CALENDAR_BANDWIDTHS[0])?;
    let b = band(pairs, protocol.origin_stride_us(), CALENDAR_BANDWIDTHS[1])?;
    let improvement = StudyImprovementInterval {
        lower_bps: a.improvement.lower_bps.min(b.improvement.lower_bps),
        upper_bps: a.improvement.upper_bps.max(b.improvement.upper_bps),
    };
    let coverage = StudyCoverageInterval {
        lower_fraction: a.coverage.lower_fraction.min(b.coverage.lower_fraction),
        upper_fraction: a.coverage.upper_fraction.max(b.coverage.upper_fraction),
    };
    Ok(Some(CalendarInference {
        policy: CALENDAR_DEPENDENCE_VERSION,
        improvement,
        coverage,
        bands: [a, b],
        support,
    }))
}
/// Calendar support is reported even when a final cohort has insufficient pairs.
pub fn calendar_support(
    pairs: &[LivePairedScore],
    protocol: &FrozenStudyProtocol,
) -> Result<[CalendarSupport; 3], InputReason> {
    if protocol.policy_version() != CALENDAR_LIVE_STUDY_VERSION {
        return Err(InputReason::WrongDefinition);
    }
    support::validate(pairs, protocol)
}

fn band(
    pairs: &[LivePairedScore],
    stride: u64,
    length: usize,
) -> Result<CalendarBand, InputReason> {
    let width = stride
        .checked_mul(length as u64)
        .ok_or(InputReason::OutOfRange)?;
    let times: Vec<_> = pairs.iter().map(|p| p.scheduled_us).collect();
    let mut geometry = weights::Geometry::new(&times, width)?;
    let mut normal = weights::Gaussian::new(STUDY_BOOTSTRAP_SEED ^ length as u64);
    let mut field = [0.; 642];
    let mut mean = [0.; 3];
    let mut cover = [0.; 3];
    for p in pairs {
        mean[p.block] += p.improvement_bps / STUDY_TEST_ROWS[p.block] as f64;
        cover[p.block] += (if p.covered { 1. } else { 0. }) / STUDY_TEST_ROWS[p.block] as f64;
    }
    let point: f64 = pairs.iter().map(|p| p.improvement_bps / 500.).sum();
    let coverage = pairs.iter().filter(|p| p.covered).count() as f64 / 500.;
    let mut loss_draws = [0.; STUDY_BOOTSTRAP_REPLICATES];
    let mut coverage_draws = [0.; STUDY_BOOTSTRAP_REPLICATES];
    for r in 0..STUDY_BOOTSTRAP_REPLICATES {
        geometry.fill(|| normal.sample(), &mut field[..pairs.len()])?;
        for (p, w) in pairs.iter().zip(&field) {
            // Fixed stratum weights n_b/500 cancel each stratum's 1/n_b.
            loss_draws[r] += (p.improvement_bps - mean[p.block]) * w / 500.;
            coverage_draws[r] += ((if p.covered { 1. } else { 0. }) - cover[p.block]) * w / 500.;
        }
    }
    let improvement = basic_bounds(point, &mut loss_draws)?;
    let raw = basic_bounds(coverage, &mut coverage_draws)?;
    if raw[1] < 0. || raw[0] > 1. {
        return Err(InputReason::OutOfRange);
    }
    Ok(CalendarBand {
        length,
        improvement: StudyImprovementInterval {
            lower_bps: improvement[0],
            upper_bps: improvement[1],
        },
        coverage: StudyCoverageInterval {
            lower_fraction: raw[0].max(0.),
            upper_fraction: raw[1].min(1.),
        },
        raw_coverage_bounds: raw,
    })
}
fn basic_bounds(point: f64, perturbations: &mut [f64; 1000]) -> Result<[f64; 2], InputReason> {
    if !point.is_finite() || perturbations.iter().any(|p| !p.is_finite()) {
        return Err(InputReason::NonFinite);
    }
    perturbations.sort_by(f64::total_cmp);
    let bounds = [point - perturbations[974], point - perturbations[24]];
    if bounds.iter().any(|x| !x.is_finite()) {
        return Err(InputReason::NonFinite);
    }
    Ok(bounds)
}
pub(super) fn fixed_intervals(
    pairs: &[bootstrap::Pair],
    protocol: &FrozenStudyProtocol,
) -> Result<Option<(StudyImprovementInterval, StudyCoverageInterval)>, InputReason> {
    if protocol.policy_version() != CALENDAR_LIVE_STUDY_VERSION {
        return bootstrap::intervals(pairs, protocol.origin_stride_us());
    }
    let mut selected = Vec::with_capacity(pairs.len());
    let stride = protocol.origin_stride_us();
    let allowance = protocol
        .settings()
        .operation_profile()
        .policy
        .decision_cadence_us
        / 10;
    for p in pairs {
        let start = protocol.test_blocks()[p.block].start_us;
        let offset = p.at.checked_sub(start).ok_or(InputReason::WrongScope)?;
        if offset % stride > allowance {
            return Err(InputReason::WrongScope);
        }
        selected.push(LivePairedScore {
            scheduled_us: p.at - offset % stride,
            epochs: p.epochs,
            block: p.block,
            improvement_bps: p.improvement,
            covered: p.covered,
        });
    }
    Ok(calendar_paired_intervals(&selected, protocol)?.map(|c| (c.improvement, c.coverage)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar_v3_basic_interval_uses_unclipped_perturbations_and_fixed_quantiles() {
        let mut values = std::array::from_fn(|i| i as f64);
        assert_eq!(basic_bounds(10., &mut values).unwrap(), [-964., -14.]);
        assert_eq!(
            values[999], 999.,
            "no perturbation may be clipped into a probability range"
        );
    }
}
