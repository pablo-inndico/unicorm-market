use super::*;
use crate::combined::{
    SemanticDivergenceOrder as Order, SemanticReplayLocation as Location,
    SemanticReplayStage as Stage,
};
use crate::observation::{
    HistoricalOpenInterestDisposition, HistoricalReplayAudit, LocalReplayOrigin as Origin,
    replay_open_interest_located,
};

#[test]
fn reference_origin_is_physical_while_legacy_path_keeps_sorted_rank() {
    let c = Capture::new();
    let first = reference(&c);
    let mut second = first.clone();
    second
        .reference
        .as_mut()
        .unwrap()
        .admission
        .admission_ordinal = 2;
    second
        .reference
        .as_mut()
        .unwrap()
        .admission
        .admission_time_us = 111;
    let rows = [second, first];
    let error = crate::observation::replay_reference_located(&rows, None).unwrap_err();
    assert_eq!(
        error.error,
        crate::replay_reference_records(&rows).unwrap_err()
    );
    assert!(error.error.first_divergent_input.contains("row-1"));
    assert_eq!(error.origin, Some(Origin::Record(0)));
}

#[test]
fn oi_error_retains_physical_row_across_receive_sort() {
    let c = Capture::new();
    let mut rows = clock_spec::oi_rows(&c);
    rows[1].metrics[0].value = Some(777.0);
    rows.swap(0, 1);
    let error = replay_open_interest_located(&rows, HistoricalReplayAudit::default(), 120, false)
        .unwrap_err();
    assert_eq!(
        error.error,
        crate::replay_open_interest_records(&rows).unwrap_err()
    );
    assert_eq!(error.origin, Some(Origin::Record(0)));
}

#[test]
fn liquidation_error_retains_physical_row_across_local_ordinal_sort() {
    let c = Capture::new();
    let first = liquidation(&c);
    let mut second = first.clone();
    second.liquidation.as_mut().unwrap().ordinal = 2;
    second.liquidation.as_mut().unwrap().result.sides[1].notional = Some(777.0);
    let rows = [second, first];
    let error =
        crate::observation::replay_liquidation_records_located(&rows, &c.settings).unwrap_err();
    assert_eq!(
        error.error,
        crate::replay_liquidation_records(&rows, &c.settings).unwrap_err()
    );
    assert_eq!(error.origin, Some(Origin::Record(0)));
}

fn disposition(c: &Capture, at: u64, kind: u16) -> HistoricalOpenInterestDisposition {
    HistoricalOpenInterestDisposition {
        schema_version: 1,
        kind_code: kind,
        pair: "BTCUSDT".into(),
        period: "5m".into(),
        period_end_us: 1,
        open_interest_bits: 10_f64.to_bits(),
        provider_value_bits: 20_f64.to_bits(),
        source_generation: 1,
        request_sequence: 1,
        source_revision: c.settings.revision(),
        source_fingerprint: c.settings.fingerprint(),
        receive_time_us: at,
    }
}

#[test]
fn historical_disposition_and_future_loss_get_distinct_typed_origins() {
    let c = Capture::new();
    let rows = clock_spec::oi_rows(&c);
    let audit = HistoricalReplayAudit {
        dispositions: vec![disposition(&c, 120, 999)],
        ..Default::default()
    };
    let error = replay_open_interest_located(&rows, audit, 130, false).unwrap_err();
    assert_eq!(error.origin, Some(Origin::HistoricalDisposition(0)));
    for loss in [false, true] {
        let mut audit = HistoricalReplayAudit::default();
        if loss {
            audit
                .losses
                .push(crate::ObservationLossLineage::legacy(1, 9, 140, 150));
        } else {
            audit.dispositions.push(disposition(&c, 150, 1));
        }
        let error = replay_open_interest_located(&rows, audit, 130, true).unwrap_err();
        assert_eq!(
            error.origin,
            Some(if loss {
                Origin::Loss(0)
            } else {
                Origin::HistoricalDisposition(0)
            })
        );
    }
}

#[test]
fn combined_reports_first_reference_failure_using_capture_location_not_error_text() {
    let mut c = Capture::new();
    let mut row = reference(&c);
    row.reference.as_mut().unwrap().stale_after_us += 1;
    c.record(row);
    let mut row = liquidation(&c);
    row.liquidation.as_mut().unwrap().result.sides[1].notional = Some(777.0);
    c.record(row);
    c.close();
    let result = c.replay(Request::default()).unwrap();
    assert_eq!(result.diagnostics.divergences.len(), 2);
    assert_eq!(
        result.diagnostics.order,
        Order::First {
            divergence_index: 0
        }
    );
    let first = &result.diagnostics.divergences[0];
    assert_eq!(first.stage, Stage::Reference);
    assert_eq!(
        first.location,
        Some(Location::Observation {
            family: ObservationFamily::ReferencePrice,
            record_index: 0
        })
    );
    assert_eq!(first.causal_key.unwrap().0, 100);
}

#[test]
fn combined_liquidation_tail_loss_keeps_its_actual_loss_index() {
    let mut c = Capture::new();
    c.record(liquidation(&c));
    c.loss(ObservationFamily::ForcedLiquidation, 2_000);
    c.close();
    let result = c.replay(Request::default()).unwrap();
    assert_eq!(
        result.diagnostics.order,
        Order::First {
            divergence_index: 0
        }
    );
    assert_eq!(
        result.diagnostics.divergences[0].location,
        Some(Location::ObservationLoss {
            family: ObservationFamily::ForcedLiquidation,
            loss_index: 0
        })
    );
    assert_eq!(
        result.diagnostics.divergences[0].causal_key.unwrap().0,
        2_000
    );
}

#[test]
fn every_positioning_dispatch_maps_its_engine_error_to_the_actual_capture() {
    use v2_market_observation::positioning::{
        GlobalAccountRatioDetails,
        state::GlobalAccountState,
        top_account::{TopTraderAccountRatioDetails, state::TopTraderAccountState},
        top_position::{TopTraderPositionRatioDetails, state::TopTraderPositionState},
    };
    macro_rules! check {
        ($state:ident, $family:ident, $details:ident, $long:ident, $short:ident,
            $constructor:ident, $context:ident, $project:path, $stage:ident) => {{
            let mut c = Capture::new();
            let mut owner = $state::new(c.settings.clone());
            for (n, ratio) in [(1, 1.0), (2, 3.0)] {
                let end = n * 300_000_000;
                let source = SourceIdentity::new(
                    VenueId::Binance,
                    MarketFamily::UsdM,
                    PairIdentity::new("BTCUSDT").unwrap(),
                    SourceRoute::$family,
                    IdentityProvenance::PayloadVerified,
                    1,
                    c.settings.revision(),
                    c.settings.fingerprint(),
                );
                let input = Observation::new(
                    ObservationHeader::new(
                        DataClass::ProviderAggregateSample,
                        ObservationFamily::$family,
                        ProviderSampleIdentity::new(source, 0, end, end + 10).unwrap(),
                        [],
                    ),
                    ObservationPayload::$details($details {
                        long_short_ratio: ratio,
                        $long: 0.4,
                        $short: 0.6,
                        period_us: 300_000_000,
                        period_end_us: end,
                        request_started_us: end + 1,
                        request_sequence: n,
                    }),
                );
                assert!(owner.apply($project(input).unwrap(), &c.settings, end + 20));
                let change = owner.change_snapshot(end + 20).unwrap();
                let mut metric = change.as_metric();
                if n == 2 {
                    metric.value = Some(777.0);
                }
                c.record(ObservationRecord::$constructor(
                    input,
                    metric,
                    crate::$context {
                        application_ordinal: change.application_ordinal.unwrap(),
                        admitted_at_us: end + 20,
                    },
                ));
            }
            c.close();
            let result = c.replay(Request::default()).unwrap();
            assert_single(&result, Stage::$stage, ObservationFamily::$family, 1);
        }};
    }
    check!(
        GlobalAccountState,
        GlobalAccountRatio,
        GlobalAccountRatioDetails,
        long_account_fraction,
        short_account_fraction,
        with_global_account,
        GlobalAccountRecordContext,
        Some,
        GlobalAccount
    );
    check!(
        TopTraderAccountState,
        TopTraderAccountRatio,
        TopTraderAccountRatioDetails,
        long_account_fraction,
        short_account_fraction,
        with_top_account,
        TopTraderAccountRecordContext,
        v2_market_observation::positioning::top_account::from_typed_observation,
        TopAccount
    );
    check!(
        TopTraderPositionState,
        TopTraderPositionRatio,
        TopTraderPositionRatioDetails,
        long_position_fraction,
        short_position_fraction,
        with_top_position,
        TopTraderPositionRecordContext,
        v2_market_observation::positioning::top_position::from_typed_observation,
        TopPosition
    );
}

#[test]
fn combined_oi_maps_the_replay_input_back_to_its_own_family_row() {
    let mut c = Capture::new();
    let mut rows = clock_spec::oi_rows(&c);
    rows[1].metrics[0].value = Some(777.0);
    for row in rows {
        assert_eq!(
            c.recorder.as_ref().unwrap().try_record_open_interest(
                row.observation,
                row.metrics,
                *row.open_interest.unwrap(),
                c.settings.clone()
            ),
            ObservationAdmission::Accepted
        );
    }
    c.close();
    let result = c.replay(Request::default()).unwrap();
    assert_single(
        &result,
        Stage::OpenInterest,
        ObservationFamily::CurrentOpenInterest,
        1,
    );
}
