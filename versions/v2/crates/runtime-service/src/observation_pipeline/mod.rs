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
mod family_state;
pub(crate) mod ingress;
mod lifecycle;
mod linked_recorder;
mod linked_recorder_supervisor;
pub(crate) mod liquidation;
pub(crate) mod mapper;
mod open_interest_audit;
#[cfg(test)]
pub(crate) use open_interest_audit::{CaptureBinding, CaptureBindingAuthority};
#[cfg(test)]
mod online_windows_spec;
#[cfg(test)]
mod open_interest_audit_spec;
mod open_interest_operator;
mod open_interest_owner;
mod open_interest_pipeline;
mod open_interest_source;
mod operator;
mod owner;
mod owner_context;
mod plan;
mod positioning_operator;
mod positioning_owner;
mod positioning_source;
#[cfg(test)]
pub(crate) mod publication_probe;
mod reference_operator;
mod reference_owner;
mod reference_source;
pub(crate) mod rpi_depth_ingress;
mod rpi_depth_ingress_loss;
pub(crate) mod rpi_depth_mapper;
mod rpi_depth_operational;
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
#[path = "rpi_depth_operator_spec.rs"]
mod rpi_depth_operator_spec;

#[cfg(test)]
#[path = "reference_owner_spec.rs"]
mod reference_owner_spec;

#[cfg(test)]
#[path = "reference_operator_spec.rs"]
mod reference_operator_spec;

#[cfg(test)]
#[path = "reference_source_spec.rs"]
mod reference_source_spec;

#[cfg(test)]
#[path = "reference_source_supervisor_spec.rs"]
mod reference_source_supervisor_spec;

#[cfg(test)]
#[path = "open_interest_spec.rs"]
mod open_interest_spec;

#[cfg(test)]
pub(crate) use family_state::{apply_family_state, initial_families};
use ingress::{IngressOutcome, ObservationIngressLoss};
use status::ObservationCache;

use plan::{ActivePipeline, InstalledPlan};

#[derive(Clone)]
pub(crate) struct ObservationPipeline {
    active: Arc<RwLock<Option<InstalledPlan>>>,
    cache: ObservationCache,
    recording_root: PathBuf,
    base_recorder_status: Option<Arc<RwLock<DatasetRecorderStatus>>>,
    rpi_supervisor: Arc<rpi_depth_supervisor::RpiDepthSupervisor>,
    payload_gate: cleanup::PayloadGate,
    ledger: Arc<completion::ledger::CompletionLedger>,
    activation_epoch: Arc<AtomicU64>,
    reference_supervisor: Arc<reference_source::supervisor::ReferenceSourceSupervisor>,
    open_interest_history_supervisor:
        Arc<open_interest_source::supervisor::OpenInterestHistorySupervisor>,
    positioning_supervisor: Arc<positioning_source::supervisor::PositioningSupervisor>,
    current_open_interest_generation: Arc<AtomicU64>,
    current_open_interest_quality_sequence: Arc<AtomicU64>,
    current_open_interest_status: Arc<RwLock<Option<v2_market_data_binance::OpenInterestStatus>>>,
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
            let loss = match companion.as_ref() {
                Some(AggregateTradeCompanionDisposition::Available(value)) => {
                    Some(mapper::loss_from_trade_companion(value))
                }
                Some(AggregateTradeCompanionDisposition::Rejected(boundary)) => {
                    Some(ObservationIngressLoss {
                        family: v2_market_observation::ObservationFamily::ExecutedTrade,
                        source_generation: boundary.source_generation,
                        provider_sequence: boundary.provider_sequence,
                        event_time_us: boundary.event_time_us,
                        receive_time_us: boundary.receive_time_us,
                    })
                }
                Some(AggregateTradeCompanionDisposition::NotApplicable) | None => {
                    mapper::map_accepted_event_with_open_interest_generation(
                        event,
                        settings,
                        self.current_open_interest_generation
                            .load(Ordering::Acquire),
                    )
                    .map(|item| mapper::loss_from_observation(&item.observation))
                }
            };
            if let Some(loss) = loss {
                active.ingress.record_loss(loss);
            }
            return IngressOutcome::Unavailable;
        }
        let item = match companion {
            Some(AggregateTradeCompanionDisposition::Available(value)) => {
                rpi_trade::map_aggregate_trade_companion(&value, settings)
            }
            Some(AggregateTradeCompanionDisposition::Rejected(boundary)) => {
                active.ingress.record_loss(ObservationIngressLoss {
                    family: v2_market_observation::ObservationFamily::ExecutedTrade,
                    source_generation: boundary.source_generation,
                    provider_sequence: boundary.provider_sequence,
                    event_time_us: boundary.event_time_us,
                    receive_time_us: boundary.receive_time_us,
                });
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

    /// Reserved sibling-adapter seam; the first direct source lands in slice B.
    #[allow(dead_code)]
    pub(crate) fn try_publish_direct(
        &self,
        observation: TypedObservation,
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
        let item = mapper::direct_work_item(observation, settings);
        if !Arc::ptr_eq(settings, &plan.settings) {
            if let Some(item) = item {
                active
                    .ingress
                    .record_loss(mapper::loss_from_observation(&item.observation));
            }
            return IngressOutcome::Unavailable;
        }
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
