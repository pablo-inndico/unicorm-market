//! Pure normalized input/clock construction; no actors, files or sockets.
use super::*;
pub(super) use actual_owner::{Probe, Progress, Sample as ParentSample, Unit};
pub(super) use v2_market_observation::continuation::{
    ContinuationInstanceId, ProcessingClock, ProcessingFence,
};
pub(super) use v2_market_observation::positioning::top_position::{
    TopTraderPositionRatioDetails,
    quality::{TopTraderPositionQuality, TopTraderPositionQualityKind as K},
};
pub(super) use v2_market_observation::{
    DataClass, IdentityProvenance, MarketFamily, Observation, ObservationFamily as F,
    ObservationHeader, ObservationPayload as P, PairIdentity, ProviderSampleIdentity,
    SourceIdentity, SourceRoute, VenueId,
};
pub(super) use v2_runtime_core::{SettingsCandidate, SettingsPort};

pub(super) fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.top_trader_position_ratio_sampler = true;
    SettingsPort::new().apply(c).unwrap()
}
pub(super) fn value(s: &SharedSettingsSnapshot) -> TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::TopTraderPositionRatio,
        IdentityProvenance::PayloadVerified,
        1,
        s.revision(),
        s.fingerprint(),
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            F::TopTraderPositionRatio,
            ProviderSampleIdentity::new(source, 0, 100, 100).unwrap(),
            [],
        ),
        P::TopTraderPositionRatioDetails(TopTraderPositionRatioDetails {
            long_short_ratio: 2.0,
            long_position_fraction: 0.6,
            short_position_fraction: 0.3,
            period_us: 300_000_000,
            period_end_us: 100,
            request_started_us: 99,
            request_sequence: 11,
        }),
    )
}
pub(super) fn point(at_us: u64, cpu_us: Option<u64>) -> Point {
    Point { at_us, cpu_us }
}
pub(super) fn probe(family: F) -> Probe {
    Probe {
        available: true,
        instance: Some(ContinuationInstanceId::new(7, 1).unwrap()),
        current: Some(Progress {
            token: 42,
            unit: Unit::Ordinary,
            source: Some((family, 0)),
            before_ordinal: 0,
            begin_us: 1,
            gap_us: None,
        }),
        ..Default::default()
    }
}
pub(super) fn completed(family: F) -> (Probe, ProcessingFence) {
    let p = probe(family);
    let mut clock = ProcessingClock::new(p.instance.unwrap());
    let ticket = clock.begin().unwrap();
    clock.complete(ticket).unwrap();
    let fence = clock.current_fence().unwrap();
    (
        Probe {
            current: None,
            last: Some(ParentSample {
                progress: p.current.unwrap(),
                completed_ordinal: Some(fence.ordinal()),
                end_us: 8000,
                wall_us: 7999,
                cpu_us: Some(20),
            }),
            ..p
        },
        fence,
    )
}
pub(super) fn start(s: &SharedSettingsSnapshot, state: &mut State) -> u64 {
    state
        .begin(
            s,
            value(s),
            probe(F::TopTraderPositionRatio),
            17,
            point(10, Some(10)),
        )
        .unwrap()
}
pub(super) fn finish(state: &mut State, serial: u64, wall: u64, cpu: Option<u64>) {
    state.end(serial, wall, point(7011, cpu));
    let (p, fence) = completed(F::TopTraderPositionRatio);
    state.complete(p, Some(fence));
}

pub(super) fn fence_at(ordinal: u64) -> ProcessingFence {
    let mut clock = ProcessingClock::new(ContinuationInstanceId::new(7, 1).unwrap());
    for _ in 0..ordinal {
        let ticket = clock.begin().unwrap();
        clock.complete(ticket).unwrap();
    }
    clock.current_fence().unwrap()
}

#[test]
fn fixed_storage_and_empty_configuration_do_not_claim_samples() {
    let s = settings();
    let state = State::new(s);
    assert!(std::mem::size_of::<Summary>() <= 16384);
    assert!(state.data.pending.is_none() && state.data.worst_wall.iter().all(Option::is_none));
}
