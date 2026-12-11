//! The chain exists only when the settings ask for it.
use v2_operation_settings::OperationCandidate;

use crate::{LedgerStart, StartError, start};

const T0: u64 = 20_796 * 86_400_000_000;

#[test]
fn the_chain_exists_only_when_both_modes_ask_for_it_and_real_is_refused() {
    let with = |text: &str| OperationCandidate::parse(text).unwrap().accept(1).unwrap();
    let started =
        |text: &str| start(with(text), T0, None, &LedgerStart::fresh()).map(|flow| flow.is_some());
    assert_eq!(started(""), Ok(false));
    assert_eq!(started("direction.mode = measure"), Ok(false));
    assert_eq!(started("execution.mode = shadow"), Ok(false));
    assert_eq!(
        started("direction.mode = measure\nexecution.mode = shadow"),
        Ok(true)
    );
    for text in [
        "execution.mode = real",
        "direction.mode = measure\nexecution.mode = real",
    ] {
        let refused = start(with(text), T0, None, &LedgerStart::fresh())
            .err()
            .unwrap();
        assert_eq!(refused, StartError::RealExecutionDisabled);
        assert_eq!(refused.to_string(), "real execution disabled");
    }
}
