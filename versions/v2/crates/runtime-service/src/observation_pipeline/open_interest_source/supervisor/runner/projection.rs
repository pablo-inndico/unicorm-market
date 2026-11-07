use v2_market_data_binance::HistoricalOpenInterestSampler;

use super::super::OpenInterestHistoryPlan;

pub(super) fn retry_projection_update(
    active: Option<&HistoricalOpenInterestSampler>,
    target: Option<&OpenInterestHistoryPlan>,
    pending: &mut bool,
) {
    if !*pending {
        return;
    }
    let (Some(sampler), Some(plan)) = (active, target) else {
        *pending = false;
        return;
    };
    *pending = sampler
        .update_request_projection(
            plan.settings.revision(),
            plan.settings.fingerprint(),
            plan.settings.candidate().max_cross_source_skew_us,
        )
        .is_err();
}
