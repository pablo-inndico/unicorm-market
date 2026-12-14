use super::*;
pub(super) struct ScoredOrigin {
    pub record: usize,
    pub block: usize,
    pub stratum: Option<usize>,
    pub scores: [EvaluationScores; 7],
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finite_large_scores_keep_a_finite_mean_without_overflowing_the_sum() {
        let s = EvaluationScores {
            pinball_bps: [f64::MAX / 2.; 3],
            mean_pinball_bps: f64::MAX / 2.,
            covered: true,
            width_bps: f64::MAX / 2.,
            interval_score_bps: f64::MAX / 2.,
        };
        let actual = summary([&s; 128].into_iter());
        assert_eq!(actual.count, 128);
        assert_eq!(actual.mean_pinball_bps, Some(f64::MAX / 2.));
        assert_eq!(actual.coverage, Some(1.));
    }
}
pub(crate) fn summary<'a>(values: impl Iterator<Item = &'a EvaluationScores>) -> StudyScoreSummary {
    let mut n = 0usize;
    let mut sums = [0.; 4];
    for s in values {
        n += 1;
        let values = [
            s.mean_pinball_bps,
            f64::from(s.covered),
            s.width_bps,
            s.interval_score_bps,
        ];
        for (mean, value) in sums.iter_mut().zip(values) {
            *mean += (value - *mean) / n as f64;
        }
    }
    if n == 0 || sums.iter().any(|v| !v.is_finite()) {
        return StudyScoreSummary {
            count: n,
            ..StudyScoreSummary::default()
        };
    }
    StudyScoreSummary {
        count: n,
        mean_pinball_bps: Some(sums[0]),
        coverage: Some(sums[1]),
        mean_width_bps: Some(sums[2]),
        mean_interval_score_bps: Some(sums[3]),
    }
}
pub(super) fn metrics(rows: &[ScoredOrigin], model: usize) -> Option<StudyModelMetrics> {
    let overall = summary(rows.iter().map(|s| &s.scores[model]));
    Some(StudyModelMetrics {
        count: overall.count,
        mean_pinball_bps: overall.mean_pinball_bps?,
        coverage: overall.coverage?,
        mean_width_bps: overall.mean_width_bps?,
        mean_interval_score_bps: overall.mean_interval_score_bps?,
        blocks: std::array::from_fn(|k| {
            summary(
                rows.iter()
                    .filter(|s| s.block == k)
                    .map(|s| &s.scores[model]),
            )
        }),
        strata: std::array::from_fn(|k| {
            summary(
                rows.iter()
                    .filter(|s| s.stratum == Some(k))
                    .map(|s| &s.scores[model]),
            )
        }),
    })
}
