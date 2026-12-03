mod common;
use common::*;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;

#[test]
fn exact_edges_prefixes_empty_and_unsupported_bands() {
    let s = settings();
    let i = input(
        s.clone(),
        &[(9995., 2.), (9990., 3.), (9900., 1.)],
        &[(10005., 2.), (10100., 1.)],
        1000,
    );
    let calculator = BookProfile::new(s.clone());
    assert!(Arc::ptr_eq(calculator.settings(), &s));
    let p = calculator.calculate(&i.admit(&s, 1000).unwrap()).unwrap();
    close(p.bids[0].depth.value().unwrap(), 19990.);
    close(p.bids[1].depth.value().unwrap(), 29970.);
    close(p.bids[1].cumulative_depth.value().unwrap(), 49960.);
    close(p.asks[1].depth.value().unwrap(), 0.);
    let shallow = input(s.clone(), &[(9995., 2.)], &[(10005., 2.)], 1001);
    let p = calculator
        .calculate(&shallow.admit(&s, 1001).unwrap())
        .unwrap();
    assert_eq!(
        p.bids[1].depth,
        Reading::Unavailable(BookReason::UnsupportedRegion)
    );
    close(p.bids[0].depth.value().unwrap(), 19990.);
}

#[test]
fn visual_depth_does_not_change_analysis_or_mutate_source() {
    let s = settings();
    let mut i = input(
        s.clone(),
        &[(9995., 2.), (9900., 1.)],
        &[(10005., 2.), (10100., 1.)],
        1000,
    );
    let before = i.market.clone();
    let c = BookProfile::new(s.clone());
    let a = c.calculate(&i.admit(&s, 1000).unwrap()).unwrap();
    Arc::make_mut(&mut i.market).depth = v2_runtime_core::BookDepth::L20;
    let b = c.calculate(&i.admit(&s, 1000).unwrap()).unwrap();
    assert_eq!(a, b);
    assert_eq!(before.depth, v2_runtime_core::BookDepth::L5);
}

#[test]
fn real_l1000_input_contributes_beyond_the_visible_first_five_levels() {
    let s = settings();
    let bids = (1..=1000)
        .map(|n| (10000. - f64::from(n), 1.))
        .collect::<Vec<_>>();
    let asks = (1..=1000)
        .map(|n| (10000. + f64::from(n), 1.))
        .collect::<Vec<_>>();
    let i = input(s.clone(), &bids, &asks, 1000);
    assert_eq!(i.market.exact_bids.len(), 1000);
    assert_eq!(i.market.selected_view().bids.len(), 5);
    let r = BookProfile::new(s.clone())
        .calculate(&i.admit(&s, 1000).unwrap())
        .unwrap();
    close(r.bids[2].cumulative_depth.value().unwrap(), 994950.);
}
