//! Counted public inputs enter the canonical worker before optional observation capture.
use super::{f1, fixture::Fixture, inputs, ownership};
use v2_market_observation::ObservationFamily as F;

pub(super) fn pulse(f: &mut Fixture) {
    let settings = f.kernel.settings.clone();
    f.kernel
        .accept(&f.pipeline, inputs::delta(crate::now_us(), 102));
    for kind in [0, 1] {
        f.kernel.accept_futures(
            &f.pipeline,
            super::super::drive::market_input(kind, &settings, crate::now_us(), 1),
        );
    }
    f.kernel.accept(
        &f.pipeline,
        inputs::open_interest(&settings, crate::now_us(), 1),
    );
    f.kernel.accept_futures(
        &f.pipeline,
        super::super::drive::market_input(2, &settings, crate::now_us(), 0),
    );
    let now = crate::now_us();
    let end = now - 10_000;
    ownership::until("bound F1 output", || f.f1.emit(now, end, 1.0));
    f1::admit(
        &f.kernel,
        &f.pipeline,
        v2_market_data_binance::positioning::TopTraderAccountCustodyError::Unavailable,
        || f.f2.emit_period(now, end, 1.0),
    );
    f1::admit(
        &f.kernel,
        &f.pipeline,
        v2_market_data_binance::positioning::TopTraderPositionCustodyError::Unavailable,
        || f.f3.emit_period(now, end, 1.0),
    );
    f.reference.emit(now);
    assert!(f.rpi.emit(now));
    assert!(f.rpi.emit(now + 1));
    ownership::until("public typed owner facts consumed before history", || {
        let Some(s) = f.pipeline.snapshot() else {
            return false;
        };
        let public = [
            F::ExecutedTrade,
            F::ReferencePrice,
            F::ForcedLiquidation,
            F::CurrentOpenInterest,
            F::FundingPolicy,
            F::ProviderBasis,
        ]
        .iter()
        .all(|family| {
            s.families
                .iter()
                .any(|v| v.family == *family && v.observed == 1)
        });
        public
            && s.global_account.is_some_and(|v| v.reported_receipts == 1)
            && s.top_account
                .as_ref()
                .is_some_and(|v| v.raw.reported_receipts == 1)
            && s.top_position
                .as_ref()
                .is_some_and(|v| v.raw.reported_receipts == 1)
    });
    assert_eq!(
        f.kernel.state.lock().unwrap().runtime.canonical_revision(),
        8
    );
}
