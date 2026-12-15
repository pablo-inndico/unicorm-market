//! The active system replayed over stored records: the live conviction,
//! activity, Risk gate and exposure manager instant by instant, paying
//! the taker fee on every change, until the manager itself closes. Each
//! lane decides from the equal family weights (live) or from ridge
//! weights fitted only on earlier days, through its `Policy`.
use std::collections::{BTreeMap, VecDeque};

use v2_direction_host::LogRecord;
use v2_entry_flow::{
    Activity, Conviction, ConvictionReading, Direction, Exposure, MidWindow, RiskGate,
};
use v2_operation_settings::{BarrierSettings, ConvictionSettings, ExposureSettings};

use crate::policy::{Average, Policy, Take};
use crate::position::Tracker;
use crate::ridge::Model;
use crate::rows::{Names, day_of, features};

/// A gap in the records longer than this closes what is open.
pub const GAP_US: u64 = 300_000_000;
/// Taker fee per side, bps, as `execution.taker_fee_bps`.
pub const TAKER_BPS: f64 = 5.0;

/// Midpoints the volatility window needs here. The live window asks for
/// 480 in ten minutes and sees every instant; the stored records come
/// about every 1.3 s and the evidence log every 10 s, so that minimum left
/// the replay without volatility, and so without positions, most of the
/// time. The estimate divides by the span, not by the count.
const MIN_MIDS: usize = 40;

/// The day distribution of a value's size: rank and median.
struct Sizes {
    window_us: u64,
    sample_us: u64,
    min: usize,
    times: VecDeque<(u64, f64)>,
    sorted: Vec<f64>,
}

impl Sizes {
    fn new(keys: &ConvictionSettings) -> Self {
        Self {
            window_us: keys.window_us,
            sample_us: keys.sample_us,
            min: keys.min_samples as usize,
            times: VecDeque::new(),
            sorted: Vec::new(),
        }
    }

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
pub struct Lane {
    pub fitted: bool,
    pub policy: Policy,
    pub take: Take,
    /// Close when the net after the exit is at or below `-k` times the
    /// current volatility, in bps of the held notional.
    pub cut: Option<f64>,
    resting_until: u64,
    average: Average,
    sizes: Sizes,
    exposure: Exposure,
    pub tracker: Tracker,
}

impl Lane {
    #[must_use]
    pub fn new(fitted: bool, policy: Policy, take: Take, cut: Option<f64>) -> Self {
        Self {
            fitted,
            policy,
            take,
            cut,
            resting_until: 0,
            average: Average::default(),
            sizes: Sizes::new(&ConvictionSettings::default()),
            exposure: Exposure::new(keys(), TAKER_BPS),
            tracker: Tracker::default(),
        }
    }

    /// The lane's name for the report.
    #[must_use]
    pub fn name(&self) -> String {
        format!(
            "{} · {}{}{}",
            if self.fitted { "fitted" } else { "equal" },
            self.policy.name(),
            self.take.name(),
            self.cut
                .map_or_else(String::new, |k| format!(" + cut at {k} x volatility"))
        )
    }

    fn step(
        &mut self,
        at: u64,
        mid: f64,
        raw: f64,
        reading: &ConvictionReading,
        span: (u64, u64),
        risk: RiskGate,
    ) {
        if at < self.resting_until {
            return;
        }
        if let Some((_, opened)) = self.tracker.open()
            && at < opened + span.1
        {
            return;
        }
        let own = if self.policy == Policy::Raw && !self.fitted {
            reading.clone()
        } else {
            let value = self.average.push(at, raw, span.0);
            let (rank, typical) = self.sizes.observe(at, value.abs());
            ConvictionReading {
                value,
                rank,
                typical,
                ..reading.clone()
            }
        };
        if let Some(change) = self.exposure.observe(at, mid, &own, risk) {
            self.tracker.take(change);
        }
    }
}

fn keys() -> ExposureSettings {
    ExposureSettings {
        enabled: true,
        ..ExposureSettings::default()
    }
}

/// Replays `records` (in instant order) through `lanes`. `models` holds,
/// for a day, the model trained only on earlier days; fitted lanes stay
/// flat on days without one.
pub fn replay(
    steps: impl IntoIterator<Item = Step>,
    models: &BTreeMap<i64, Model>,
    lanes: &mut [Lane],
    mut zones: Option<crate::zones::Zones>,
) {
    let keys_c = ConvictionSettings::default();
    let exposure = keys();
    let horizon_us = BarrierSettings::default().horizon_secs * 1_000_000;
    let mut conviction = Conviction::new(keys_c);
    let mut mids = MidWindow::new(&BarrierSettings {
        min_samples: MIN_MIDS,
        ..BarrierSettings::default()
    });
    let mut activity = Activity::new(
        horizon_us,
        exposure.fast_us,
        (
            keys_c.sample_us,
            keys_c.window_us,
            keys_c.min_samples as usize,
        ),
    );
    let mut names = Names::default();
    let mut last: Option<(u64, f64)> = None;
    for step in steps {
        let (at, mid) = (step.at_us, step.mid);
        if let Some((then, was)) = last
            && at > then + GAP_US
        {
            for lane in lanes.iter_mut() {
                if lane.tracker.force(then, was, TAKER_BPS, "gap") {
                    lane.exposure = Exposure::new(exposure, TAKER_BPS);
                }
            }
        }
        last = Some((at, mid));
        mids.push(at, mid);
        let act = activity.observe(at, mid, mids.sigma_bps(at), 2.0 * TAKER_BPS);
        let mut readings = step.readings;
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
        let risk = RiskGate {
            role_net: step.risk,
            market_blocked: false,
            no_room: act.is_none_or(|a| a.room < exposure.room_cost_multiple),
        };
        let fitted = models.get(&day_of(at)).map(|model| {
            let row = features(&reading.scores, act.and_then(|a| a.expansion));
            model.predict(&row) - model.intercept
        });
        for lane in lanes.iter_mut() {
            let raw = if lane.fitted {
                let Some(value) = fitted else { continue };
                value
            } else {
                reading.value
            };
            let volatility = act.map(|a| a.fast_bps.filter(|f| *f > 0.0).unwrap_or(a.sigma_bps));
            let ended = lane
                .tracker
                .net_if_closed(mid, TAKER_BPS)
                .and_then(|(net, held)| {
                    if lane.take.reached(net, held, act) {
                        Some("take")
                    } else {
                        let cut = lane.cut.zip(volatility)?;
                        (net / held * 10_000.0 <= -cut.0 * cut.1).then_some("cut")
                    }
                });
            if let Some(how) = ended {
                lane.tracker.force(at, mid, TAKER_BPS, how);
                lane.exposure = Exposure::new(exposure, TAKER_BPS);
                lane.resting_until = at + exposure.cooldown_us;
            }
            let span = lane.policy.span_us(act, horizon_us, 2.0 * TAKER_BPS);
            lane.step(at, mid, raw, &reading, span, risk);
        }
    }
    if let Some((then, was)) = last {
        for lane in lanes.iter_mut() {
            lane.tracker.force(then, was, TAKER_BPS, "end");
        }
    }
}

/// One instant of the replay: its mid, its readings and the risk role.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub at_us: u64,
    pub mid: f64,
    pub readings: Vec<(String, f64)>,
    pub risk: Option<f64>,
}

impl Step {
    /// The step of a stored direction record, if it has a mid.
    #[must_use]
    pub fn of_record(record: &LogRecord) -> Option<Self> {
        let mid = record.reference_price.filter(|m| *m > 0.0)?;
        Some(Self {
            at_us: record.instant_us,
            mid,
            readings: crate::readings::readings(record),
            risk: record.live.risk_net,
        })
    }

    /// The step of one `evidence.log` line (`runtime-service::evidence_log`):
    /// every live reading, the risk role among them.
    #[must_use]
    pub fn of_line(line: &str) -> Option<Self> {
        let mut parts = line.splitn(3, ' ');
        let at_us = parts.next()?.parse().ok()?;
        let mid: f64 = parts.next()?.parse().ok()?;
        let readings: Vec<(String, f64)> = parts
            .next()
            .unwrap_or("")
            .split(';')
            .filter_map(|pair| {
                let (name, value) = pair.split_once('=')?;
                Some((
                    name.to_owned(),
                    value.parse::<f64>().ok().filter(|v| v.is_finite())?,
                ))
            })
            .collect();
        let risk = readings.iter().find(|(n, _)| n == "risk").map(|(_, v)| *v);
        (mid > 0.0).then_some(Self {
            at_us,
            mid,
            readings,
            risk,
        })
    }
}

/// The side's sign.
#[cfg(test)]
mod spec {
    use super::Step;

    #[test]
    fn a_log_line_is_a_step_with_its_risk() {
        let step = Step::of_line("7 100.5 floor=0.5;risk=-1;bad=x").unwrap();
        assert_eq!((step.at_us, step.mid, step.risk), (7, 100.5, Some(-1.0)));
        assert_eq!(step.readings.len(), 2);
        assert!(Step::of_line("7 - a=1").is_none());
    }
}

#[must_use]
pub const fn way(side: Direction) -> f64 {
    match side {
        Direction::Up => 1.0,
        Direction::Down => -1.0,
    }
}
