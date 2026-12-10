use super::*;
#[test]
fn actor_progress_is_fixed_and_shared_retirement_domains_have_one_counter() {
    assert!(std::mem::size_of::<TradeFamilyProgress>() <= 256);
    let state = TradeFamilyProgress::default();
    assert_eq!(state.rows.len(), 8);
    assert!(
        state
            .rows
            .iter()
            .all(|row| row.observed == 0 && row.generation == 0)
    );
    eprintln!(
        "trade_family_requested_bytes={}",
        std::mem::size_of::<TradeFamilyProgress>()
    );
}
