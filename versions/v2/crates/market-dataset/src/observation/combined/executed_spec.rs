use super::*;
use crate::observation::{
    ObservationLossLineage, ObservationLossSource, ObservationRecord, RecordedInputContext,
    RecordedRpiContext, RecordedRpiOutcome,
};
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

#[path = "located_spec.rs"]
mod located_spec;

fn fixture(count: u64) -> (SharedSettingsSnapshot, ObservationFamilyCapture) {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.executed_trade_bridge = true;
    c.observation_policy.high_rate_queue_capacity = 1;
    let settings = SettingsPort::new().apply(c).unwrap();
    let window = settings.operation_profile().policy.fast_window_us;
    let mut reducer = RpiExecutedReducer::new(window, 32).unwrap();
    let mut data = ObservationFamilyCapture::default();
    for sequence in 1..=count {
        let source = SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").unwrap(),
            SourceRoute::FuturesPublicTrade,
            IdentityProvenance::PayloadVerified,
            7,
            settings.revision(),
            settings.fingerprint(),
        );
        let sample =
            ProviderSampleIdentity::new(source, sequence, sequence * 10, sequence * 10 + 1)
                .unwrap();
        let observation = Observation::new(
            ObservationHeader::new(
                DataClass::DirectMarketEvent,
                ObservationFamily::ExecutedTrade,
                sample,
                [],
            ),
            ObservationPayload::ExecutedTradeRpi {
                side: TradeSide::Buy,
                buyer_is_maker: false,
                price: 100.0,
                total_quantity: 4.0,
                non_rpi_quantity: Some(3.0),
            },
        );
        let outcome = reducer.apply(RpiExecutedTrade {
            sequence,
            receive_time_us: sample.receive_time_us,
            total_quantity: 4.0,
            non_rpi_quantity: Some(3.0),
        });
        let snapshot = reducer.snapshot();
        let context = RecordedRpiContext {
            window_us: window,
            capacity: 32,
            application_ordinal: Some(sequence),
            quantity_formula: snapshot.quantity.identity.formula,
            share_formula: snapshot.share.identity.formula,
            outcome: if outcome == RpiReducerOutcome::Applied {
                RecordedRpiOutcome::Applied
            } else {
                RecordedRpiOutcome::AppliedOverflow
            },
        };
        data.records.push(
            ObservationRecord::with_metrics(observation, [snapshot.quantity, snapshot.share])
                .with_input_context(RecordedInputContext {
                    recorded_at_us: sample.receive_time_us + 1,
                    point: None,
                    rpi: Some(context),
                    quality_application: None,
                }),
        );
    }
    (settings, data)
}

#[test]
fn exact_policy_and_ordinals_reconstruct_arithmetic_including_capacity_loss() {
    let (settings, data) = fixture(33);
    let O::Reconstructed(result) = reconstruct(&data, &settings) else {
        panic!("actual reducer evidence must be recomputed")
    };
    assert_eq!(result.application_ordinal, 33);
    assert_eq!(result.latest.quantity, data.records[32].metrics[0]);
    assert_eq!(result.latest.share, data.records[32].metrics[1]);
    assert_eq!(result.latest.retained_samples, 32);
    assert_eq!(
        result.last_input,
        data.records[32].observation.header.sample
    );
}

#[test]
fn finite_metric_outcome_and_policy_tampering_have_an_input_path() {
    for mode in 0..4 {
        let (settings, mut data) = fixture(2);
        let row = &mut data.records[1];
        let context = row.input_context.as_mut().unwrap().rpi.as_mut().unwrap();
        match mode {
            0 => row.metrics[0].value = Some(777.0),
            1 => context.capacity += 1,
            2 => context.quantity_formula = FormulaId::RpiExecutedShareV1,
            _ => context.outcome = RecordedRpiOutcome::AppliedOverflow,
        }
        let O::Diverged(error) = reconstruct(&data, &settings) else {
            panic!("tamper accepted: mode={mode}")
        };
        assert!(
            error
                .first_divergent_input
                .contains("executed-trade/generation-7/ordinal-2/"),
            "{error:?}"
        );
    }
}

#[test]
fn missing_prefix_and_unknown_restore_never_install_recorded_totals() {
    for unknown in [false, true] {
        let (settings, mut data) = fixture(2);
        data.records.remove(0);
        if unknown {
            data.records[0]
                .input_context
                .as_mut()
                .unwrap()
                .rpi
                .as_mut()
                .unwrap()
                .application_ordinal = None;
        }
        assert_eq!(
            reconstruct(&data, &settings),
            O::RecordedOnly(L::MissingColdPrefix)
        );
    }
}

#[test]
fn old_context_free_rows_stay_raw_and_unverified() {
    let (settings, mut data) = fixture(1);
    data.records[0].input_context = None;
    let original = data.clone();
    assert_eq!(
        reconstruct(&data, &settings),
        O::RecordedOnly(L::MissingReducerContext)
    );
    assert_eq!(data, original);
}

#[test]
fn loss_scope_keeps_coin_m_independent_and_unknown_losses_conservative() {
    let (settings, mut data) = fixture(2);
    let mut input = data.records[0].observation;
    input.header.sample.source.market_family = MarketFamily::CoinM;
    let scope = ObservationLossSource::from_observation(input).unwrap();
    data.losses
        .push(ObservationLossLineage::legacy(7, 1, 10, 11).with_source_scope(scope));
    assert!(matches!(reconstruct(&data, &settings), O::Reconstructed(_)));
    data.losses[0].source_scope = None;
    data.losses[0].lineage_schema_version = 0;
    assert_eq!(
        reconstruct(&data, &settings),
        O::RecordedOnly(L::UnresolvedLossScope)
    );
}

#[test]
fn disabled_owner_policy_cannot_certify_a_claimed_application() {
    let (settings, mut data) = fixture(1);
    let mut candidate = settings.candidate().clone();
    candidate.observation_policy.executed_trade_bridge = false;
    let disabled = SettingsPort::new().apply(candidate).unwrap();
    for row in &mut data.records {
        row.observation.header.sample.source.settings_revision = disabled.revision();
        row.observation.header.sample.source.settings_fingerprint = disabled.fingerprint();
    }
    let O::Diverged(error) = reconstruct(&data, &disabled) else {
        panic!("disabled owner cannot have applied an input")
    };
    assert!(error.first_divergent_input.ends_with("/Settings"));
}
