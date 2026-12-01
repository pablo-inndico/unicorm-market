use super::*;
use v2_runtime_core::{
    MarketApplyOutcome, MarketEvent, OpenInterestSample, SourceIdentity, SourceVenue,
};
impl Fixture {
    pub(crate) fn current(&mut self, value: f64) -> OpenInterestObservationSnapshot {
        self.sequence += 1;
        self.time_us = crate::now_us().max(self.time_us + 1);
        let observed_cadence_us = self.last_current_us.map(|previous| self.time_us - previous);
        self.last_current_us = Some(self.time_us);
        let event = MarketEvent::OpenInterest(OpenInterestSample {
            source: SourceIdentity {
                venue: SourceVenue::FuturesPerpetual,
                instrument: "BTCUSDT".into(),
                sequence: self.sequence,
                event_time_us: self.time_us,
                receive_time_us: self.time_us,
                source_revision: self.settings.revision(),
                source_fingerprint: self.settings.fingerprint(),
            },
            open_interest_base: value,
            requested_cadence_us: self.settings.candidate().open_interest_poll_us,
            observed_cadence_us,
            rate_limited: false,
        });
        self.accept_current(event)
    }
    pub(crate) fn mark(&mut self, value: f64) -> OpenInterestObservationSnapshot {
        self.sequence += 1;
        self.time_us = crate::now_us().max(self.time_us + 1);
        let event = MarketEvent::ReferencePrice(v2_runtime_core::ReferencePriceEvent {
            source: SourceIdentity {
                venue: SourceVenue::FuturesPerpetual,
                instrument: "BTCUSDT".into(),
                sequence: self.sequence,
                event_time_us: self.time_us,
                receive_time_us: self.time_us,
                source_revision: self.settings.revision(),
                source_fingerprint: self.settings.fingerprint(),
            },
            mark_price: value,
            index_price: Some(value),
            estimated_settle_price: None,
            funding_rate: None,
            next_funding_time_us: None,
        });
        self.accept_current(event)
    }
    pub(crate) fn accept_current(&mut self, event: MarketEvent) -> OpenInterestObservationSnapshot {
        assert_eq!(
            self.runtime.accept_market_input(&event).unwrap(),
            MarketApplyOutcome::Accepted,
            "canonical market input rejected"
        );
        let item =
            mapper::map_accepted_event_with_open_interest_generation(&event, &self.settings, 1)
                .unwrap();
        let item = crate::observation_pipeline::status::point_currency_spec::fixture::bound_item(
            &self.ingress,
            &self.settings,
            item.observation,
        );
        self.submit(item)
    }
    pub(crate) fn history(&mut self, index: u64) -> OpenInterestObservationSnapshot {
        let row = v2_market_data_binance::HistoricalOpenInterestRow {
            symbol: "BTCUSDT".into(),
            period: "5m".into(),
            open_interest_compatibility_base: 50.0 + index as f64,
            provider_reported_value: 500.0 + index as f64,
            period_end_us: crate::now_us() - (100 - index) * 300_000_000,
            request_started_us: crate::now_us(),
            received_at_us: crate::now_us() + 1,
            source_revision: self.settings.revision(),
            source_fingerprint: self.settings.fingerprint(),
            sampler_generation: 1,
            request_sequence: index + 1,
        };
        self.historical_row(&row)
    }
    pub(crate) fn historical_row(
        &mut self,
        row: &v2_market_data_binance::HistoricalOpenInterestRow,
    ) -> OpenInterestObservationSnapshot {
        let observation =
            crate::observation_pipeline::open_interest_source::map_historical_open_interest(
                row,
                &self.settings,
            )
            .unwrap();
        self.submit(mapper::direct_work_item(observation, &self.settings).unwrap())
    }
    pub(crate) fn set_current_status(
        &mut self,
        status: v2_market_data_binance::OpenInterestStatus,
    ) {
        let source = crate::observation_pipeline::status::point_currency_spec::fixture::source(
            &self.settings,
            1,
        );
        *self.owner.current_status.write().unwrap() =
            crate::observation_pipeline::open_interest_source::current_status::CurrentOiStatus::captured(status,source,self.settings.clone(),1);
    }
    pub(crate) fn history_quality(
        &mut self,
        worker: v2_market_data_binance::HistoricalOpenInterestStatus,
    ) {
        let sequence = worker.worker.request_sequence.max(1);
        let status=crate::observation_pipeline::open_interest_source::supervisor::HistorySupervisorStatus{
            enabled:true,generation:worker.worker.sampler_generation,start_failed:false,settings:Some(self.settings.clone()),
            requests:worker.worker.requests,rate_limits:worker.worker.rate_limits,dropped_rows:worker.dropped_rows,worker:Some(worker),retirement:Default::default()};
        let quality = crate::observation_pipeline::open_interest_source::map_history_quality(
            &status,
            &self.settings,
            sequence,
            crate::now_us(),
        )
        .unwrap();
        self.submit(mapper::direct_work_item(quality, &self.settings).unwrap());
    }
}
