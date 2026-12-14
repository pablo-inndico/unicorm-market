//! The readings of a stored direction record, named as the live evidence
//! vector names them (`direction-host::evidence_vector`). The records
//! carry no level map, pulled depth, range or stretch: `floor` and
//! `ceiling` here are the zone map's, `strength / (1 + distance / 10)`,
//! the live fallback for the usual move.
use v2_direction_host::LogRecord;

/// Every finite reading of `record`.
#[must_use]
pub fn readings(record: &LogRecord) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = record
        .pieces
        .iter()
        .map(|piece| (piece.piece.clone(), piece.signed_strength))
        .collect();
    let live = &record.live;
    let named = [
        ("thesis", live.thesis_net),
        ("context_0", live.context_nets[0]),
        ("context_1", live.context_nets[1]),
        ("context_2", live.context_nets[2]),
        ("risk", live.risk_net),
        ("timing", live.timing_net),
        ("basis", live.basis_bps),
        ("liquidations", live.liquidation_imbalance.map(|x| -x)),
        (
            "floor",
            record
                .floor
                .map(|z| z.strength / (1.0 + z.distance_bps / 10.0)),
        ),
        (
            "ceiling",
            record
                .ceiling
                .map(|z| -z.strength / (1.0 + z.distance_bps / 10.0)),
        ),
        (
            "push",
            record
                .pressure
                .and_then(|p| Some(-(p.from as f64) * p.refill_ratio?.clamp(-1.0, 2.0))),
        ),
    ];
    out.extend(
        named
            .into_iter()
            .filter_map(|(name, value)| Some((name.to_owned(), value?))),
    );
    out.retain(|(_, value)| value.is_finite());
    out
}
