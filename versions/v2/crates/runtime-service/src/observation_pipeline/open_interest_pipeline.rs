use std::sync::atomic::Ordering;

use super::{ObservationPipeline, mapper, open_interest_source};

impl ObservationPipeline {
    pub(crate) fn update_current_open_interest_status(
        &self,
        status: v2_market_data_binance::OpenInterestStatus,
    ) {
        let changed = self
            .current_open_interest_status
            .try_write()
            .ok()
            .is_some_and(|mut target| {
                if target.as_ref() == Some(&status) {
                    return false;
                }
                *target = Some(status.clone());
                true
            });
        if !changed {
            return;
        }
        let Ok(active) = self.active.try_read() else {
            return;
        };
        let Some(plan) = active.as_ref() else {
            return;
        };
        let Some(active) = plan.active.as_ref().filter(|active| !active.unavailable()) else {
            return;
        };
        if !plan
            .settings
            .candidate()
            .observation_policy
            .current_open_interest_bridge
        {
            return;
        }
        let sequence = self
            .current_open_interest_quality_sequence
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                Some(value.saturating_add(1))
            })
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        if let Some(observation) = open_interest_source::map_current_quality(
            &status,
            &plan.settings,
            self.current_open_interest_generation
                .load(Ordering::Acquire)
                .max(1),
            sequence,
            crate::now_us(),
        ) && let Some(item) = mapper::direct_work_item(observation, &plan.settings)
        {
            let _ = active.ingress.try_publish(item);
        }
    }

    pub(crate) fn record_current_open_interest_start_failure(&self, reason: String) {
        let status = v2_market_data_binance::OpenInterestStatus {
            failures: 1,
            unavailable_reason: Some(reason),
            ..Default::default()
        };
        if let Ok(mut target) = self.current_open_interest_status.try_write() {
            *target = Some(status);
        }
        let Ok(active) = self.active.try_read() else {
            return;
        };
        let Some(plan) = active.as_ref() else {
            return;
        };
        let Some(active) = plan.active.as_ref().filter(|active| !active.unavailable()) else {
            return;
        };
        if !plan
            .settings
            .candidate()
            .observation_policy
            .current_open_interest_bridge
        {
            return;
        }
        let sequence = self
            .current_open_interest_quality_sequence
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                Some(value.saturating_add(1))
            })
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        if let Some(observation) = open_interest_source::map_current_start_failure_quality(
            &plan.settings,
            self.current_open_interest_generation
                .load(Ordering::Acquire),
            sequence,
            crate::now_us(),
        ) && let Some(item) = mapper::direct_work_item(observation, &plan.settings)
        {
            let _ = active.ingress.try_publish(item);
        }
    }

    pub(crate) fn advance_current_open_interest_generation(&self) -> Option<u64> {
        self.current_open_interest_generation
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |generation| {
                generation.checked_add(1)
            })
            .ok()
            .and_then(|previous| previous.checked_add(1))
    }

    #[cfg(test)]
    pub(crate) fn current_open_interest_generation_for_test(&self) -> u64 {
        self.current_open_interest_generation
            .load(Ordering::Acquire)
    }
}
