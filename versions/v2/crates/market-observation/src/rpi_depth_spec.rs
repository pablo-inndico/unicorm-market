use std::sync::Arc;

use v2_runtime_core::{ExactBookLevel, InstrumentGrid};

use crate::{
    IdentityProvenance, MarketFamily, PairIdentity, RpiDepthApplyOutcome, RpiDepthBook,
    RpiDepthDelta, RpiDepthLossCause, RpiDepthObservation, RpiDepthSnapshot, SourceIdentity,
    SourceRoute, VenueId,
};

fn source(generation: u64) -> SourceIdentity {
    SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").expect("pair"),
        SourceRoute::RpiDepth,
        IdentityProvenance::PayloadVerified,
        generation,
        1,
        2,
    )
}

fn grid() -> InstrumentGrid {
    InstrumentGrid::from_increments("0.10", "0.001").expect("grid")
}

fn level(price: &str, quantity: &str) -> ExactBookLevel {
    grid().parse_exact_level(price, quantity).expect("level")
}

fn snapshot(generation: u64, last_update_id: u64) -> RpiDepthObservation {
    RpiDepthObservation::Snapshot(RpiDepthSnapshot {
        identity: source(generation),
        last_update_id,
        event_time_us: 1_000,
        transaction_time_us: 990,
        transport_receive_time_us: 1_010,
        admission_time_us: 1_020,
        apply_ordinal: 0,
        grid: grid(),
        grid_provenance: None,
        bids: vec![level("100.00", "1.000")],
        asks: vec![level("100.10", "2.000")],
        provider_hides_crossed_levels: true,
    })
}

#[allow(clippy::too_many_arguments)]
fn delta(
    generation: u64,
    ordinal: u64,
    first: u64,
    final_id: u64,
    previous: u64,
    bids: Vec<ExactBookLevel>,
    asks: Vec<ExactBookLevel>,
) -> RpiDepthObservation {
    RpiDepthObservation::Delta(RpiDepthDelta {
        identity: source(generation),
        event_time_us: 1_100 + ordinal,
        transaction_time_us: 1_090 + ordinal,
        first_update_id: first,
        final_update_id: final_id,
        previous_final_update_id: previous,
        transport_receive_time_us: 1_110 + ordinal,
        admission_time_us: 1_120 + ordinal,
        apply_ordinal: ordinal,
        grid: grid(),
        grid_provenance: None,
        bids,
        asks,
    })
}

#[test]
fn snapshot_overlap_then_pu_continuity_builds_an_independent_exact_book() {
    let mut book = RpiDepthBook::new(1_000).expect("bounded book");
    assert_eq!(
        book.apply(snapshot(1, 100)),
        RpiDepthApplyOutcome::AppliedSnapshot
    );
    assert_eq!(
        book.apply(delta(
            1,
            1,
            99,
            101,
            98,
            vec![level("100.00", "0.000"), level("99.90", "3.000")],
            vec![],
        )),
        RpiDepthApplyOutcome::AppliedDelta
    );
    assert_eq!(
        book.apply(delta(
            1,
            2,
            102,
            103,
            101,
            vec![],
            vec![level("100.20", "4.000")],
        )),
        RpiDepthApplyOutcome::AppliedDelta
    );

    let current = book.snapshot().expect("ready snapshot");
    assert_eq!(current.last_update_id, 103);
    assert_eq!(current.apply_ordinal, 2);
    assert_eq!(&*current.bids, &[level("99.90", "3.000")]);
    assert_eq!(
        &*current.asks,
        &[level("100.10", "2.000"), level("100.20", "4.000")]
    );
    assert_eq!(current.identity.source_generation, 1);
    assert!(current.provider_hides_crossed_levels);
}

#[test]
fn gap_records_the_exact_expected_and_observed_sequence_tuple() {
    let mut book = RpiDepthBook::new(1_000).expect("bounded book");
    book.apply(snapshot(4, 400));
    book.apply(delta(4, 1, 399, 401, 398, vec![], vec![]));

    let outcome = book.apply(delta(4, 2, 403, 404, 402, vec![], vec![]));
    let RpiDepthApplyOutcome::Rejected(loss) = outcome else {
        panic!("gap must be rejected");
    };
    assert_eq!(loss.cause, RpiDepthLossCause::SequenceGap);
    assert_eq!(loss.expected_previous_u, Some(401));
    assert_eq!(loss.observed_pu, Some(402));
    assert_eq!(loss.observed_first_u, Some(403));
    assert_eq!(loss.observed_final_u, Some(404));
    assert_eq!(loss.snapshot_update_id, Some(400));
    assert_eq!(loss.source_generation, 4);
    assert_eq!(loss.transport_receive_time_us, 1_112);
    assert_eq!(loss.admission_time_us, 1_122);
    assert!(book.snapshot().is_none());
}

#[test]
fn duplicate_and_out_of_order_ordinals_fail_closed_in_the_active_generation() {
    let mut duplicate = RpiDepthBook::new(1_000).expect("bounded book");
    duplicate.apply(snapshot(1, 10));
    duplicate.apply(delta(1, 1, 10, 11, 9, vec![], vec![]));
    let RpiDepthApplyOutcome::Rejected(loss) =
        duplicate.apply(delta(1, 1, 11, 12, 11, vec![], vec![]))
    else {
        panic!("duplicate ordinal must fail");
    };
    assert_eq!(loss.cause, RpiDepthLossCause::DuplicateOrdinal);

    let mut out_of_order = RpiDepthBook::new(1_000).expect("bounded book");
    out_of_order.apply(snapshot(2, 20));
    let RpiDepthApplyOutcome::Rejected(loss) =
        out_of_order.apply(delta(2, 2, 20, 21, 19, vec![], vec![]))
    else {
        panic!("missing ordinal must fail");
    };
    assert_eq!(loss.cause, RpiDepthLossCause::ApplyOrdinalGap);
}

#[test]
fn only_a_newer_generation_snapshot_recovers_and_stale_generation_is_ignored() {
    let mut book = RpiDepthBook::new(1_000).expect("bounded book");
    book.apply(snapshot(3, 30));
    let _ = book.apply(delta(3, 1, 32, 33, 31, vec![], vec![]));
    assert!(book.snapshot().is_none());

    assert_eq!(
        book.apply(snapshot(2, 20)),
        RpiDepthApplyOutcome::StaleGeneration
    );
    assert!(book.snapshot().is_none());
    assert_eq!(
        book.apply(snapshot(4, 40)),
        RpiDepthApplyOutcome::AppliedSnapshot
    );
    let current = book.snapshot().expect("recovered");
    assert_eq!(current.identity.source_generation, 4);
    assert!(Arc::strong_count(&current.bids) >= 1);
}

#[test]
fn invalid_snapshot_ordinal_and_capacity_are_rejected_before_authority() {
    assert!(RpiDepthBook::new(0).is_err());
    assert!(RpiDepthBook::new(1_001).is_err());
    let mut book = RpiDepthBook::new(1_000).expect("bounded book");
    let RpiDepthObservation::Snapshot(mut invalid) = snapshot(1, 10) else {
        unreachable!();
    };
    invalid.apply_ordinal = 1;
    let RpiDepthApplyOutcome::Rejected(loss) = book.apply(RpiDepthObservation::Snapshot(invalid))
    else {
        panic!("snapshot ordinal must fail");
    };
    assert_eq!(loss.cause, RpiDepthLossCause::InvalidSnapshot);
    assert!(book.snapshot().is_none());
}
