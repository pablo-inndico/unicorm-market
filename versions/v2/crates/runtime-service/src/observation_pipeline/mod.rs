use std::{
    path::PathBuf,
    sync::{
        Arc, RwLock,
        atomic::{AtomicU64, Ordering},
    },
};
use v2_market_data_binance::AggregateTradeCompanionDisposition;
use v2_market_dataset::DatasetRecorderStatus;
use v2_market_observation::TypedObservation;
use v2_runtime_core::{MarketEvent, SharedSettingsSnapshot};
mod cleanup;
mod completion;
mod continuation_export;
mod direct;
mod family_state;
pub(crate) mod ingress;
#[cfg(test)]
mod joint_source_spec;
mod lifecycle;
mod linked_recorder;
mod linked_recorder_supervisor;
pub(crate) mod liquidation;
pub(crate) mod mapper;
pub(crate) mod mark_transport;
#[cfg(test)]
pub(crate) mod mark_transport_spec;
mod open_interest_audit;
#[cfg(test)]
pub(crate) use open_interest_audit::{
    CaptureBinding, CaptureBindingAuthority, CaptureBindingFailureReason,
};
#[cfg(test)]
mod online_windows_spec;
#[cfg(test)]
mod open_interest_audit_spec;
mod open_interest_operator;
mod open_interest_owner;
mod open_interest_pipeline;
mod open_interest_source;
#[cfg(test)]
#[path = "open_interest_spec.rs"]
mod open_interest_spec;
mod operator;
mod owner;
mod owner_context;
mod physical_transport;
mod plan;
mod point_time;
#[cfg(test)]
mod point_time_spec;
mod point_transport;
mod positioning_operator;
mod positioning_owner;
mod positioning_source;
#[cfg(test)]
pub(crate) mod publication_probe;
mod reference_operator;
#[cfg(test)]
#[path = "reference_operator_spec.rs"]
mod reference_operator_spec;
mod reference_owner;
#[cfg(test)]
#[path = "reference_owner_spec.rs"]
mod reference_owner_spec;
mod reference_source;
#[cfg(test)]
#[path = "reference_source_spec.rs"]
mod reference_source_spec;
#[cfg(test)]
#[path = "reference_source_supervisor_spec.rs"]
mod reference_source_supervisor_spec;
mod refusals;
pub(crate) mod rpi_depth_ingress;
mod rpi_depth_ingress_loss;
pub(crate) mod rpi_depth_mapper;
mod rpi_depth_operational;
#[cfg(test)]
#[path = "rpi_depth_operator_spec.rs"]
mod rpi_depth_operator_spec;
mod rpi_depth_owner;
mod rpi_depth_recorder;
mod rpi_depth_recorder_lifecycle;
mod rpi_depth_runtime_lifecycle;
pub(crate) mod rpi_depth_source;
mod rpi_depth_status;
pub(crate) mod rpi_depth_supervisor;
pub(crate) mod rpi_trade;
mod shell_state;
mod status;
#[cfg(test)]
mod top_account_integration_spec;
mod top_account_owner;
mod top_account_source;
#[cfg(test)]
mod top_account_spec;
mod top_account_status;
#[cfg(test)]
mod top_account_wire_spec;
#[cfg(test)]
mod top_position_integration_spec;
mod top_position_owner;
mod top_position_source;
#[cfg(test)]
mod top_position_spec;
mod top_position_status;
#[cfg(test)]
mod top_position_wire_spec;
#[cfg(test)]
pub(crate) use family_state::{apply_family_state, initial_families};
use ingress::IngressOutcome;
use plan::{ActivePipeline, InstalledPlan};
use status::ObservationCache;
#[derive(Clone)]
pub(crate) struct ObservationPipeline {
    active: Arc<RwLock<Option<InstalledPlan>>>,
    cache: ObservationCache,
    recording_root: PathBuf,
    base_recorder_status: Option<Arc<RwLock<DatasetRecorderStatus>>>,
    base_capture_link: Option<crate::evidence_pipeline_worker::RecorderCaptureLink>,
    rpi_supervisor: Arc<rpi_depth_supervisor::RpiDepthSupervisor>,
    payload_gate: cleanup::PayloadGate,
    ledger: Arc<completion::ledger::CompletionLedger>,
    activation_epoch: Arc<AtomicU64>,
    reference_supervisor: Arc<reference_source::supervisor::ReferenceSourceSupervisor>,
    open_interest_history_supervisor:
        Arc<open_interest_source::supervisor::OpenInterestHistorySupervisor>,
    positioning_supervisor: Arc<positioning_source::supervisor::PositioningSupervisor>,
    top_account_supervisor: Arc<top_account_source::supervisor::TopAccountSupervisor>,
    top_position_supervisor: Arc<top_position_source::supervisor::TopPositionSupervisor>,
    current_open_interest_generation: Arc<AtomicU64>,
    current_open_interest_quality_sequence: Arc<AtomicU64>,
    current_open_interest_status: Arc<
        RwLock<
            Option<
                crate::observation_pipeline::open_interest_source::current_status::CurrentOiStatus,
            >,
        >,
    >,
}
pub(crate) enum ObservationAppendixRead {
    Ready(Option<String>),
    Delayed,
}
impl ObservationPipeline {
    pub(crate) fn try_publish_accepted_with_companion(
        &self,
        event: &MarketEvent,
        companion: Option<AggregateTradeCompanionDisposition>,
        settings: &SharedSettingsSnapshot,
    ) -> IngressOutcome {
        let Ok(active) = self.active.try_read() else {
            return IngressOutcome::Unavailable;
        };
        let Some(plan) = active.as_ref() else {
            return IngressOutcome::Unavailable;
        };
        let Some(active) = plan.active.as_ref().filter(|active| !active.unavailable()) else {
            return IngressOutcome::Unavailable;
        };
        if !Arc::ptr_eq(settings, &plan.settings) {
            refusals::accepted(&active.ingress, event, companion, settings);
            return IngressOutcome::Unavailable;
        }
        if companion.as_ref().is_some_and(|value| match value {
            AggregateTradeCompanionDisposition::Available(v) => {
                v.route != v2_market_data_binance::FuturesStreamRoute::Market
            }
            AggregateTradeCompanionDisposition::Rejected(v) => {
                v.route != v2_market_data_binance::FuturesStreamRoute::Market
            }
            AggregateTradeCompanionDisposition::NotApplicable => false,
        }) {
            return IngressOutcome::Unavailable;
        }
        if let Some(AggregateTradeCompanionDisposition::Available(value)) = companion.as_ref() {
            let Some(origin) = physical_transport::trade(event, value, settings) else {
                return IngressOutcome::Unavailable;
            };
            if !origin.observe(&active.ingress) {
                return IngressOutcome::Unavailable;
            }
        }
        let item = match companion {
            Some(AggregateTradeCompanionDisposition::Available(value)) => {
                rpi_trade::map_aggregate_trade_companion(&value, settings)
            }
            Some(AggregateTradeCompanionDisposition::Rejected(boundary)) => {
                refusals::trade_refusal(&active.ingress, event, &boundary, settings, false);
                return IngressOutcome::Unavailable;
            }
            Some(AggregateTradeCompanionDisposition::NotApplicable) | None => {
                mapper::map_accepted_event_with_open_interest_generation(
                    event,
                    settings,
                    self.current_open_interest_generation
                        .load(Ordering::Acquire),
                )
            }
        };
        item.map_or(IngressOutcome::Unavailable, |item| {
            active.ingress.try_publish(item)
        })
    }
    #[cfg(test)]
    pub(crate) fn with_cache_write_lock<T>(&self, operation: impl FnOnce() -> T) -> T {
        self.cache.with_write_lock(operation)
    }
    #[cfg(test)]
    pub(crate) fn with_active_read_lock<T>(&self, operation: impl FnOnce() -> T) -> T {
        let _guard = self.active.read().expect("observation active test lock");
        operation()
    }
    #[cfg(test)]
    pub(crate) fn active_completion(&self) -> Arc<completion::OwnerCompletion> {
        Arc::clone(
            &self
                .active
                .read()
                .expect("observation active completion lock")
                .as_ref()
                .expect("observation pipeline must be active")
                .active
                .as_ref()
                .expect("ordinary payload must be active")
                .completion,
        )
    }
}
fn family_enabled(
    family: v2_market_observation::ObservationFamily,
    settings: &SharedSettingsSnapshot,
) -> bool {
    let policy = &settings.candidate().observation_policy;
    match family {
        v2_market_observation::ObservationFamily::ExecutedTrade => policy.executed_trade_bridge,
        v2_market_observation::ObservationFamily::RpiDepth => policy.rpi_depth_source,
        v2_market_observation::ObservationFamily::ReferencePrice => policy.reference_price_bridge,
        v2_market_observation::ObservationFamily::ForcedLiquidation => {
            policy.forced_liquidation_bridge
        }
        v2_market_observation::ObservationFamily::CurrentOpenInterest => {
            policy.current_open_interest_bridge
        }
        v2_market_observation::ObservationFamily::HistoricalOpenInterest => {
            policy.historical_open_interest_sampler
        }
        v2_market_observation::ObservationFamily::GlobalAccountRatio => {
            policy.global_account_ratio_sampler
        }
        v2_market_observation::ObservationFamily::TopTraderAccountRatio => {
            policy.top_trader_account_ratio_sampler
        }
        v2_market_observation::ObservationFamily::TopTraderPositionRatio => {
            policy.top_trader_position_ratio_sampler
        }
        v2_market_observation::ObservationFamily::FundingPolicy => {
            policy.funding_policy_sampler_enabled
        }
        v2_market_observation::ObservationFamily::ProviderBasis => {
            policy.provider_basis_sampler_enabled
        }
        v2_market_observation::ObservationFamily::DerivedMetric => false,
    }
}
fn family_capacity(
    family: v2_market_observation::ObservationFamily,
    policy: &v2_runtime_core::ObservationPolicy,
) -> usize {
    match family {
        v2_market_observation::ObservationFamily::ExecutedTrade => policy.high_rate_queue_capacity,
        v2_market_observation::ObservationFamily::RpiDepth => policy.depth_queue_capacity,
        v2_market_observation::ObservationFamily::ReferencePrice => policy.reference_queue_capacity,
        v2_market_observation::ObservationFamily::ForcedLiquidation => {
            policy.liquidation_queue_capacity
        }
        v2_market_observation::ObservationFamily::FundingPolicy
        | v2_market_observation::ObservationFamily::ProviderBasis => 32,
        _ => policy.sampled_queue_capacity,
    }
}
#[cfg(test)]
pub(crate) use open_interest_owner::validation_spec::Fixture as OpenInterestFixture;
