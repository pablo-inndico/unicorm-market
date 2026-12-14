//! Every reading of one instant as a signed number: positive leans up,
//! negative leans down. MEASUREMENT ONLY: raw values; each is
//! standardised against its own day by the consumer
//! (`entry-flow::conviction`).
//!
//! Definition, with the declared sign of each reading:
//! - each voting piece (`Evidence`): its signed strength at the instant,
//!   positive for up, as the piece itself declares it;
//! - `thesis`, `context_0..2`, `risk`, `timing`: the role nets of the
//!   agreement, positive for up;
//! - `basis`: spot minus perpetual, bps, `+` (spot leads; Hasbrouck
//!   (1995), "One security, many markets", Journal of Finance 50(4));
//! - `liquidations`: `-(buy - sell) / (buy + sell)` of the liquidated
//!   notional (forced sellers exhaust a fall);
//! - `range`: `-(position - 0.5)`, mean reversion inside the range;
//! - `stretch`: `-stretch`, exhaustion of the last risk window;
//! - `floor`: strength of the nearest significant floor over
//!   `1 + distance / usual move`, `+`; `ceiling`: the same, `-`;
//! - `floor_pulled`: `-pulled share` of the floor; `ceiling_pulled`:
//!   `+pulled share` of the ceiling (a level that flees does not defend);
//! - `push`: `-from * clamp(refill, -1, 2)` of the push on the band the
//!   price visits: an absorbed push turns, a band that gives lets it run.
//!
//! Hypothesis: each sign as declared; none is fitted. Validation: the
//! exposure journal, and the ridge model of task 4.1 on later days.
use crate::Measurement;

/// One named, signed reading.
pub type Reading = (&'static str, f64);

/// The readings of `measurement`, finite only.
#[must_use]
pub fn evidence_vector(measurement: &Measurement) -> Vec<Reading> {
    let now = measurement.instant_us();
    let mut out: Vec<Reading> = measurement
        .evidence()
        .iter()
        .map(|read| (read.piece(), read.signed_strength_at(now)))
        .collect();
    let agreement = measurement.agreement();
    let nets = agreement.context_nets();
    let named = [
        ("thesis", agreement.thesis_net()),
        ("context_0", nets[0]),
        ("context_1", nets[1]),
        ("context_2", nets[2]),
        ("risk", agreement.risk_net()),
        ("timing", agreement.timing_net()),
    ];
    out.extend(
        named
            .into_iter()
            .filter_map(|(name, net)| Some((name, net?))),
    );
    let picture = measurement.picture();
    let usual = picture.usual_move_bps.filter(|u| *u > 0.0).unwrap_or(10.0);
    let near = |level: crate::Level| level.strength / (1.0 + level.distance_bps / usual);
    let derived = [
        ("basis", picture.basis_bps),
        ("liquidations", picture.liquidation_imbalance.map(|x| -x)),
        ("range", picture.range_position.map(|x| -(x - 0.5))),
        ("stretch", picture.stretch.map(|x| -x)),
        ("floor", picture.levels.floor.map(near)),
        ("ceiling", picture.levels.ceiling.map(|l| -near(l))),
        (
            "floor_pulled",
            picture.levels.floor.map(|l| -l.pulled_share),
        ),
        (
            "ceiling_pulled",
            picture.levels.ceiling.map(|l| l.pulled_share),
        ),
        (
            "push",
            measurement.pressure().and_then(|push| {
                let refill = push.refill_ratio?.clamp(-1.0, 2.0);
                Some(-(push.from as f64) * refill)
            }),
        ),
    ];
    out.extend(
        derived
            .into_iter()
            .filter_map(|(name, value)| Some((name, value?))),
    );
    out.retain(|(_, value)| value.is_finite());
    out
}

#[cfg(test)]
#[path = "evidence_vector_spec.rs"]
mod spec;
