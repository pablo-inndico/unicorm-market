//! What a stated chance was worth: the share observed among the past
//! cases that stated about the same.
//!
//! Definition: the cases sorted by the stated value and cut into `BINS`
//! equal groups; a value reads the observed share of its group. Source:
//! histogram binning (Zadrozny and Elkan (2001), ICML). It only restates
//! chances for the reader; no rule uses it. Validation: the same groups
//! on the judged year.
const BINS: usize = 20;

/// The upper stated bound and the observed share of each group.
pub struct Calibration(Vec<(f64, f64)>);

impl Calibration {
    /// Learns from `(stated, observed)` pairs.
    #[must_use]
    pub fn of(mut pairs: Vec<(f64, f64)>) -> Self {
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let size = pairs.len().div_ceil(BINS).max(1);
        Self(
            pairs
                .chunks(size)
                .map(|c| {
                    let share = c.iter().map(|p| p.1).sum::<f64>() / c.len() as f64;
                    (c[c.len() - 1].0, share)
                })
                .collect(),
        )
    }

    #[must_use]
    pub fn read(&self, stated: f64) -> f64 {
        let group = self.0.partition_point(|(top, _)| *top < stated);
        self.0
            .get(group.min(self.0.len().saturating_sub(1)))
            .map_or(stated, |(_, share)| *share)
    }
}

#[cfg(test)]
mod spec {
    use super::Calibration;

    #[test]
    fn a_stated_value_reads_what_was_observed() {
        let pairs = (0..1_000)
            .map(|i| (f64::from(i) / 1_000.0 - 0.2, f64::from(u8::from(i >= 500))))
            .collect();
        let c = Calibration::of(pairs);
        assert_eq!(
            (c.read(-5.0), c.read(0.1), c.read(0.4), c.read(9.0)),
            (0.0, 0.0, 1.0, 1.0)
        );
    }
}
