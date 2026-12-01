//! Existing publication owner; numeric reducers remain upstream.
use super::*;

pub(in crate::observation_pipeline) fn publish_snapshot(
    cache: &ObservationCache,
    ingress: &ObservationIngress,
    recorder: Option<&ObservationRecorderSet>,
    recorder_state: LinkedRecorderState,
    settings: &SharedSettingsSnapshot,
    state: ObservationSnapshotState<'_>,
) -> bool {
    let published_at_us = crate::now_us();
    let ingress = ingress.snapshot();
    let points = super::point_authority::qualify(&state, &ingress, settings, published_at_us);
    let mut published = state.families.to_vec();
    let mut top_account = state.top_account;
    let mut top_position = state.top_position;
    let mut positioning = (state.global_account, state.global_account_change, None);
    for family in &mut published {
        let Some(telemetry) = ingress.family(family.family) else {
            continue;
        };
        apply_ingress_telemetry(
            family,
            telemetry,
            published_at_us,
            ingress.trade_currency.is_none(),
        );
        apply_recorder_telemetry(family, recorder, recorder_state, settings);
        positioning_change::apply_publication(&mut positioning, family, telemetry);
    }
    super::super::top_account_status::publish(&mut top_account, &mut published, &ingress);
    super::super::top_position_status::publish(&mut top_position, &mut published, &ingress);
    let history_dataset = state
        .open_interest
        .as_ref()
        .map(|_| HistoricalDatasetMetadata::observe(settings, recorder, recorder_state));
    // Retain the original read order and capture each actual gate only once.
    let public_trades = state
        .public_trades
        .map(|facts| Box::new(facts.snapshot(&ingress, published_at_us)));
    let market_transport = Some(Box::new(
        v2_market_observation::MarketTransportSnapshot::from_coherent_epochs(
            ingress.market.map(|read| read.0),
        ),
    ));
    let (metrics, trade_gate) = authority::metrics_with_qualification(
        state.metrics,
        state.rpi_fact,
        &ingress,
        published_at_us,
    );
    let (reference, reference_gate) = authority::reference_with_qualification(
        state.reference,
        state.reference_witness,
        &ingress,
        settings,
        points.reference_current,
        published_at_us,
    );
    let (open_interest, oi_gate) = authority::open_interest_with_qualification(
        state.open_interest,
        points.oi_relative,
        points.oi_marked,
        points.oi_quality_blocked,
    );
    let qualification = v2_market_observation::PublicationQualificationSnapshot {
        schema_version: v2_market_observation::PUBLICATION_QUALIFICATION_SCHEMA,
        data_class: v2_market_observation::DataClass::QualityMetadata,
        reference: reference_gate,
        open_interest: oi_gate,
        executed_trade: Some(trade_gate),
    };
    cache.publish_with_metadata(
        Arc::new(ObservationSnapshot {
            publication_qualification: Some(Box::new(qualification)),
            public_trades,
            market_transport,
            point_currency: Some(points.quality),
            schema_version: v2_market_observation::OBSERVATION_SCHEMA_VERSION,
            settings_revision: settings.revision(),
            settings_fingerprint: settings.fingerprint(),
            published_at_us,
            families: published.into_boxed_slice(),
            metrics,
            reference,
            open_interest,
            liquidation: super::super::physical_transport::qualify_liquidation(
                state.liquidation,
                &ingress,
                settings,
            ),
            top_account,
            top_position,
            global_account: positioning.0,
            global_account_change: positioning.1,
            global_account_publication_gate: positioning.2,
        }),
        history_dataset,
    )
}
