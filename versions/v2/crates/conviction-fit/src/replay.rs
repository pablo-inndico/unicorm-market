//! The active system replayed over stored records: the live conviction,
//! activity, Risk gate and exposure manager instant by instant, paying
//! the taker fee on every change, until the manager itself closes. Each
//! lane decides from the equal family weights (live) or from ridge
//! weights fitted only on earlier days, through its `Policy`.
use std::collections::BTreeMap;

use v2_entry_flow::{
    Activity, Conviction, ConvictionReading, Direction, Exposure, MidWindow, RiskGate,
};
use v2_operation_settings::{BarrierSettings, ConvictionSettings, ExposureSettings};

use crate::policy::{Average, Policy, Take};
use crate::position::Tracker;
use crate::ridge::Model;
use crate::rows::{Names, day_of, features};
use crate::sizes::Sizes;
use crate::step::Step;
use crate::timed::{Due, Timed};
use crate::trend::{Gate, Trend, TrendReading};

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

/// One way of deciding, with its manager and its positions.
pub struct Lane {
    pub fitted: bool,
    pub policy: Policy,
    pub take: Take,
    /// Close when the net after the exit is at or below `-k` times the
    /// current volatility, in bps of the held notional.
    pub cut: Option<f64>,
    /// How the larger trend limits the lane.
    pub gate: Gate,
    /// The plan each position waits for, if any.
    pub timed: Option<Timed>,
    due: Option<Due>,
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
            gate: Gate::None,
            timed: None,
            due: None,
            resting_until: 0,
            average: Average::default(),
            sizes: Sizes::new(&ConvictionSettings::default()),
            exposure: Exposure::new(keys(), TAKER_BPS),
            tracker: Tracker::default(),
        }
    }

    /// The same lane under `gate`.
    #[must_use]
    pub fn gated(mut self, gate: Gate) -> Self {
        self.gate = gate;
        self
    }

    /// The same lane, its positions waiting for `timed`.
    #[must_use]
    pub fn timed(mut self, timed: Timed) -> Self {
        self.timed = Some(timed);
        self
    }

    /// The lane's name for the report.
    #[must_use]
    pub fn name(&self) -> String {
        format!(
            "{} · {}{}{}{}{}",
            if self.fitted { "fitted" } else { "equal" },
            self.policy.name(),
            self.gate.name(),
            self.timed.map_or_else(String::new, Timed::name),
            self.take.name(),
            self.cut
                .map_or_else(String::new, |k| format!(" + cut at {k} x volatility"))
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn step(
        &mut self,
        at: u64,
        mid: f64,
        raw: f64,
        reading: &ConvictionReading,
        span: (u64, u64),
        risk: RiskGate,
        trend: Option<TrendReading>,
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
        let leans = if own.value > 0.0 { 1.0 } else { -1.0 };
        let side = self.tracker.side().map(way);
        if !self.gate.lets(side, leans, trend) {
            return;
        }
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
    mut trend: Option<Trend>,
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
        let lean = trend.as_mut().and_then(|t| t.read(at, mid));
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
                    if let Some((timed, due)) = lane.timed.zip(lane.due) {
                        // No resize while planned: one entry, one exit fee.
                        timed.ends(due, at, net / held * 10_000.0 + 2.0 * TAKER_BPS)
                    } else if lane.gate.ends(lane.tracker.side().map(way), lean) {
                        Some("trend")
                    } else if lane.take.reached(net, held, act) {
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
            if lane.timed.is_none() || lane.tracker.open().is_none() {
                lane.due = None;
                lane.step(at, mid, raw, &reading, span, risk, lean);
                if lane.tracker.open().is_some() {
                    lane.due = lane
                        .timed
                        .zip(act)
                        .map(|(timed, act)| timed.due(at, act.sigma_bps, horizon_us));
                }
            }
        }
    }
    if let Some((then, was)) = last {
        for lane in lanes.iter_mut() {
            lane.tracker.force(then, was, TAKER_BPS, "end");
        }
    }
}

/// The side's sign.
#[must_use]
pub const fn way(side: Direction) -> f64 {
    match side {
        Direction::Up => 1.0,
        Direction::Down => -1.0,
    }
}
