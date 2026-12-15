//! The day of a lane's own conviction sizes.
use std::collections::VecDeque;

use v2_operation_settings::ConvictionSettings;

/// The day distribution of a value's size: rank and median.
pub struct Sizes {
    window_us: u64,
    sample_us: u64,
    min: usize,
    times: VecDeque<(u64, f64)>,
    sorted: Vec<f64>,
}

impl Sizes {
    /// An empty day.
    #[must_use]
    pub fn new(keys: &ConvictionSettings) -> Self {
        Self {
            window_us: keys.window_us,
            sample_us: keys.sample_us,
            min: keys.min_samples as usize,
            times: VecDeque::new(),
            sorted: Vec::new(),
        }
    }

    /// Keeps `size` and returns its rank and the median, once known.
    pub fn observe(&mut self, at: u64, size: f64) -> (Option<f64>, Option<f64>) {
        if self
            .times
            .back()
            .is_none_or(|(t, _)| at >= t + self.sample_us)
        {
            self.times.push_back((at, size));
            let i = self.sorted.partition_point(|x| *x < size);
            self.sorted.insert(i, size);
        }
        while let Some(&(t, old)) = self.times.front()
            && t + self.window_us < at
        {
            self.times.pop_front();
            let i = self.sorted.partition_point(|x| *x < old);
            self.sorted.remove(i.min(self.sorted.len() - 1));
        }
        if self.sorted.len() < self.min {
            return (None, None);
        }
        let below = self.sorted.partition_point(|x| *x <= size);
        let rank = below as f64 / self.sorted.len() as f64;
        (Some(rank), Some(self.sorted[self.sorted.len() / 2]))
    }
}
