use super::facts::fact;
use super::*;
use v2_market_observation::{HistoricalOpenInterestPeriod, ProviderReportedValueUnit};
const P: u64 = 300_000_000;
use std::path::Path;

pub(super) fn full(root: &Path) -> Capture {
    let settings = rpi_fixture::settings();
    let base_root = root.join("base");
    let (id, base) = base::write(&base_root, &settings);
    let companion = root.join("companions");
    let recorder =
        ObservationRecorderSet::start(companion.clone(), settings.clone(), id.clone(), 32, 4)
            .unwrap();
    let mut c = Capture {
        settings,
        root: companion,
        base,
        id,
        recorder: Some(recorder),
        base_root,
    };
    let mark = facts::reference_and_trades(&c);
    for row in oi_rows(&c, mark).into_iter().chain([history(&c)]) {
        assert_eq!(
            c.recorder
                .as_ref()
                .unwrap()
                .try_record_open_interest_with_input_context(
                    row.observation,
                    row.metrics,
                    *row.open_interest.unwrap(),
                    c.settings.clone(),
                    row.input_context.map(|v| *v)
                ),
            ObservationAdmission::Accepted
        );
    }
    c.record(liquidation(&c));
    use crate::observation_spec::combined_semantic_spec::positioning_spec;
    let _ = positioning_spec::global(&c, false);
    let _ = positioning_spec::account(&c, false);
    let _ = positioning_spec::position(&c, false);
    c.close();
    let input = rpi_fixture::Inputs::new(&c.settings);
    let config = rpi_fixture::config(&c.settings);
    assert_eq!(config.segment_max_bytes, 1_048_576);
    let rpi =
        crate::RpiDepthRecorder::start(c.root.clone(), c.settings.clone(), c.id.clone(), config)
            .unwrap();
    for row in [input.generation()]
        .into_iter()
        .chain(input.pair(0, 0))
        .chain(input.pair(1, 1))
    {
        assert_eq!(
            rpi.try_record(row, c.settings.clone()),
            crate::RpiDepthRecorderAdmission::Accepted
        );
    }
    rpi.close().unwrap();
    footprint(root);
    c
}

pub(super) fn footprint(root: &Path) -> (u64, usize) {
    fn walk(path: &Path, bytes: &mut u64, entries: &mut usize) {
        for entry in fs::read_dir(path).unwrap() {
            let entry = entry.unwrap();
            let metadata = fs::symlink_metadata(entry.path()).unwrap();
            assert!(!metadata.is_symlink(), "COHORT symlink refused");
            *entries += 1;
            if metadata.is_dir() {
                walk(&entry.path(), bytes, entries);
            } else {
                *bytes += metadata.len();
            }
        }
    }
    let (mut bytes, mut entries) = (0, 0);
    walk(root, &mut bytes, &mut entries);
    assert!(
        bytes <= 8 * 1024 * 1024 && entries <= 128,
        "COHORT footprint {bytes}/{entries}"
    );
    (bytes, entries)
}

fn oi_rows(c: &Capture, mark: TypedObservation) -> Vec<ObservationRecord> {
    let policy = OpenInterestPolicy {
        freshness_us: c.settings.candidate().open_interest_freshness_us,
        max_join_skew_us: c.settings.candidate().max_cross_source_skew_us,
        metric_window_us: c.settings.candidate().open_interest_poll_us,
    };
    let mut owner = OpenInterestReducer::new(policy).unwrap();
    let mark_at = mark.header.sample.receive_time_us;
    assert_eq!(
        owner.apply(mark, mark_at),
        v2_market_observation::OpenInterestApplyOutcome::Applied
    );
    [(1, 10.0), (2, 11.0)]
        .into_iter()
        .map(|(n, value)| {
            let at = mark_at + n * 10;
            let input = fact(
                c,
                SourceRoute::CurrentOpenInterest,
                n,
                at,
                ObservationPayload::CurrentOpenInterest {
                    open_interest_base: value,
                    requested_cadence_us: policy.metric_window_us,
                    observed_cadence_us: None,
                    rate_limited: false,
                },
            );
            let outcome = owner.apply(input, at);
            assert_eq!(
                outcome,
                v2_market_observation::OpenInterestApplyOutcome::Applied
            );
            let snapshot = owner.snapshot();
            assert_eq!(
                snapshot.marked_inputs.unwrap().mark,
                Some(mark.header.sample)
            );
            ObservationRecord::with_open_interest(
                input,
                [snapshot.relative_change, snapshot.marked_quote_amount],
                crate::OpenInterestRecordContext {
                    outcome,
                    freshness_us: policy.freshness_us,
                    max_join_skew_us: policy.max_join_skew_us,
                    metric_window_us: policy.metric_window_us,
                    relative_inputs: snapshot.relative_inputs,
                    marked_inputs: snapshot.marked_inputs,
                },
            )
            .with_input_context(crate::RecordedInputContext {
                recorded_at_us: at + 1,
                point: None,
                rpi: None,
                quality_application: None,
            })
        })
        .collect()
}

pub(super) fn history(c: &Capture) -> ObservationRecord {
    let mut input = fact(
        c,
        SourceRoute::HistoricalOpenInterest,
        1,
        P + 40,
        ObservationPayload::HistoricalOpenInterest {
            open_interest_compatibility_base: 10.0,
            provider_reported_value: 1000.0,
            provider_value_unit: ProviderReportedValueUnit::Unspecified,
            period: HistoricalOpenInterestPeriod::FiveMinutes,
            request_started_us: P + 1,
            request_sequence: 1,
            late_by_us: 40,
        },
    );
    input.header.sample.event_time_us = P;
    ObservationRecord::with_open_interest(
        input,
        [],
        crate::OpenInterestRecordContext {
            outcome: v2_market_observation::OpenInterestApplyOutcome::Ignored,
            freshness_us: c.settings.candidate().open_interest_freshness_us,
            max_join_skew_us: c.settings.candidate().max_cross_source_skew_us,
            metric_window_us: c.settings.candidate().open_interest_poll_us,
            relative_inputs: None,
            marked_inputs: None,
        },
    )
}
