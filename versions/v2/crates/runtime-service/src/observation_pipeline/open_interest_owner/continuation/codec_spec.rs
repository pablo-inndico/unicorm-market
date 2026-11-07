use super::super::super::{
    OpenInterestOwner,
    history::{HistoricalClassification, HistoricalTupleLedger},
};
use super::super::rebind::OpenInterestRebind;
use super::*;
use crate::observation_pipeline::{
    open_interest_audit::{CaptureBindingAuthority, OpenInterestAuditIngress},
    open_interest_source::supervisor::OpenInterestHistorySupervisor,
};
use std::sync::{Arc, RwLock};
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

fn setup() -> (SharedSettingsSnapshot, OpenInterestOwner) {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.current_open_interest_bridge = true;
    c.observation_policy.historical_open_interest_sampler = true;
    let s = SettingsPort::new().apply(c).unwrap();
    let (audit, _receiver) =
        OpenInterestAuditIngress::bounded(16, CaptureBindingAuthority::default());
    let owner = OpenInterestOwner::new(
        &s,
        Arc::new(RwLock::new(None)),
        Arc::new(OpenInterestHistorySupervisor::start().unwrap()),
        audit,
    );
    (s, owner)
}
fn roundtrip(
    value: &OpenInterestShellState,
    s: &SharedSettingsSnapshot,
    cut: u64,
) -> OpenInterestShellState {
    assert_eq!(OpenInterestShellState::MAX_BYTES, 3160);
    let mut bytes = [0; OpenInterestShellState::MAX_BYTES];
    let n = usize::try_from(EncodeRequest {
        state: value,
        settings: s,
        cut,
        buffer: &mut bytes,
    })
    .unwrap();
    let decoded = OpenInterestShellState::try_from(DecodeRequest {
        bytes: &bytes[..n],
        settings: s,
        cut,
    })
    .unwrap();
    assert!(Arc::ptr_eq(&decoded.settings, s));
    assert!(Arc::ptr_eq(&decoded.history_ledger.settings, s));
    let mut again = [0; OpenInterestShellState::MAX_BYTES];
    let m = usize::try_from(EncodeRequest {
        state: &decoded,
        settings: s,
        cut,
        buffer: &mut again,
    })
    .unwrap();
    assert_eq!(&bytes[..n], &again[..m]);
    assert_eq!(&decoded, value);
    decoded
}

#[test]
fn full_independent_history_ledger_settings_and_audit_baseline_survive() {
    let (s, mut owner) = setup();
    owner.sync_audit_totals(30, 0, 0);
    let mut value = OpenInterestShellState::try_from((&owner, &s, 10_000_000_000)).unwrap();
    value.history_ledger.capture = Some(BaseCaptureRunId::new("inherited-a").unwrap());
    value.history_ledger.retained_len = 30;
    for (i, slot) in value.history_ledger.retained.iter_mut().enumerate() {
        *slot = Some(HistoricalLedgerRow {
            pair: PairIdentity::new("BTCUSDT").unwrap(),
            period: HistoricalOpenInterestPeriod::FiveMinutes,
            period_end_us: (i as u64 + 1) * 300_000_000,
            open_interest_bits: if i == 0 {
                (-0.0f64).to_bits()
            } else {
                (i as f64).to_bits()
            },
            provider_value_bits: if i == 1 {
                (-0.0f64).to_bits()
            } else {
                (i as f64 * 100.0).to_bits()
            },
        });
    }
    value.history_ledger.greatest_period_end_us = 9_000_000_000;
    assert_ne!(value.domain.snapshot.history, value.history);
    let decoded = roundtrip(&value, &s, 10_000_000_000);
    assert_eq!(
        decoded.history_ledger.retained[0]
            .unwrap()
            .open_interest_bits,
        (-0.0f64).to_bits()
    );
    assert_eq!(
        decoded.history_ledger.retained[1]
            .unwrap()
            .provider_value_bits,
        (-0.0f64).to_bits()
    );
    let mut restored = OpenInterestOwner::try_from((
        decoded,
        &s,
        10_000_000_000,
        OpenInterestRebind {
            current_status: owner.current_status.clone(),
            history_supervisor: owner.history_supervisor.clone(),
            audit: owner.audit.clone(),
            clock: 30.into(),
        },
    ))
    .unwrap();
    owner.history_ledger =
        HistoricalTupleLedger::try_from((value.history_ledger, &s, 10_000_000_000)).unwrap();
    restored.sync_audit_totals(40, 0, 0);
    owner.sync_audit_totals(40, 0, 0);
    assert_eq!(owner.audit_accounted, restored.audit_accounted);
    assert_eq!(owner.history, restored.history);
    let binding = BaseCaptureRunId::new("inherited-a").unwrap();
    for (time, base, value) in [
        (300_000_000, -0.0, 0.0),
        (9_000_000_000, 29.0, 2900.0),
        (9_000_000_000, 29.0, 2901.0),
        (9_300_000_000, 30.0, 3000.0),
    ] {
        let obs = observation(
            &s,
            SourceRoute::HistoricalOpenInterest,
            ObservationFamily::HistoricalOpenInterest,
            1,
            time,
            time + 1,
            ObservationPayload::HistoricalOpenInterest {
                open_interest_compatibility_base: base,
                provider_reported_value: value,
                provider_value_unit: ProviderReportedValueUnit::Unspecified,
                period: HistoricalOpenInterestPeriod::FiveMinutes,
                request_started_us: time + 1,
                request_sequence: 1,
                late_by_us: 1,
            },
        );
        let a = owner
            .history_ledger
            .classify(obs, s.revision(), s.fingerprint(), Some(&binding));
        let b =
            restored
                .history_ledger
                .classify(obs, s.revision(), s.fingerprint(), Some(&binding));
        assert_eq!(a, b);
        if let (HistoricalClassification::Candidate(a), HistoricalClassification::Candidate(b)) =
            (a, b)
        {
            owner.history_ledger.commit(a);
            restored.history_ledger.commit(b);
        }
    }
}
fn observation(
    s: &SharedSettingsSnapshot,
    route: SourceRoute,
    family: ObservationFamily,
    n: u64,
    event: u64,
    receive: u64,
    payload: ObservationPayload,
) -> TypedObservation {
    let provenance = if route == SourceRoute::CurrentOpenInterest {
        IdentityProvenance::CompatibilityRoute
    } else {
        IdentityProvenance::PayloadVerified
    };
    let sample = ProviderSampleIdentity::new(
        SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").unwrap(),
            route,
            provenance,
            1,
            s.revision(),
            s.fingerprint(),
        ),
        n,
        event,
        receive,
    )
    .unwrap();
    Observation::new(
        ObservationHeader::new(DataClass::ProviderAggregateSample, family, sample, []),
        payload,
    )
}
#[test]
fn selected_mark_current_negative_zero_and_next_metric_update_remain_exact() {
    let (s, mut owner) = setup();
    let mark = observation(
        &s,
        SourceRoute::MarkPrice,
        ObservationFamily::ReferencePrice,
        1,
        100,
        100,
        ObservationPayload::ReferencePrice {
            mark_price: 100.0,
            index_price: None,
            estimated_settle_price: None,
            funding_rate: None,
            next_funding_time_us: None,
        },
    );
    let current = |n, time, base| {
        observation(
            &s,
            SourceRoute::CurrentOpenInterest,
            ObservationFamily::CurrentOpenInterest,
            n,
            time,
            time,
            ObservationPayload::CurrentOpenInterest {
                open_interest_base: base,
                requested_cadence_us: s.candidate().open_interest_poll_us,
                observed_cadence_us: Some(10),
                rate_limited: false,
            },
        )
    };
    for obs in [mark, current(2, 110, 4.0), current(3, 120, -0.0)] {
        let t = obs.header.sample.receive_time_us;
        owner.reducer.apply(obs, t);
        owner.assessed_at_us = t;
    }
    let state = OpenInterestShellState::try_from((&owner, &s, 200)).unwrap();
    assert_eq!(
        state.domain.current.unwrap().open_interest_base.to_bits(),
        (-0.0f64).to_bits()
    );
    assert!(state.domain.selected_mark.is_some());
    let decoded = roundtrip(&state, &s, 200);
    let mut restored = OpenInterestOwner::try_from((
        decoded,
        &s,
        200,
        OpenInterestRebind {
            current_status: owner.current_status.clone(),
            history_supervisor: owner.history_supervisor.clone(),
            audit: owner.audit.clone(),
            clock: 0.into(),
        },
    ))
    .unwrap();
    let next = current(4, 130, 5.0);
    assert_eq!(
        owner.reducer.apply(next, 130),
        restored.reducer.apply(next, 130)
    );
    owner.assessed_at_us = 130;
    restored.assessed_at_us = 130;
    let a = OpenInterestShellState::try_from((&owner, &s, 200)).unwrap();
    let b = OpenInterestShellState::try_from((&restored, &s, 200)).unwrap();
    assert_eq!(a, b);
    roundtrip(&a, &s, 200);
    roundtrip(&b, &s, 200);
}
#[test]
fn empty_oi_prefix_and_all_invalid_ledger_lengths_are_explicit() {
    let (s, owner) = setup();
    let value = OpenInterestShellState::try_from((&owner, &s, 0)).unwrap();
    let mut bytes = [0; OpenInterestShellState::MAX_BYTES];
    let n = usize::try_from(EncodeRequest {
        state: &value,
        settings: &s,
        cut: 0,
        buffer: &mut bytes,
    })
    .unwrap();
    let mut prefix = 1u32.to_le_bytes().to_vec();
    prefix.extend(s.schema_version().to_le_bytes());
    prefix.extend(s.revision().to_le_bytes());
    prefix.extend(s.fingerprint().to_le_bytes());
    assert_eq!(&bytes[..24], prefix);
    roundtrip(&value, &s, 0);
    let equal = Arc::new((*s).clone());
    let mut invalid = value.clone();
    invalid.history_ledger.settings = equal;
    assert_eq!(
        usize::try_from(EncodeRequest {
            state: &invalid,
            settings: &s,
            cut: 0,
            buffer: &mut bytes
        }),
        Err(CodecError::Settings)
    );
    for i in 0..n {
        assert!(
            OpenInterestShellState::try_from(DecodeRequest {
                bytes: &bytes[..i],
                settings: &s,
                cut: 0
            })
            .is_err()
        );
    }
    let mut invalid = value;
    invalid.history_ledger.retained_len = 31;
    let n = put(EncodeRequest {
        state: &invalid,
        settings: &s,
        cut: 0,
        buffer: &mut bytes,
    })
    .unwrap();
    assert!(
        OpenInterestShellState::try_from(DecodeRequest {
            bytes: &bytes[..n],
            settings: &s,
            cut: 0
        })
        .is_err()
    );
}
