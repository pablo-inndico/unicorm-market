//! Exact input oracles, including fresh post-fault facts and independent books.
use super::{Case, inputs, kernel::Kernel};
use crate::observation_pipeline::{ObservationPipeline, rpi_depth_status::RpiDepthStateCacheRead};
use std::sync::Arc;
use v2_market_observation::positioning::{
    top_account::quality::TopTraderAccountQualityKind as K2,
    top_position::quality::TopTraderPositionQualityKind as K3,
};
use v2_market_observation::{
    ObservationAvailability as A, ObservationFamily as F, ObservationSnapshot,
};
use v2_runtime_core::{BookDepth, BookValidity, LocalOrderBook, MarketEvent};

pub(super) fn sample_counts(p: &ObservationPipeline, case: Case, n: u64, fault: bool) -> bool {
    let Some(s) = p.snapshot() else { return false };
    let count = |missing, rejected| {
        if missing {
            0
        } else if rejected && fault {
            2
        } else {
            n
        }
    };
    s.global_account.is_some_and(|v| v.reported_receipts == n)
        && s.top_account.as_ref().is_some_and(|v| {
            v.raw.reported_receipts == count(case.missing_f2(), case.rejected_f2())
        })
        && s.top_position.as_ref().is_some_and(|v| {
            v.raw.reported_receipts == count(case.missing_f3(), case.rejected_f3())
        })
}
pub(super) fn fault_visible(p: &ObservationPipeline, case: Case) -> bool {
    let Some(s) = p.snapshot() else { return false };
    let Some(f2) = s.top_account.as_ref() else {
        return false;
    };
    let Some(f3) = s.top_position.as_ref() else {
        return false;
    };
    let a = if case.missing_f2() {
        f2.raw
            .quality
            .is_some_and(|q| q.details.kind == K2::MissingCredential)
    } else if case.rejected_f2() {
        f2.access_blocked && f2.access_origin.is_some() && f2.change.series.value.is_none()
    } else {
        f2.raw.availability == A::Authoritative && f2.change.series.value == Some(3.0)
    };
    let b = if case.missing_f3() {
        f3.raw
            .quality
            .is_some_and(|q| q.details.kind == K3::MissingCredential)
    } else if case.rejected_f3() {
        f3.access_blocked && f3.access_origin.is_some() && f3.change.series.value.is_none()
    } else {
        f3.raw.availability == A::Authoritative && f3.change.series.value == Some(3.0)
    };
    a && b
}
pub(super) fn public_ready(p: &ObservationPipeline, phase: u64, sampled: u64) -> bool {
    let Some(s) = p.snapshot() else { return false };
    let Some(reference) = s.reference else {
        return false;
    };
    let families = [
        F::ExecutedTrade,
        F::ReferencePrice,
        F::CurrentOpenInterest,
        F::ForcedLiquidation,
        F::FundingPolicy,
        F::ProviderBasis,
    ];
    let counts = families.iter().all(|f| {
        s.families
            .iter()
            .any(|v| v.family == *f && v.observed == phase)
    });
    let rpi = match p.rpi_supervisor.try_snapshot() {
        RpiDepthStateCacheRead::Ready(Some(v)) => v
            .book
            .as_ref()
            .is_some_and(|b| b.apply_ordinal == phase - 1 && b.admission_time_us == sampled),
        _ => false,
    };
    counts
        && rpi
        && reference
            .funding_policy
            .is_some_and(|v| v.fact.identity.receive_time_us == sampled)
        && reference
            .periods
            .latest
            .is_some_and(|v| v.identity.receive_time_us == sampled)
}
pub(super) fn complete(
    k: &Kernel,
    p: &ObservationPipeline,
    case: Case,
    fault: u64,
    phase: [u64; 6],
    period_end: u64,
) -> Arc<ObservationSnapshot> {
    let s = p.snapshot().unwrap();
    assert!(
        phase.into_iter().all(|t| t >= fault),
        "post-fault phase reused old data"
    );
    assert_eq!(
        (s.settings_revision, s.settings_fingerprint),
        (k.settings.revision(), k.settings.fingerprint())
    );
    let state = k.state.lock().unwrap();
    let market = state.runtime.market_snapshot();
    assert_eq!(
        (
            market.retained_bid_levels,
            market.retained_ask_levels,
            market.canonical_depth_limit
        ),
        (1000, 1000, 1000)
    );
    assert_eq!(market.requested_view_levels, 20);
    assert_eq!(market.validity, BookValidity::Valid);
    assert_eq!(
        (
            market.source_generation,
            market.last_update_id,
            market.gap_count
        ),
        (1, 103, 0)
    );
    assert_eq!(market.last_receive_time_us, phase[0]);
    let mut expected = LocalOrderBook::new("BTCUSDT", BookDepth::L20);
    if let MarketEvent::DepthSnapshot(v) = inputs::snapshot(1_000_000) {
        assert_eq!(
            expected.apply_snapshot_event(&v),
            v2_runtime_core::BookApplyOutcome::Applied
        );
    }
    for n in 101..=103 {
        if let MarketEvent::Depth(v) = inputs::delta(2_000_000 + n, n) {
            assert_eq!(
                expected.apply_delta(&v),
                v2_runtime_core::BookApplyOutcome::Applied
            );
        }
    }
    assert_eq!(market.checksum, expected.snapshot().checksum);
    assert_eq!(market.exact_bids[0], inputs::level(200_000, "4.000"));
    drop(state);
    let RpiDepthStateCacheRead::Ready(Some(rpi)) = p.rpi_supervisor.try_snapshot() else {
        panic!("RPI cache delayed")
    };
    let book = rpi.book.as_ref().unwrap();
    assert_eq!(
        (
            book.retained_bid_levels,
            book.retained_ask_levels,
            book.last_update_id,
            book.apply_ordinal
        ),
        (1000, 1000, 101, 1)
    );
    assert_eq!(
        (rpi.best_bid_ticks, rpi.best_ask_ticks),
        (Some(200_010), Some(200_011))
    );
    assert_ne!(
        book.checksum, market.checksum,
        "RPI and ordinary book were conflated"
    );
    assert!(book.provider_hides_crossed_levels && rpi.quality.continuous);
    assert_eq!(
        (rpi.ingress_pressure.drops, rpi.quality.recovery_count),
        (0, 0)
    );
    assert_eq!(
        (rpi.settings_revision, rpi.settings_fingerprint),
        (s.settings_revision, s.settings_fingerprint)
    );
    let global = s.global_account.unwrap();
    assert_eq!(
        (
            global.reported_receipts,
            global.distinct_periods,
            global.availability
        ),
        (3, 2, A::Authoritative)
    );
    let last = global.latest.unwrap();
    assert_eq!(
        (last.details.long_short_ratio, last.details.period_end_us),
        (5.0, period_end)
    );
    assert!(last.header.sample.receive_time_us >= fault);
    assert_eq!(s.global_account_change.unwrap().series.value, Some(4.0));
    let ref_state = s.reference.unwrap();
    assert_eq!(ref_state.mark.unwrap().fact.price, 20_002.0);
    assert_eq!(ref_state.index.unwrap().fact.price, 20_000.0);
    assert_eq!(
        ref_state.mark.unwrap().fact.identity.receive_time_us,
        phase[2]
    );
    assert_eq!(
        ref_state.current_funding.unwrap().fact.funding_rate,
        Some(0.0001)
    );
    assert_eq!(
        ref_state
            .funding_policy
            .unwrap()
            .fact
            .funding_interval_hours,
        8
    );
    assert_eq!(
        ref_state
            .funding_policy
            .unwrap()
            .fact
            .identity
            .receive_time_us,
        phase[5]
    );
    assert_eq!(
        ref_state.periods.latest.unwrap().identity.receive_time_us,
        phase[5]
    );
    let oi = s.open_interest.unwrap().current.unwrap();
    assert_eq!(
        (oi.open_interest_base, oi.identity.receive_time_us),
        (102.0, phase[3])
    );
    let liquidation = s.liquidation.unwrap();
    assert!(liquidation.is_valid());
    assert_eq!(liquidation.window.availability, A::Partial);
    assert_eq!(liquidation.latest.unwrap().sample.receive_time_us, phase[4]);
    assert_eq!(liquidation.window.retained_samples, 2);
    for f in s.families.iter().filter(|f| {
        [
            F::ExecutedTrade,
            F::ReferencePrice,
            F::CurrentOpenInterest,
            F::ForcedLiquidation,
            F::FundingPolicy,
            F::ProviderBasis,
            F::GlobalAccountRatio,
        ]
        .contains(&f.family)
    }) {
        assert_eq!(f.lost, 0, "unrelated loss in {:?}", f.family);
        assert_eq!(f.telemetry.recorder_drops, 0);
        assert_eq!(f.telemetry.lineage_overflow, 0);
        assert!(
            !matches!(f.availability, A::Unavailable | A::Stale),
            "unrelated family degraded: {:?}",
            f.family
        );
        assert!(f.last_receive_time_us >= fault);
    }
    macro_rules! credential {
        ($field:ident,$missing:expr,$rejected:expr) => {{
            let v = s.$field.as_ref().unwrap();
            assert_eq!(
                v.raw.reported_receipts,
                if $missing {
                    0
                } else if $rejected {
                    2
                } else {
                    3
                }
            );
            if $missing || $rejected {
                assert_ne!(v.raw.availability, A::Authoritative);
                assert!(v.change.series.value.is_none());
            } else {
                assert_eq!(v.raw.availability, A::Authoritative);
                assert_eq!(v.change.series.value, Some(4.0));
                assert_eq!(v.raw.latest.unwrap().details.long_short_ratio, 5.0);
                assert!(v.raw.latest.unwrap().header.sample.receive_time_us >= fault);
            }
        }};
    }
    credential!(top_account, case.missing_f2(), case.rejected_f2());
    credential!(top_position, case.missing_f3(), case.rejected_f3());
    let e = k.evidence.status();
    assert_eq!(e.queue.drops, 0);
    assert_eq!(e.recorder.queue.drops, 0);
    assert!(e.recorder.last_error.is_none());
    assert_eq!(k.projection.drops(), 0);
    s
}
