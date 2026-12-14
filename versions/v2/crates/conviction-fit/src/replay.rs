//! The active system replayed over stored records: the live conviction,
//! activity, Risk gate and exposure manager instant by instant, paying
//! the taker fee on every change, until the manager itself closes.
//! Run twice on the same instants: with the live equal family weights,
//! and with ridge weights fitted only on the days before each day.
use std::collections::{BTreeMap, VecDeque};

use v2_direction_host::LogRecord;
use v2_entry_flow::{Activity, Conviction, ConvictionReading, Exposure, MidWindow, RiskGate};
use v2_operation_settings::{BarrierSettings, ConvictionSettings, ExposureSettings};

use crate::position::Tracker;
use crate::ridge::Model;
use crate::rows::{Names, day_of, features};

/// A gap in the records longer than this closes what is open.
pub const GAP_US: u64 = 300_000_000;
/// Taker fee per side, bps, as `execution.taker_fee_bps`.
pub const TAKER_BPS: f64 = 5.0;

/// The day distribution of a fitted prediction's size: rank and median.
struct Sizes {
    window_us: u64,
    sample_us: u64,
    min: usize,
    times: VecDeque<(u64, f64)>,
    sorted: Vec<f64>,
}

impl Sizes {
    fn observe(&mut self, at: u64, size: f64) -> (Option<f64>, Option<f64>) {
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

/// One way of deciding, with its manager and its positions.
struct Lane {
    exposure: Exposure,
    tracker: Tracker,
}

impl Lane {
    fn new(keys: ExposureSettings) -> Self {
        Self {
            exposure: Exposure::new(keys, TAKER_BPS),
            tracker: Tracker::default(),
        }
    }
}

/// The positions of the equal-weight and the fitted lanes.
pub struct Outcome {
    pub equal: Tracker,
    pub fitted: Tracker,
}

/// Replays `records` (in instant order). `models` holds, for a day, the
/// model trained only on earlier days; days without one leave the fitted
/// lane flat.
#[must_use]
pub fn replay(records: &[LogRecord], models: &BTreeMap<i64, Model>) -> Outcome {
    let keys = ConvictionSettings::default();
    let exposure = ExposureSettings {
        enabled: true,
        ..ExposureSettings::default()
    };
    let mut conviction = Conviction::new(keys);
    let mut mids = MidWindow::new(&BarrierSettings::default());
    let mut activity = Activity::new(
        BarrierSettings::default().horizon_secs * 1_000_000,
        exposure.fast_us,
        (keys.sample_us, keys.window_us, keys.min_samples as usize),
    );
    let mut sizes = Sizes {
        window_us: keys.window_us,
        sample_us: keys.sample_us,
        min: keys.min_samples as usize,
        times: VecDeque::new(),
        sorted: Vec::new(),
    };
    let mut names = Names::default();
    let (mut equal, mut fitted) = (Lane::new(exposure), Lane::new(exposure));
    let mut last: Option<(u64, f64)> = None;
    for record in records {
        let at = record.instant_us;
        let Some(mid) = record.reference_price.filter(|m| *m > 0.0) else {
            continue;
        };
        if let Some((then, was)) = last
            && at > then + GAP_US
        {
            for lane in [&mut equal, &mut fitted] {
                if lane.tracker.force(then, was, TAKER_BPS, "gap") {
                    lane.exposure = Exposure::new(exposure, TAKER_BPS);
                }
            }
        }
        last = Some((at, mid));
        mids.push(at, mid);
        let act = activity.observe(at, mid, mids.sigma_bps(at), 2.0 * TAKER_BPS);
        let vector: Vec<(&'static str, f64)> = crate::readings::readings(record)
            .into_iter()
            .map(|(name, value)| (names.get(&name), value))
            .collect();
        let Some(reading) = conviction.observe(at, &vector) else {
            continue;
        };
        let risk = RiskGate {
            role_net: record.live.risk_net,
            market_blocked: false,
            no_room: act.is_none_or(|a| a.room < exposure.room_cost_multiple),
        };
        if let Some(change) = equal.exposure.observe(at, mid, &reading, risk) {
            equal.tracker.take(change);
        }
        let Some(model) = models.get(&day_of(at)) else {
            continue;
        };
        let row = features(&reading.scores, act.and_then(|a| a.expansion));
        let predicted = model.predict(&row) - model.intercept;
        let (rank, typical) = sizes.observe(at, predicted.abs());
        let own = ConvictionReading {
            value: predicted,
            rank,
            typical,
            ..reading
        };
        if let Some(change) = fitted.exposure.observe(at, mid, &own, risk) {
            fitted.tracker.take(change);
        }
    }
    if let Some((then, was)) = last {
        equal.tracker.force(then, was, TAKER_BPS, "end");
        fitted.tracker.force(then, was, TAKER_BPS, "end");
    }
    Outcome {
        equal: equal.tracker,
        fitted: fitted.tracker,
    }
}
