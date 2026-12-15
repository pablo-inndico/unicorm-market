//! The rows of the fit: the live conviction and activity replayed over
//! stored records in exchange-time order, one row every `ROW_US`.
use std::collections::HashMap;

use v2_direction_host::LogRecord;
use v2_entry_flow::{Activity, Conviction, MidWindow};
use v2_operation_settings::{BarrierSettings, ConvictionSettings, ExposureSettings};

use crate::{FAMILIES, HORIZON_US, ROUND_TRIP_BPS, ROW_US};

/// One row: its instant, its Madrid day, the features, the equal-weight
/// conviction of the same instant and the target.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub at_us: u64,
    pub day: i64,
    pub features: Vec<f64>,
    pub equal: f64,
    pub target: f64,
}

/// Names live as long as the program: the conviction keys on `&'static str`.
#[derive(Default)]
pub struct Names(HashMap<String, &'static str>);

impl Names {
    /// The program-long name of `name`.
    pub fn get(&mut self, name: &str) -> &'static str {
        if let Some(found) = self.0.get(name) {
            return found;
        }
        let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
        self.0.insert(name.to_owned(), leaked);
        leaked
    }
}

/// The Madrid day of `at_us` (UTC+1 in winter), days since 1970-01-01.
#[must_use]
pub fn day_of(at_us: u64) -> i64 {
    ((at_us / 1_000_000 + 3_600) / 86_400) as i64
}

/// The features of one scored instant: family means, then each times `e`.
pub fn features(scores: &[(&'static str, f64)], expansion: Option<f64>) -> Vec<f64> {
    let mut sums = [0.0; FAMILIES.len()];
    let mut counts = [0.0; FAMILIES.len()];
    for (name, z) in scores {
        if let Some(i) = FAMILIES.iter().position(|f| *f == crate::fit_family(name)) {
            sums[i] += z;
            counts[i] += 1.0;
        }
    }
    let means: Vec<f64> = sums
        .iter()
        .zip(counts)
        .map(|(s, n)| if n > 0.0 { s / n } else { 0.0 })
        .collect();
    let e = expansion.map_or(0.0, |x| (x - 1.0).clamp(-1.0, 1.0));
    means
        .iter()
        .copied()
        .chain(means.iter().map(|m| m * e))
        .collect()
}

/// The rows of `records`, sorted by instant, without duplicates.
#[must_use]
pub fn rows(records: &[LogRecord], mut zones: Option<&mut crate::zones::Zones>) -> Vec<Row> {
    let keys = ConvictionSettings::default();
    let mut conviction = Conviction::new(keys);
    let mut mids = MidWindow::new(&BarrierSettings::default());
    let exposure = ExposureSettings::default();
    let mut activity = Activity::new(
        BarrierSettings::default().horizon_secs * 1_000_000,
        exposure.fast_us,
        (keys.sample_us, keys.window_us, keys.min_samples as usize),
    );
    let mut names = Names::default();
    let mut pending: Vec<(u64, f64, Vec<f64>, f64)> = Vec::new();
    let mut next_us = 0;
    let mut prices: Vec<(u64, f64)> = Vec::new();
    for record in records {
        let at = record.instant_us;
        let Some(mid) = record.reference_price.filter(|m| *m > 0.0) else {
            continue;
        };
        prices.push((at, mid));
        mids.push(at, mid);
        let read = activity.observe(at, mid, mids.sigma_bps(at), ROUND_TRIP_BPS);
        let mut readings = crate::readings::readings(record);
        if let Some(zones) = zones.as_mut() {
            zones.advance(at);
            readings.extend(zones.readings(mid));
        }
        let vector: Vec<(&'static str, f64)> = readings
            .into_iter()
            .map(|(name, value)| (names.get(&name), value))
            .collect();
        let Some(reading) = conviction.observe(at, &vector) else {
            continue;
        };
        if at >= next_us {
            next_us = at + ROW_US;
            let expansion = read.and_then(|r| r.expansion);
            pending.push((at, mid, features(&reading.scores, expansion), reading.value));
        }
    }
    pending
        .into_iter()
        .filter_map(|(at, mid, features, equal)| {
            let i = prices.partition_point(|(t, _)| *t < at + HORIZON_US);
            let (t, later) = *prices.get(i)?;
            (t <= at + HORIZON_US + 30_000_000).then(|| Row {
                at_us: at,
                day: day_of(at),
                features,
                equal,
                target: 10_000.0 * (later / mid).ln(),
            })
        })
        .collect()
}

#[cfg(test)]
mod spec {
    use super::{day_of, features};

    #[test]
    fn families_average_and_cross_with_the_expansion() {
        let row = features(
            &[("floor", 2.0), ("ceiling", 1.0), ("ofi", -1.0)],
            Some(1.5),
        );
        assert_eq!(row.len(), 18);
        assert_eq!((row[0], row[1]), (1.5, -1.0));
        assert_eq!((row[9], row[10]), (0.75, -0.5));
        // 2026-12-14 23:30 UTC is 2026-12-15 in Madrid.
        assert_eq!(
            day_of(1_797_291_000_000_000) - day_of(1_797_280_000_000_000),
            1
        );
    }
}
