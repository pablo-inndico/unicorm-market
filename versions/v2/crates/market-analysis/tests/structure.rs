mod common;
use common::*;
use v2_analysis_contracts::*;
use v2_market_analysis::*;

#[test]
fn reports_actual_concentration_and_exact_empty_ticks() {
    let s = settings();
    let i = input(
        s.clone(),
        &[(9998., 4.), (9996., 1.), (9900., 1.)],
        &[(10002., 1.), (10100., 1.)],
        1000,
    );
    let p = BookProfile::new(s.clone())
        .calculate(&i.admit(&s, 1000).unwrap())
        .unwrap();
    let r = BookStructure::new(s).calculate(&p).unwrap();
    let c = r.bids[0].largest_level.value().unwrap();
    assert_eq!(c.price, 9998.);
    close(c.share, 39992. / 49988.);
    let g = r.bids[0].interior_gap.value().unwrap();
    close(g.spacing_bps, 2.);
    // Fixture grid is decimal atoms, not an invented tick of one price unit.
    assert_eq!(g.empty_ticks, 199_999_999);
    assert_eq!(
        r.asks[0].interior_gap,
        Reading::Unavailable(BookReason::NoInteriorPair)
    );
}

#[test]
fn missing_outer_support_cannot_become_a_gap_or_a_wall() {
    let s = settings();
    let i = input(s.clone(), &[(9995., 1.)], &[(10005., 1.)], 1000);
    let p = BookProfile::new(s.clone())
        .calculate(&i.admit(&s, 1000).unwrap())
        .unwrap();
    let r = BookStructure::new(s).calculate(&p).unwrap();
    assert_eq!(
        r.bids[1].largest_level,
        Reading::Unavailable(BookReason::UnsupportedRegion)
    );
    assert_eq!(
        r.bids[1].interior_gap,
        Reading::Unavailable(BookReason::UnsupportedRegion)
    );
}

#[test]
fn equal_quote_maxima_choose_the_nearer_price_and_use_the_real_grid() {
    let mut candidate = v2_runtime_core::SettingsCandidate::minimal("BTCUSDT");
    candidate.book_analysis.enabled = true;
    candidate.book_analysis.band_edges_bps = vec![9000.];
    let s = v2_runtime_core::SettingsPort::new()
        .apply(candidate)
        .unwrap();
    let i = input(
        s.clone(),
        &[(200., 1.), (100., 2.)],
        &[(1800., 1.), (1900., 1.)],
        1000,
    );
    let p = BookProfile::new(s.clone())
        .calculate(&i.admit(&s, 1000).unwrap())
        .unwrap();
    let r = BookStructure::new(s).calculate(&p).unwrap();
    let top = r.bids[0].largest_level.value().unwrap();
    assert_eq!(top.price, 200.);
    close(top.share, 0.5);
}
