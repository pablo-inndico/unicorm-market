//! Paired moving blocks within frozen time blocks. No IID fallback or replicate matrix.
use super::*;
pub(super) struct Pair {
    pub at: UnixMicros,
    pub epochs: [Option<([u8; 32], u64)>; 3],
    pub block: usize,
    pub improvement: v2_runtime_core::BasisPoints,
    pub covered: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pair(at: u64, block: usize, generation: u64, improvement: f64) -> Pair {
        Pair {
            at,
            epochs: [Some(([1; 32], generation)); 3],
            block,
            improvement,
            covered: true,
        }
    }
    #[test]
    fn every_matched_origin_requires_supported_run_instead_of_being_silently_omitted() {
        let mut pairs = Vec::new();
        for block in 0..3 {
            for i in 0..21 {
                pairs.push(pair(i, block, if i == 20 { 2 } else { 1 }, 1.));
            }
        }
        assert!(intervals(&pairs, 1).unwrap().is_none());
    }
    #[test]
    fn replicate_stream_preserves_original_run_weights_and_fixed_seed() {
        let mut pairs = Vec::new();
        for block in 0..3 {
            for i in 0..10 * (block + 1) {
                pairs.push(pair(i as u64, block, 1, 2. * block as f64));
            }
        }
        let first = intervals(&pairs, 1).unwrap().unwrap();
        let second = intervals(&pairs, 1).unwrap().unwrap();
        assert!((first.0.lower_bps - 8. / 3.).abs() < 1e-12);
        assert!((first.0.upper_bps - 8. / 3.).abs() < 1e-12);
        assert_eq!(first.0.lower_bps, second.0.lower_bps);
        assert_eq!(first.1.lower_fraction, 1.);
    }
}
fn next(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *seed;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}
pub(super) fn intervals(
    pairs: &[Pair],
    stride: u64,
) -> Result<Option<(StudyImprovementInterval, StudyCoverageInterval)>, InputReason> {
    let groups: [Vec<&Pair>; 3] =
        std::array::from_fn(|k| pairs.iter().filter(|p| p.block == k).collect());
    let mut runs = Vec::new();
    for group in &groups {
        if group.is_empty() {
            return Ok(None);
        }
        let mut start = 0;
        for end in 1..=group.len() {
            let split = end == group.len()
                || group[end].at.checked_sub(group[end - 1].at) != Some(stride)
                || group[end].epochs != group[end - 1].epochs;
            if split {
                if end - start < STUDY_BLOCK_LENGTH {
                    return Ok(None);
                }
                runs.push(&group[start..end]);
                start = end;
            }
        }
    }
    let mut improvements = [0.; STUDY_BOOTSTRAP_REPLICATES];
    let mut coverage = [0.; STUDY_BOOTSTRAP_REPLICATES];
    let mut seed = STUDY_BOOTSTRAP_SEED;
    for replicate in 0..STUDY_BOOTSTRAP_REPLICATES {
        let mut improvement = 0.;
        let mut covered = 0usize;
        for run in &runs {
            let mut count = 0;
            while count < run.len() {
                let offset = (next(&mut seed) % run.len() as u64) as usize;
                let take = STUDY_BLOCK_LENGTH.min(run.len() - count);
                // Circular blocks give equal marginal support to every origin in this run.
                for j in 0..take {
                    let p = run[(offset + j) % run.len()];
                    improvement += p.improvement / pairs.len() as f64;
                    covered += usize::from(p.covered);
                }
                count += take;
            }
        }
        if !improvement.is_finite() {
            return Err(InputReason::NonFinite);
        }
        improvements[replicate] = improvement;
        coverage[replicate] = covered as f64 / pairs.len() as f64;
    }
    improvements.sort_by(f64::total_cmp);
    coverage.sort_by(f64::total_cmp);
    Ok(Some((
        StudyImprovementInterval {
            lower_bps: improvements[24],
            upper_bps: improvements[974],
        },
        StudyCoverageInterval {
            lower_fraction: coverage[24],
            upper_fraction: coverage[974],
        },
    )))
}
