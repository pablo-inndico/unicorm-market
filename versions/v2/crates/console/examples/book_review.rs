//! Finite renderer-only usability preview. Synthetic data, no runtime or network.
#[cfg(feature = "roadmap-6-analysis")]
#[path = "../src/book_policy_view.rs"]
mod book_policy_view;
#[cfg(feature = "roadmap-6-analysis")]
#[path = "../src/book_view.rs"]
mod book_view;
#[cfg(feature = "roadmap-6-analysis")]
fn main() {
    use ratatui::{backend::TestBackend, Terminal};
    use v2_analysis_contracts::operator_book::*;
    let mut v = BookView::empty("ADVISORY", "SYNTHETIC PREVIEW / not a forecast");
    v.pair = "BTCUSDT".into();
    v.applied_revision = Some(44);
    v.applied_fingerprint = Some(12345);
    v.applied = Some(v.staged.clone());
    v.bands.push(BookBandRow {
        lower_bps: 0.,
        upper_bps: 5.,
        bid_quote: Some(19990.),
        ask_quote: Some(10005.),
        bid_cumulative_quote: Some(19990.),
        ask_cumulative_quote: Some(10005.),
        imbalance: Some(0.33),
        bid_top_price: Some(9995.),
        ask_top_price: Some(10005.),
        bid_top_share: Some(1.),
        ask_top_share: Some(1.),
        bid_gap_bps: None,
        ask_gap_bps: None,
        bid_recovery: None,
        ask_recovery: None,
        bid_addition_quote: Some(8.),
        ask_addition_quote: Some(9.),
        bid_reduction_quote: Some(3.),
        ask_reduction_quote: Some(4.),
        bid_recovery_state: "NO_EPISODE".into(),
        ask_recovery_state: "Warming".into(),
        bid_structure_reason: "top READY; gap NoInteriorPair".into(),
        ask_structure_reason: "top READY; gap UnsupportedRegion".into(),
        bid_reason: "READY".into(),
        ask_reason: "UnsupportedRegion".into(),
    });
    v.anchors.push(BookAnchorRow {
        side: "Bid".into(),
        price: 9995.,
        occupancy: Some(1.),
        coverage_bps: 10000,
        run_us: 120000000,
        ready: true,
        reason: "READY".into(),
    });
    for width in [80, 160] {
        for page in 0..6 {
            println!("PREVIEW width={width} page={page} SYNTHETIC");
            let mut terminal = Terminal::new(TestBackend::new(width, 24)).unwrap();
            terminal
                .draw(|f| book_view::draw(f, f.area(), &Ok(v.clone()), page == 5, page))
                .unwrap();
            for y in 0..24 {
                let line = (0..width)
                    .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                    .collect::<String>();
                println!("{}", line.trim_end());
            }
        }
    }
}
#[cfg(not(feature = "roadmap-6-analysis"))]
fn main() {
    eprintln!("Use --features roadmap-6-analysis");
}
