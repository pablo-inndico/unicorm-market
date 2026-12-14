//! Actual owner fixture; no recorder, external source, alternate reducer or domain clock.
use super::super::{OwnerState, ProcessingDisposition};
use crate::observation_pipeline::{
    ingress::ObservationIngress,
    mapper::{ObservationWorkItem, monotonic_now_us},
    open_interest_audit::{CaptureBinding, CaptureBindingAuthority, OpenInterestAuditIngress},
    open_interest_source::supervisor::OpenInterestHistorySupervisor,
    owner_context::ObservationOwnerContext,
    status::ObservationCache,
};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, RwLock, atomic::AtomicBool},
};
use v2_market_observation::*;
use v2_runtime_core::SharedSettingsSnapshot;

pub(in crate::observation_pipeline::owner::run) struct Finished<T> {
    pub result: Result<T, &'static str>,
    pub joined: bool,
    pub cleanup_ok: bool,
    pub owner_created: bool,
}

pub(in crate::observation_pipeline::owner::run) fn with_owner<T>(
    settings: SharedSettingsSnapshot,
    clock_present: bool,
    work: impl FnOnce(&mut OwnerState) -> T,
) -> Finished<T> {
    with_setup(settings, clock_present, || {}, work)
}

pub(super) fn with_setup<T>(
    settings: SharedSettingsSnapshot,
    clock_present: bool,
    after_history_start: impl FnOnce(),
    work: impl FnOnce(&mut OwnerState) -> T,
) -> Finished<T> {
    let mut history = None;
    let mut retained = None;
    let mut constructor_entered = false;
    let result = catch_unwind(AssertUnwindSafe(|| {
        history = Some(Arc::new(OpenInterestHistorySupervisor::start().unwrap()));
        after_history_start();
        let authority = CaptureBindingAuthority::default();
        let (ingress, receiver) =
            ObservationIngress::bounded_linked(settings.clone(), None, authority.clone());
        let (audit, audit_receiver) = OpenInterestAuditIngress::bounded_with_gate(
            4,
            authority.clone(),
            ingress.publication_gate(),
        );
        let context = ObservationOwnerContext {
            recording_root: None,
            base_recorder_status: None,
            current_open_interest_status: Arc::new(RwLock::new(None)),
            history_supervisor: history.as_ref().unwrap().clone(),
            audit_ingress: audit,
            audit_receiver,
            capture_authority: authority,
        };
        constructor_entered = true;
        retained = Some(OwnerState::new(
            receiver,
            ingress,
            settings,
            ObservationCache::new(),
            Arc::new(AtomicBool::new(true)),
            context,
        ));
        let owner = retained.as_mut().unwrap();
        assert!(owner.cache.probe_for_test().is_none());
        assert!(
            crate::observation_pipeline_spec::processing_timing_spec::actual_owner::snapshot()
                .is_none()
        );
        if !clock_present {
            owner.processing = None;
        }
        work(owner)
    }))
    .map_err(|_| "fixture work panicked");
    let owner_created = retained.is_some();
    let cleanup = catch_unwind(AssertUnwindSafe(|| {
        if let Some(owner) = retained.as_mut() {
            super::super::super::shutdown_spec::shutdown(owner);
        }
    }));
    let linked_joined = retained
        .as_ref()
        .map_or(!constructor_entered, |o| o.supervisor.is_finished());
    drop(retained);
    // The last history Arc's actual Drop stops AND joins its native supervisor.
    // This also covers failure after history acquisition but before OwnerState exists.
    let history_joined = history.is_none_or(|history| match Arc::try_unwrap(history) {
        Ok(history) => catch_unwind(AssertUnwindSafe(|| drop(history))).is_ok(),
        Err(_) => false,
    });
    let joined = linked_joined && history_joined;
    let cleanup_ok = cleanup.is_ok() && joined;
    Finished {
        result: if !cleanup_ok {
            Err("actual cleanup/join failed")
        } else {
            result
        },
        joined,
        cleanup_ok,
        owner_created,
    }
}

pub(in crate::observation_pipeline::owner::run) fn prepared(
    settings: &SharedSettingsSnapshot,
    rows: std::ops::RangeInclusive<u64>,
) -> Vec<ObservationWorkItem> {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::FuturesPublicTrade,
        IdentityProvenance::PayloadVerified,
        1,
        settings.revision(),
        settings.fingerprint(),
    );
    rows.map(|i| ObservationWorkItem {
        point: Default::default(),
        observation: Observation::new(
            ObservationHeader::new(
                DataClass::DirectMarketEvent,
                ObservationFamily::ExecutedTrade,
                ProviderSampleIdentity::new(source, i, i, i).unwrap(),
                [],
            ),
            ObservationPayload::ExecutedTradeRpi {
                side: TradeSide::Buy,
                buyer_is_maker: false,
                price: 100.0,
                total_quantity: 1.0,
                non_rpi_quantity: Some(0.75),
            },
        ),
        settings: settings.clone(),
        admitted_at_us: monotonic_now_us(),
        capture_binding: CaptureBinding::unbound(),
    })
    .collect()
}

pub(super) fn apply(owner: &mut OwnerState, input: ObservationWorkItem) -> bool {
    owner.sync_audit_totals_unit();
    owner.current = Some(input);
    owner.process_current_unit(&mut |_| {}) == ProcessingDisposition::Continue
}

pub(super) fn ordinal(owner: &OwnerState) -> Option<u64> {
    owner
        .processing
        .as_ref()
        .and_then(|v| v.current_fence().ok())
        .map(|v| v.ordinal())
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Measured {
    pub wall_us: Option<u64>,
    pub cpu_us: Option<u64>,
    pub inputs: u64,
    pub units: u64,
    pub accepted: u64,
    pub fence_delta: Option<u64>,
}

pub(super) fn measure(owner: &mut OwnerState, prepared: Vec<ObservationWorkItem>) -> Measured {
    use crate::observation_pipeline_spec::processing_timing_spec::actual_owner::cpu_now;
    let before = ordinal(owner);
    let mut inputs = 0;
    let mut accepted = 0;
    let mut prepared = prepared.into_iter();
    let cpu_begin = cpu_now();
    let wall_begin = monotonic_now_us();
    for input in prepared.by_ref() {
        accepted += u64::from(apply(owner, input));
        inputs += 1;
    }
    let wall_end = monotonic_now_us();
    let cpu_end = cpu_now();
    // Iterator/storage teardown, fence reads and semantic capture stay outside timing.
    drop(prepared);
    Measured {
        wall_us: wall_end.checked_sub(wall_begin),
        cpu_us: cpu_begin.zip(cpu_end).and_then(|(a, b)| b.checked_sub(a)),
        inputs,
        units: inputs * 2,
        accepted,
        fence_delta: ordinal(owner)
            .zip(before)
            .and_then(|(a, b)| a.checked_sub(b)),
    }
}
