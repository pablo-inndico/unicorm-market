//! Console lines of the live loop.
use v2_risk_contracts::TradeSide;
use v2_signal_shadow::{Algorithm, Calibration, CandidateRow};

/// Running totals of one process.
pub struct Counts {
    pub proposed: u64,
    pub resolved_paths: u64,
    pub opened: u64,
    pub open_paths: usize,
    pub trade_events: u64,
}

pub fn describe(id: i64, row: &CandidateRow) -> String {
    let number = |value: Option<f64>| value.map_or("-".to_owned(), |v| format!("{v:.3}"));
    format!(
        "#{id} {} {:?} {} ctx {} [{}] mid {:.1} tp {:.1} sl {:.1} qty {} n {} pT {} pS {} pO {} eu {} +/- {} bps {}",
        row.algorithm.name(),
        row.side,
        row.decision,
        row.context_bucket,
        row.signal_detail,
        row.mid,
        row.target_bps,
        row.stop_bps,
        number(row.quantity),
        row.samples.unwrap_or(0),
        number(row.p_target),
        number(row.p_stop),
        number(row.p_timeout),
        number(row.expected_bps),
        number(row.uncertainty_bps),
        row.blocked_by.as_deref().unwrap_or("")
    )
}

/// One status line: book, warm-up state, totals, slots and sample sizes.
pub fn status(
    book: &str,
    state: &str,
    counts: &Counts,
    (real, measured): (bool, bool),
    calibration: &Calibration,
) -> String {
    let sample = |algorithm: &Algorithm| {
        let count = |side| calibration.count(*algorithm, side);
        let (long, short) = (count(TradeSide::Long), count(TradeSide::Short));
        format!("{} L{long}/S{short}", algorithm.name())
    };
    let samples: Vec<String> = Algorithm::ALL.iter().map(sample).collect();
    let position = match (real, measured) {
        (true, true) => "real+measured",
        (true, false) => "real",
        (false, true) => "measured",
        (false, false) => "flat",
    };
    format!(
        "[status] book {book} {state} candidates {} resolved {} open-paths {} trades {} \
         position {position} trade-events {} | samples {}",
        counts.proposed,
        counts.resolved_paths,
        counts.open_paths,
        counts.opened,
        counts.trade_events,
        samples.join(" ")
    )
}
