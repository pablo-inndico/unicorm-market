//! The conviction: every reading of the instant against its own day,
//! combined into one signed number. MEASUREMENT ONLY.
//!
//! Definition: each reading `x_i` of the evidence vector
//! (`direction-host::evidence_vector`, positive leans up) keeps one sample
//! every `conviction.sample_us` over the last `conviction.window_us`. With
//! at least `conviction.min_samples`, its robust z-score is
//! `z_i = clamp((x_i - median_i) / (1.4826 * MAD_i), -3, 3)`
//! (Huber and Ronchetti (2009), "Robust Statistics", 2nd ed., section
//! 5.1: the median absolute deviation scaled to a normal sigma). A
//! reading whose MAD is zero counts as zero. The conviction is
//! `c = (1 / n) * sum_i z_i / 3`, in `[-1, 1]`, over the `n` readings that
//! count, read when `n >= conviction.min_components`.
//! Its **rank** is the share of the day's `|c|` samples at or below `|c|`.
//! Equal weights are a declared baseline, not a fitted model.
//! Hypothesis: a conviction in the top tenth of its day leans the next
//! minutes its way by more than a taker round trip. Validation: the
//! exposure journal on later days; the ridge model of task 4.1.
use std::collections::{HashMap, VecDeque};

use v2_direction_host::Reading;
use v2_operation_settings::ConvictionSettings;
use v2_runtime_core::UnixMicros;

/// The conviction of one instant.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConvictionReading {
    /// Signed mean of the clipped z-scores over 3, in `[-1, 1]`.
    pub value: f64,
    /// Share of the day's `|c|` at or below this one, `None` until known.
    pub rank: Option<f64>,
    /// Each reading that counted with its z-score, largest `|z|` first.
    pub scores: Vec<(&'static str, f64)>,
    /// Median of the day's `|c|`, `None` until known.
    pub typical: Option<f64>,
    /// How much day the sizes cover: now less their oldest sample.
    pub history_us: u64,
}

#[derive(Clone, Debug, Default)]
struct Series {
    samples: VecDeque<(UnixMicros, f64)>,
}

impl Series {
    fn keep(&mut self, at: UnixMicros, value: f64, keys: &ConvictionSettings) {
        let due = self
            .samples
            .back()
            .is_none_or(|(last, _)| at >= last.saturating_add(keys.sample_us));
        if due {
            self.samples.push_back((at, value));
        }
        let horizon = at.saturating_sub(keys.window_us);
        while self.samples.front().is_some_and(|(t, _)| *t < horizon) {
            self.samples.pop_front();
        }
    }

    fn median_mad(&self) -> Option<(f64, f64)> {
        let mut values: Vec<f64> = self.samples.iter().map(|(_, v)| *v).collect();
        let median = median(&mut values)?;
        let mut deviations: Vec<f64> = values.iter().map(|v| (v - median).abs()).collect();
        Some((median, median_of(&mut deviations)?))
    }
}

fn median(values: &mut [f64]) -> Option<f64> {
    median_of(values)
}

fn median_of(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    Some(values[values.len() / 2])
}

/// The day of every reading and of the conviction itself.
#[derive(Clone, Debug)]
pub struct Conviction {
    keys: ConvictionSettings,
    series: HashMap<&'static str, Series>,
    sizes: Series,
    /// Resumed series whose reading has not been seen yet.
    resumed: HashMap<String, Series>,
}

impl Conviction {
    #[must_use]
    pub fn new(keys: ConvictionSettings) -> Self {
        Self {
            keys,
            series: HashMap::new(),
            sizes: Series::default(),
            resumed: HashMap::new(),
        }
    }

    /// The day of each reading and of the sizes, oldest sample first.
    #[must_use]
    pub fn day(&self) -> (Vec<(String, crate::Samples)>, crate::Samples) {
        let samples = |series: &Series| series.samples.iter().copied().collect();
        let mut readings: Vec<(String, crate::Samples)> = self
            .series
            .iter()
            .map(|(name, series)| ((*name).to_owned(), samples(series)))
            .chain(
                self.resumed
                    .iter()
                    .map(|(name, series)| (name.clone(), samples(series))),
            )
            .collect();
        readings.sort_by(|a, b| a.0.cmp(&b.0));
        (readings, samples(&self.sizes))
    }

    /// Resumes the day a previous process kept; each reading takes its
    /// samples the first time it is seen.
    pub fn resume(&mut self, readings: Vec<(String, crate::Samples)>, sizes: crate::Samples) {
        let series = |samples: crate::Samples| Series {
            samples: samples.into_iter().collect(),
        };
        self.resumed = readings
            .into_iter()
            .map(|(name, samples)| (name, series(samples)))
            .collect();
        self.sizes = series(sizes);
    }

    /// Reads `vector` at `at`, then keeps it in each reading's day.
    pub fn observe(&mut self, at: UnixMicros, vector: &[Reading]) -> Option<ConvictionReading> {
        if !self.resumed.is_empty() {
            for (name, _) in vector {
                if let Some(series) = self.resumed.remove(*name) {
                    self.series.entry(name).or_insert(series);
                }
            }
        }
        let min = usize::try_from(self.keys.min_samples).unwrap_or(usize::MAX);
        let mut scores: Vec<(&'static str, f64)> = vector
            .iter()
            .filter_map(|(name, value)| {
                let series = self.series.get(name)?;
                if series.samples.len() < min {
                    return None;
                }
                let (median, mad) = series.median_mad()?;
                let scale = 1.4826 * mad;
                let z = if scale > 0.0 {
                    ((value - median) / scale).clamp(-3.0, 3.0)
                } else {
                    0.0
                };
                Some((*name, z))
            })
            .collect();
        for (name, value) in vector {
            self.series
                .entry(name)
                .or_default()
                .keep(at, *value, &self.keys);
        }
        let enough = u64::try_from(scores.len()).unwrap_or(u64::MAX) >= self.keys.min_components;
        if !enough {
            return None;
        }
        let value = scores.iter().map(|(_, z)| z / 3.0).sum::<f64>() / scores.len() as f64;
        let rank = (self.sizes.samples.len() >= min).then(|| {
            let at_or_below = self
                .sizes
                .samples
                .iter()
                .filter(|(_, size)| *size <= value.abs())
                .count();
            at_or_below as f64 / self.sizes.samples.len() as f64
        });
        let typical = (self.sizes.samples.len() >= min)
            .then(|| self.sizes.median_mad().map(|(median, _)| median))
            .flatten();
        let history_us = self
            .sizes
            .samples
            .front()
            .map_or(0, |(first, _)| at.saturating_sub(*first));
        self.sizes.keep(at, value.abs(), &self.keys);
        scores.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
        Some(ConvictionReading {
            value,
            rank,
            scores,
            typical,
            history_us,
        })
    }
}

#[cfg(test)]
#[path = "conviction_spec.rs"]
mod spec;
