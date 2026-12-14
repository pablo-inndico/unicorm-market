use std::sync::atomic::Ordering;

use super::{ObservationPipeline, mapper, open_interest_source};

impl ObservationPipeline {
    pub(crate) fn update_current_open_interest_status_captured(
        &self,
        status: v2_market_data_binance::OpenInterestStatus,
        source: crate::market_worker_open_interest::slot::CurrentOiSourceBinding,
        settings: &v2_runtime_core::SharedSettingsSnapshot,
    ) {
        let Ok(active) = self.active.try_read() else {
            return;
        };
        let Some(plan) = active.as_ref() else {
            return;
        };
        if !std::sync::Arc::ptr_eq(&plan.settings, settings)
            || !settings
                .candidate()
                .observation_policy
                .current_open_interest_bridge
        {
            return;
        }
        let Some(active) = plan.active.as_ref().filter(|a| !a.unavailable()) else {
            return;
        };
        if source.generation()
            < active
                .ingress
                .point_currency
                .known_epoch(super::ingress::point_currency::PointRole::Oi)
        {
            return;
        }
        if self
            .current_open_interest_status
            .try_read()
            .ok()
            .is_some_and(|record| {
                record.as_ref().is_some_and(|old| {
                    old.status == status
                        && old
                            .source
                            .as_ref()
                            .is_some_and(|s| s.generation() == source.generation())
                        && old
                            .settings
                            .as_ref()
                            .is_some_and(|s| std::sync::Arc::ptr_eq(s, settings))
                })
            })
        {
            return;
        }
        let Some(sequence) = self
            .current_open_interest_quality_sequence
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| v.checked_add(1))
            .ok()
            .and_then(|v| v.checked_add(1))
        else {
            return;
        };
        let Some(record) = open_interest_source::current_status::CurrentOiStatus::captured(
            status.clone(),
            source.clone(),
            settings.clone(),
            sequence,
        ) else {
            return;
        };
        let changed = self
            .current_open_interest_status
            .try_write()
            .ok()
            .is_some_and(|mut target| {
                if target
                    .as_ref()
                    .is_some_and(|old| !record.may_replace(old) || record.same(old))
                {
                    return false;
                }
                *target = Some(record);
                true
            });
        if !changed {
            return;
        }
        if let Some(item) = super::point_transport::oi_quality_item(
            &active.ingress,
            &status,
            &source,
            settings,
            sequence,
            crate::now_us(),
        ) {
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
            let record = open_interest_source::current_status::CurrentOiStatus::from(status);
            if target.as_ref().is_none_or(|old| record.may_replace(old)) {
                *target = Some(record);
            }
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
