#[path = "manifest/loss_source.rs"]
mod loss_source;
pub use loss_source::{ObservationLossSource, RecordedInputKind};
mod input_context;
mod replay_origin;
pub use input_context::{
    RecordedInputContext, RecordedQualityApplication, RecordedRpiContext, RecordedRpiOutcome,
};
pub mod archive;
mod capture_link;
pub mod continuation;
mod cursor;
mod family_worker;
mod incomplete;
mod lease;
#[cfg(test)]
mod lease_spec;
mod liquidation;
mod manifest;
mod metric_codec;
pub use liquidation::{
    LiquidationQualityInputs, LiquidationQualityRead, LiquidationRecordContext, LiquidationReplay,
    LiquidationReplayError, replay_liquidation_family, replay_liquidation_records,
};
mod open_interest;
mod open_interest_payload_codec;
mod payload_codec;
mod top_account;
mod top_account_replay;
pub use top_account::TopTraderAccountRecordContext;
pub use top_account_replay::{
    TopTraderAccountReplayError, TopTraderAccountReplayPair, TopTraderAccountReplayTarget,
    replay_top_account_family_at, replay_top_account_pair_at,
};
mod top_position;
mod top_position_replay;
pub use top_position::TopTraderPositionRecordContext;
pub use top_position_replay::{
    TopTraderPositionReplayError, TopTraderPositionReplayPair, TopTraderPositionReplayTarget,
    replay_top_position_family_at, replay_top_position_pair_at,
};
mod positioning;
pub use positioning::GlobalAccountRecordContext;
mod positioning_publication_replay;
mod positioning_replay;
pub use positioning_publication_replay::{
    GlobalAccountPublicationContext, replay_global_account_publication_at,
};
pub use positioning_replay::{
    GlobalAccountReplayError, GlobalAccountReplayTarget, replay_global_account_family_at,
};
pub mod combined;
mod reader;
mod record;
mod recorder;
mod recorder_status;
mod reference;
mod replay;
pub mod rpi_depth;
mod semantic_validation;

#[cfg(any(test, feature = "continuation-file-test-support"))]
use std::sync::{Arc, Condvar, Mutex};

use v2_market_observation::ObservationFamily;
use v2_runtime_core::SharedSettingsSnapshot;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationAdmission {
    Accepted,
    Full,
    Disconnected,
    Unavailable,
    StaleSettings,
}

pub use capture_link::BaseCaptureRunId;
pub use manifest::{HistoricalOpenInterestLossTuple, ObservationLossCause, ObservationLossLineage};
pub use open_interest::{
    HistoricalDispositionAdmission, HistoricalOpenInterestDisposition,
    HistoricalOpenInterestDispositionKind, OpenInterestRecordContext, OpenInterestReplayError,
    replay_open_interest_records, replay_open_interest_records_at,
};
pub use reader::{
    ObservationFamilyCapture, read_legacy_observation_family, read_observation_family,
};
pub use record::ObservationRecord;
pub use recorder::ObservationRecorderSet;
pub use recorder_status::{
    HistoricalDispositionAccounting, ObservationLossAccounting, ObservationLossRetention,
    ObservationRecorderLifecycle, ObservationRecorderStatus,
};
pub use reference::{
    ReferenceBoundaryRecord, ReferenceInputRecord, ReferenceRecordContext, ReferenceReplayError,
    replay_reference_records, replay_reference_records_at,
};
pub use replay::{
    CausalReplayItem, CompanionReplay, ObservationReplayError, replay_with_observations,
    replay_with_observations_at,
};

pub(crate) use incomplete::INCOMPLETE_MARKER;
pub use incomplete::ObservationIncompleteMarker;
pub(crate) use manifest::{
    LEGACY_OBSERVATION_SEGMENT_SCHEMA_VERSION, OBSERVATION_SEGMENT_SCHEMA_VERSION,
    ObservationCompletion, ObservationSegmentManifest,
};
pub(crate) use open_interest::replay::{
    HistoricalReplayAudit, replay_open_interest_records_with_audit,
    replay_open_interest_records_with_audit_at,
};
pub(crate) use record::{decode_segment, encode_segment};

use lease::{WriterLease, acquire_lease};
pub(super) use recorder_status::{RecorderMessage, RecorderStatus};

#[cfg(any(test, feature = "continuation-file-test-support"))]
/// Integration-test pause handle; clones are passive until explicit release.
#[derive(Clone)]
pub struct RecorderTestGate {
    state: Arc<(Mutex<bool>, Condvar)>,
}

#[cfg(any(test, feature = "continuation-file-test-support"))]
impl RecorderTestGate {
    fn blocked() -> Self {
        Self {
            state: Arc::new((Mutex::new(true), Condvar::new())),
        }
    }

    /// Releases the native family worker; call before closing its recorder.
    pub fn release(&self) {
        let (lock, wake) = &*self.state;
        if let Ok(mut blocked) = lock.lock() {
            *blocked = false;
            wake.notify_all();
        }
    }

    fn wait(&self) {
        let (lock, wake) = &*self.state;
        let Ok(blocked) = lock.lock() else {
            return;
        };
        drop(wake.wait_while(blocked, |blocked| *blocked));
    }
}

fn timestamp_nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

fn family_capacity(family: ObservationFamily, settings: &SharedSettingsSnapshot) -> usize {
    let policy = &settings.candidate().observation_policy;
    match family {
        ObservationFamily::ExecutedTrade => policy.high_rate_queue_capacity,
        ObservationFamily::RpiDepth => policy.depth_queue_capacity,
        ObservationFamily::ReferencePrice => policy.reference_queue_capacity,
        ObservationFamily::ForcedLiquidation => policy.liquidation_queue_capacity,
        ObservationFamily::FundingPolicy | ObservationFamily::ProviderBasis => 32,
        _ => policy.sampled_queue_capacity,
    }
}

pub(super) const MAX_OBSERVATION_RECORD_BYTES: usize = 16 * 1024;
pub(super) const SAMPLED_RECORDER_BYTE_CAPACITY: usize = 512 * 1024;

pub(super) const fn is_sampled_family(family: ObservationFamily) -> bool {
    matches!(
        family,
        ObservationFamily::HistoricalOpenInterest
            | ObservationFamily::GlobalAccountRatio
            | ObservationFamily::TopTraderAccountRatio
            | ObservationFamily::TopTraderPositionRatio
            | ObservationFamily::FundingPolicy
            | ObservationFamily::ProviderBasis
    )
}

fn family_byte_capacity(family: ObservationFamily, capacity: usize) -> usize {
    if is_sampled_family(family) {
        SAMPLED_RECORDER_BYTE_CAPACITY
    } else {
        capacity.saturating_mul(MAX_OBSERVATION_RECORD_BYTES)
    }
}

fn family_enabled(family: ObservationFamily, settings: &SharedSettingsSnapshot) -> bool {
    let policy = &settings.candidate().observation_policy;
    match family {
        ObservationFamily::ExecutedTrade => policy.executed_trade_bridge,
        ObservationFamily::RpiDepth => policy.rpi_depth_source,
        ObservationFamily::ReferencePrice => policy.reference_price_bridge,
        ObservationFamily::ForcedLiquidation => policy.forced_liquidation_bridge,
        ObservationFamily::CurrentOpenInterest => policy.current_open_interest_bridge,
        ObservationFamily::HistoricalOpenInterest => policy.historical_open_interest_sampler,
        ObservationFamily::GlobalAccountRatio => policy.global_account_ratio_sampler,
        ObservationFamily::TopTraderAccountRatio => policy.top_trader_account_ratio_sampler,
        ObservationFamily::TopTraderPositionRatio => policy.top_trader_position_ratio_sampler,
        ObservationFamily::FundingPolicy => policy.funding_policy_sampler_enabled,
        ObservationFamily::ProviderBasis => policy.provider_basis_sampler_enabled,
        ObservationFamily::DerivedMetric => false,
    }
}

mod top_account_publication_replay;
pub use top_account_publication_replay::{
    TopTraderAccountPublicationContext, TopTraderAccountPublicationReplay,
    replay_top_account_publication_at,
};

mod top_position_publication_replay;
pub use top_position_publication_replay::{
    TopTraderPositionPublicationContext, TopTraderPositionPublicationReplay,
    replay_top_position_publication_at,
};

#[cfg(test)]
pub(crate) use {
    liquidation::replay_liquidation_records_located,
    open_interest::replay::replay_open_interest_located, reference::replay_reference_located,
    replay_origin::LocalReplayOrigin,
};

#[cfg(test)]
pub(crate) use open_interest::replay::causal::{CausalOiReplay, replay as replay_causal_oi};
#[cfg(test)]
pub(crate) use reader::read_observation_family_recorded;

// WRITER_PROBE_TEST_BEGIN
#[cfg(all(
    feature = "roadmap-5e",
    any(test, feature = "continuation-file-test-support")
))]
pub use rpi_depth::{
    RpiDepthWriterProbe, RpiDepthWriterSnapshot, RpiDepthWriterStage, RpiDepthWriterStageSnapshot,
};
// WRITER_PROBE_TEST_END
