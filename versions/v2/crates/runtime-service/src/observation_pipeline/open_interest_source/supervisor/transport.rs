use std::time::Duration;

use v2_market_data_binance::{
    HistoricalOpenInterestRequest, HistoricalOpenInterestSampler,
    HistoricalOpenInterestSamplerConfig,
};

use super::OpenInterestHistoryPlan;
use crate::observation_pipeline::{mapper, open_interest_audit};

const HISTORY_POLL_US: u64 = 300_000_000;
const HISTORY_LIMIT: u16 = 30;

pub(super) fn start_sampler(
    plan: &OpenInterestHistoryPlan,
    generation: u64,
) -> Result<HistoricalOpenInterestSampler, String> {
    let candidate = plan.settings.candidate();
    HistoricalOpenInterestSampler::start(HistoricalOpenInterestSamplerConfig::binance_usdm(
        HistoricalOpenInterestRequest {
            symbol: plan.settings.pair().as_str().to_owned(),
            period: "5m".to_owned(),
            limit: HISTORY_LIMIT,
            future_tolerance_us: candidate.max_cross_source_skew_us,
            source_revision: plan.settings.revision(),
            source_fingerprint: plan.settings.fingerprint(),
            sampler_generation: generation,
            request_sequence: 0,
        },
        Duration::from_micros(HISTORY_POLL_US),
        Duration::from_micros(candidate.recovery_backoff_us),
    ))
}

pub(super) fn publish_batch(
    batch: v2_market_data_binance::HistoricalOpenInterestBatch,
    plan: &OpenInterestHistoryPlan,
) {
    let Some(ingress) = plan.ingress.as_ref() else {
        return;
    };
    for row in &batch.rows {
        let settings_match = row.source_revision == plan.settings.revision()
            && row.source_fingerprint == plan.settings.fingerprint();
        if settings_match
            && let Some(observation) =
                super::super::map_historical_open_interest(row, &plan.settings)
            && let Some(item) = mapper::direct_work_item(observation, &plan.settings)
        {
            let _ = ingress.try_publish(item);
        } else if !settings_match
            && let Some(audit) = plan.audit.as_ref()
            && let Some((disposition, lineage)) =
                open_interest_audit::settings_mismatch_from_row(row)
        {
            audit.try_publish_settings_mismatch(disposition, lineage);
        }
    }
}

#[cfg(test)]
mod tests {
    use v2_runtime_core::{SettingsCandidate, SettingsPort};

    use super::{OpenInterestHistoryPlan, publish_batch};
    use crate::observation_pipeline::{
        ingress::ObservationIngress,
        open_interest_audit::{CaptureBindingAuthority, OpenInterestAuditIngress},
    };

    #[test]
    fn stale_inflight_history_uses_audit_only_admission() {
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate
            .observation_policy
            .historical_open_interest_sampler = true;
        let settings = SettingsPort::new().apply(candidate).unwrap();
        let (ingress, mut ordinary) = ObservationIngress::bounded(settings.clone());
        let (audit, mut audit_receiver) =
            OpenInterestAuditIngress::bounded(4, CaptureBindingAuthority::default());
        let plan =
            OpenInterestHistoryPlan::new(settings.clone(), Some(ingress)).with_audit(Some(audit));
        let row = v2_market_data_binance::HistoricalOpenInterestRow {
            symbol: "BTCUSDT".to_owned(),
            period: "5m".to_owned(),
            open_interest_compatibility_base: 2.0,
            provider_reported_value: 20.0,
            period_end_us: 1_000,
            request_started_us: 1_050,
            received_at_us: 1_100,
            source_revision: settings.revision() + 1,
            source_fingerprint: settings.fingerprint() + 1,
            sampler_generation: 2,
            request_sequence: 3,
        };
        publish_batch(
            v2_market_data_binance::HistoricalOpenInterestBatch {
                rows: vec![row].into_boxed_slice(),
                request_started_us: 1_050,
                received_at_us: 1_100,
                source_revision: settings.revision() + 1,
                source_fingerprint: settings.fingerprint() + 1,
                sampler_generation: 2,
                request_sequence: 3,
                charged_bytes: 256,
            },
            &plan,
        );

        assert!(ordinary.try_next().is_none());
        let item = audit_receiver.try_next().expect("audit-only mismatch");
        assert_eq!(item.disposition.expect("disposition").kind_code, 4);
        assert_eq!(item.lineage.expect("lineage").cause_code, 3);
    }
}
