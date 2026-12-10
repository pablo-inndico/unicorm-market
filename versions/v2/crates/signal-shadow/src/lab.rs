//! Composition of the exit lab for the live loop: restore, hand over a
//! decided candidate and describe its state.
use v2_operation_settings::SharedOperationSnapshot;
use v2_risk_contracts::{FeeSchedule, TradeSide};
use v2_signal_shadow::{Algorithm, CandidateRow, CandidateStore, ExitLab, LabEntry, LabFees};

/// Builds the lab and restores what earlier processes learned.
pub fn restored_lab(
    candidates: &CandidateStore,
    settings: &SharedOperationSnapshot,
    fees: &FeeSchedule,
) -> Result<ExitLab, String> {
    let fees = LabFees {
        maker_bps: fees.maker_bps,
        taker_bps: fees.taker_bps,
    };
    let mut lab = ExitLab::new(settings.clone(), fees);
    let restored = candidates.restore_learning(&mut lab);
    let (cells, responses) = restored.map_err(|e| e.to_string())?;
    println!("exit lab restored from {cells} grid cell(s) and {responses} response return(s)");
    Ok(lab)
}

/// Starts following a candidate that has a virtual path.
pub fn follow(lab: &mut ExitLab, candidate_id: i64, row: &CandidateRow) {
    lab.follow(&LabEntry {
        candidate_id,
        algorithm: row.algorithm,
        side: row.side,
        at_us: row.at_us,
        mid: row.mid,
        spread_bps: row.spread_bps,
        target_bps: row.target_bps,
        stop_bps: row.stop_bps,
        sigma_bps: row.sigma_bps,
    });
}

/// One status line: followed paths, grid reliability and response sizes.
pub fn lab_status(lab: &ExitLab) -> String {
    let side = |side: TradeSide, name: &str| {
        let reliability = lab.reliability(side);
        let score = |value: Option<f64>| value.map_or("-".to_owned(), |v| format!("{v:.4}"));
        format!(
            "{name} scored {} brier grid {} prior {} {}",
            reliability.scored(),
            score(reliability.grid_brier()),
            score(reliability.prior_brier()),
            if lab.admitted(side) {
                "admitted"
            } else {
                "not-admitted"
            }
        )
    };
    let response =
        |algorithm: &Algorithm| format!("{} {}", algorithm.name(), lab.curve(*algorithm).count(0));
    let responses: Vec<String> = Algorithm::ALL.iter().map(response).collect();
    format!(
        "[exit-lab] following {} | grid {} ; {} | responses {} | acting policy: static",
        lab.open(),
        side(TradeSide::Long, "long"),
        side(TradeSide::Short, "short"),
        responses.join(" ")
    )
}
