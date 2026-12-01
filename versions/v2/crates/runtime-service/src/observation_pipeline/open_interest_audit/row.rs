use v2_market_dataset::{
    HistoricalOpenInterestDisposition, HistoricalOpenInterestLossTuple, ObservationLossCause,
    ObservationLossLineage,
};

pub(crate) fn settings_mismatch_from_row(
    row: &v2_market_data_binance::HistoricalOpenInterestRow,
) -> Option<(HistoricalOpenInterestDisposition, ObservationLossLineage)> {
    if row.symbol.is_empty()
        || row.period != "5m"
        || row.source_revision == 0
        || row.sampler_generation == 0
        || row.request_sequence == 0
        || row.period_end_us == 0
        || row.received_at_us == 0
        || !row.open_interest_compatibility_base.is_finite()
        || row.open_interest_compatibility_base < 0.0
        || !row.provider_reported_value.is_finite()
        || row.provider_reported_value < 0.0
    {
        return None;
    }
    let tuple = HistoricalOpenInterestLossTuple {
        pair: row.symbol.clone(),
        period: row.period.clone(),
        period_end_us: row.period_end_us,
        open_interest_bits: row.open_interest_compatibility_base.to_bits(),
        provider_value_bits: row.provider_reported_value.to_bits(),
        source_revision: row.source_revision,
        source_fingerprint: row.source_fingerprint,
    };
    Some((
        HistoricalOpenInterestDisposition {
            schema_version: 1,
            kind_code: 4,
            pair: tuple.pair.clone(),
            period: tuple.period.clone(),
            period_end_us: tuple.period_end_us,
            open_interest_bits: tuple.open_interest_bits,
            provider_value_bits: tuple.provider_value_bits,
            source_generation: row.sampler_generation,
            request_sequence: row.request_sequence,
            source_revision: row.source_revision,
            source_fingerprint: row.source_fingerprint,
            receive_time_us: row.received_at_us,
        },
        ObservationLossLineage {
            source_scope: None,
            lineage_schema_version: 2,
            cause_code: ObservationLossCause::SettingsMismatch as u16,
            source_generation: row.sampler_generation,
            provider_sequence: row.period_end_us,
            event_time_us: row.period_end_us,
            receive_time_us: row.received_at_us,
            historical_tuple: Some(Box::new(tuple)),
        },
    ))
}
