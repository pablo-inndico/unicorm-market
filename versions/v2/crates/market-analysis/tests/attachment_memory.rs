use v2_market_analysis::BookAnalyzer;
use v2_runtime_core::{SettingsCandidate, SettingsPort};
#[test]
fn retained_settings_capacity_is_charged_and_not_reduced_to_a_private_config() {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.book_analysis.enabled = true;
    c.book_analysis.band_edges_bps.reserve_exact(8192);
    let s = SettingsPort::new().apply(c).unwrap();
    let owner = BookAnalyzer::new(s.clone());
    assert!(
        owner.requested_owned_bytes().unwrap() >= s.requested_allocation_bytes().unwrap() + 8192
    );
}
