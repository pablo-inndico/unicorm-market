#![cfg(test)]
use crate::{Algorithm, SignalBoard};
use v2_entry_signals::{BestQuote, Direction};
use v2_operation_settings::OperationCandidate;
use v2_risk_contracts::TradeSide;

const S: u64 = 1_000_000;

fn quote(bid_q: f64, ask_q: f64) -> BestQuote {
    BestQuote {
        bid_price: 50_000.0,
        bid_quantity: bid_q,
        ask_price: 50_000.1,
        ask_quantity: ask_q,
    }
}

fn of(board: &mut SignalBoard, now: u64, algorithm: Algorithm) -> Vec<TradeSide> {
    let proposals = board.poll(now);
    let matching = proposals.iter().filter(|p| p.algorithm == algorithm);
    matching.map(|p| p.side).collect()
}

#[test]
fn baseline_alternates_sides_once_a_minute() {
    let mut board = SignalBoard::new(0, OperationCandidate::default().accept(1).unwrap());
    assert_eq!(of(&mut board, 59 * S, Algorithm::Baseline), vec![]);
    assert_eq!(
        of(&mut board, 60 * S, Algorithm::Baseline),
        vec![TradeSide::Long]
    );
    assert_eq!(of(&mut board, 61 * S, Algorithm::Baseline), vec![]);
    assert_eq!(
        of(&mut board, 120 * S, Algorithm::Baseline),
        vec![TradeSide::Short]
    );
}

#[test]
fn a_sweep_proposes_its_direction_once_per_spacing() {
    let mut board = SignalBoard::new(0, OperationCandidate::default().accept(1).unwrap());
    for (step, price) in [50_000.0, 50_004.0, 50_008.0].into_iter().enumerate() {
        board.on_trade(
            S + step as u64,
            Direction::Down,
            50_010.0 - (price - 50_000.0),
            1.0,
        );
    }
    assert_eq!(
        of(&mut board, S + 10, Algorithm::Sweep),
        vec![TradeSide::Short]
    );
    assert_eq!(
        of(&mut board, S + 20, Algorithm::Sweep),
        vec![],
        "inside the spacing"
    );
    for (step, price) in [50_000.0, 49_996.0, 49_990.0].into_iter().enumerate() {
        board.on_trade(32 * S + step as u64, Direction::Down, price, 1.0);
    }
    assert_eq!(
        of(&mut board, 32 * S + 10, Algorithm::Sweep),
        vec![TradeSide::Short]
    );
}

#[test]
fn an_exhausted_ask_proposes_a_long_and_a_reset_forgets_it() {
    let mut board = SignalBoard::new(0, OperationCandidate::default().accept(1).unwrap());
    board.on_quote(S, quote(10.0, 20.0));
    board.on_quote(S + 1, quote(10.0, 1.0));
    let proposals = board.poll(S + 2);
    let depletion = proposals
        .iter()
        .find(|p| p.algorithm == Algorithm::QueueDepletion)
        .unwrap();
    assert_eq!(depletion.side, TradeSide::Long);
    assert!((depletion.value - 0.95).abs() < 1e-12, "ask depletion");
    board.reset();
    assert_eq!(of(&mut board, 40 * S, Algorithm::QueueDepletion), vec![]);
}

#[test]
fn only_the_baseline_is_not_tradable() {
    let tradable: Vec<bool> = Algorithm::ALL.iter().map(|a| a.tradable()).collect();
    assert_eq!(tradable, vec![true, true, true, false]);
    for algorithm in Algorithm::ALL {
        assert_eq!(Algorithm::parse(algorithm.name()), Some(algorithm));
    }
}
