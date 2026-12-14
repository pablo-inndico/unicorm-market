use super::*;

mod enums;
mod slice_c;
use enums::*;

impl SettingsSnapshot {
    pub(crate) fn serialize(&self) -> String {
        let subscriptions = self
            .candidate
            .subscriptions
            .iter()
            .map(|subscription| (*subscription as u8).to_string())
            .collect::<Vec<_>>()
            .join(",");
        let mut fields = vec![
            "V2".to_owned(),
            self.schema_version.to_string(),
            self.revision.to_string(),
            self.fingerprint.to_string(),
            self.timestamp_us.to_string(),
            self.author.clone(),
            self.reason.clone(),
            self.candidate.pair().as_str().to_owned(),
            self.candidate.starting_capital_quote.to_string(),
            self.candidate.leverage.to_string(),
            self.candidate.max_notional_quote.to_string(),
            self.candidate.operation_horizon_us.to_string(),
            self.candidate.per_trade_loss_fraction.to_string(),
            self.candidate.max_exposure_fraction.to_string(),
            self.candidate.entry_fee_bps.to_string(),
            self.candidate.exit_fee_bps.to_string(),
            self.candidate.max_spread_bps.to_string(),
            self.candidate.minimum_expected_utility_bps.to_string(),
            self.candidate.max_concurrent_positions.to_string(),
            (self.candidate.margin_mode as u8).to_string(),
            (self.candidate.kill_switch as u8).to_string(),
            self.candidate.book_depth.levels().to_string(),
            self.candidate.stale_after_us.to_string(),
            (self.candidate.missing_data_policy as u8).to_string(),
            (self.candidate.disagreement_policy as u8).to_string(),
            (self.candidate.book_gap_policy as u8).to_string(),
            self.candidate.reconnect_limit.to_string(),
            self.candidate.recovery_backoff_us.to_string(),
            subscriptions,
            self.candidate
                .futures_evidence_subscriptions
                .iter()
                .map(|value| (*value as u8).to_string())
                .collect::<Vec<_>>()
                .join(","),
            self.candidate
                .spot_evidence_subscriptions
                .iter()
                .map(|value| (*value as u8).to_string())
                .collect::<Vec<_>>()
                .join(","),
            self.candidate.open_interest_poll_us.to_string(),
            self.candidate.futures_freshness_us.to_string(),
            self.candidate.spot_freshness_us.to_string(),
            self.candidate.open_interest_freshness_us.to_string(),
            self.candidate.liquidation_freshness_us.to_string(),
            self.candidate.max_cross_source_skew_us.to_string(),
            self.candidate.evidence_set_version.clone(),
            u8::from(self.candidate.dataset_policy.enabled).to_string(),
            self.candidate.dataset_policy.queue_capacity.to_string(),
            self.candidate.dataset_policy.segment_rows.to_string(),
            self.candidate.dataset_policy.retention_segments.to_string(),
        ];
        if matches!(
            self.schema_version,
            SETTINGS_SCHEMA_VERSION_V7
                | SETTINGS_SCHEMA_VERSION_V8
                | positioning::SCHEMA_VERSION
                | book_analysis::SCHEMA_VERSION
                | adaptive_model::SCHEMA_VERSION
        ) {
            fields.push(if self.schema_version == SETTINGS_SCHEMA_VERSION_V8 {
                fingerprint::V8_HASH_ALGORITHM.to_owned()
            } else {
                fingerprint::V7_HASH_ALGORITHM.to_owned()
            });
            fields.extend(fingerprint::policy_fields(&self.candidate));
            if matches!(
                self.schema_version,
                SETTINGS_SCHEMA_VERSION_V8
                    | positioning::SCHEMA_VERSION
                    | book_analysis::SCHEMA_VERSION
                    | adaptive_model::SCHEMA_VERSION
            ) {
                slice_c::append(&mut fields, &self.candidate);
            }
        }
        if matches!(
            self.schema_version,
            positioning::SCHEMA_VERSION
                | book_analysis::SCHEMA_VERSION
                | adaptive_model::SCHEMA_VERSION
        ) {
            fields.extend(positioning::fields(&self.candidate));
        }
        if matches!(
            self.schema_version,
            book_analysis::SCHEMA_VERSION | adaptive_model::SCHEMA_VERSION
        ) {
            fields.extend(book_analysis::fields(&self.candidate));
        }
        if self.schema_version == adaptive_model::SCHEMA_VERSION {
            fields.extend(adaptive_model::fields(&self.candidate));
        }
        fields.join("|")
    }

    /// Verify a saved snapshot in memory, without restoring or migrating runtime settings.
    ///
    /// # Errors
    /// Rejects invalid records and records whose identity requires a migration.
    pub fn decode_saved(value: &str) -> Result<Self, SettingsError> {
        let snapshot = Self::deserialize(value)?;
        if snapshot.legacy_migration_pending {
            return Err(SettingsError::UnsupportedSchema);
        }
        Ok(snapshot)
    }

    pub(crate) fn deserialize(value: &str) -> Result<Self, SettingsError> {
        let fields = value.split('|').collect::<Vec<_>>();
        if fields.len() == 42 && fields[0] == "V2" && fields[1] == "5" {
            return legacy_v5::deserialize(&fields);
        }
        if fields.len() == 42 && fields[0] == "V2" && fields[1] == "6" {
            return decode_current(&fields, SETTINGS_SCHEMA_VERSION);
        }
        if fields.len() == 61 && fields[0] == "V2" && fields[1] == "7" {
            if fields[42] != fingerprint::V7_HASH_ALGORITHM {
                return Err(SettingsError::UnsupportedSchema);
            }
            return decode_current(&fields, SETTINGS_SCHEMA_VERSION_V7);
        }
        if fields.len() == 67 && fields[0] == "V2" && fields[1] == "8" {
            if fields[42] != fingerprint::V8_HASH_ALGORITHM {
                return Err(SettingsError::UnsupportedSchema);
            }
            return decode_current(&fields, SETTINGS_SCHEMA_VERSION_V8);
        }
        if fields.len() == 73 && fields[0] == "V2" && fields[1] == "9" {
            if fields[42] != fingerprint::V8_HASH_ALGORITHM {
                return Err(SettingsError::UnsupportedSchema);
            }
            return decode_current(&fields, positioning::SCHEMA_VERSION);
        }
        if fields.len() == 80 && fields[0] == "V2" && fields[1] == "10" {
            if fields[42] != fingerprint::V8_HASH_ALGORITHM {
                return Err(SettingsError::UnsupportedSchema);
            }
            return decode_current(&fields, book_analysis::SCHEMA_VERSION);
        }
        if fields.len() == 84 && fields[0] == "V2" && fields[1] == "11" {
            if fields[42] != fingerprint::V8_HASH_ALGORITHM {
                return Err(SettingsError::UnsupportedSchema);
            }
            return decode_current(&fields, adaptive_model::SCHEMA_VERSION);
        }
        if fields.first() == Some(&"V2")
            && matches!(fields.get(1), Some(&"2") | Some(&"3") | Some(&"4"))
        {
            return Err(SettingsError::CorruptRecord);
        }
        Err(SettingsError::UnsupportedSchema)
    }
}

fn decode_current(fields: &[&str], schema_version: u32) -> Result<SettingsSnapshot, SettingsError> {
    let u64_at = |index: usize| {
        fields[index]
            .parse::<u64>()
            .map_err(|_| SettingsError::CorruptRecord)
    };
    let f64_at = |index: usize| {
        fields[index]
            .parse::<f64>()
            .map_err(|_| SettingsError::CorruptRecord)
    };
    let candidate = SettingsCandidate {
        pair: CurrencyPair::parse(fields[7])?,
        venue: Venue::BinanceFutures,
        market_type: MarketType::UsdtMarginedPerpetual,
        execution_mode: ExecutionMode::Shadow,
        starting_capital_quote: f64_at(8)?,
        margin_mode: enum_value(fields[19], MarginMode::Isolated, MarginMode::Cross)?,
        leverage: f64_at(9)?,
        max_notional_quote: f64_at(10)?,
        max_concurrent_positions: u64_at(18)?
            .try_into()
            .map_err(|_| SettingsError::CorruptRecord)?,
        operation_horizon_us: u64_at(11)?,
        per_trade_loss_fraction: f64_at(12)?,
        max_exposure_fraction: f64_at(13)?,
        entry_fee_bps: f64_at(14)?,
        exit_fee_bps: f64_at(15)?,
        max_spread_bps: f64_at(16)?,
        minimum_expected_utility_bps: f64_at(17)?,
        kill_switch: kill_switch(fields[20])?,
        subscriptions: subscriptions(fields[28])?,
        book_depth: book_depth(fields[21])?,
        stale_after_us: u64_at(22)?,
        missing_data_policy: missing_policy(fields[23])?,
        disagreement_policy: disagreement_policy(fields[24])?,
        book_gap_policy: gap_policy(fields[25])?,
        reconnect_limit: u64_at(26)?
            .try_into()
            .map_err(|_| SettingsError::CorruptRecord)?,
        recovery_backoff_us: u64_at(27)?,
        futures_evidence_subscriptions: futures_subscriptions(fields[29])?,
        spot_evidence_subscriptions: spot_subscriptions(fields[30])?,
        open_interest_poll_us: u64_at(31)?,
        futures_freshness_us: u64_at(32)?,
        spot_freshness_us: u64_at(33)?,
        open_interest_freshness_us: u64_at(34)?,
        liquidation_freshness_us: u64_at(35)?,
        max_cross_source_skew_us: u64_at(36)?,
        evidence_set_version: fields[37].to_owned(),
        dataset_policy: DatasetPolicy {
            enabled: match fields[38] {
                "0" => false,
                "1" => true,
                _ => return Err(SettingsError::CorruptRecord),
            },
            queue_capacity: narrow(u64_at(39)?)?,
            segment_rows: narrow(u64_at(40)?)?,
            retention_segments: narrow(u64_at(41)?)?,
        },
        book_analysis: book_analysis::decode(fields, schema_version)?,
        adaptive_model: adaptive_model::decode(fields, schema_version)?,
        observation_policy: if schema_version == SETTINGS_SCHEMA_VERSION {
            ObservationPolicy::disabled()
        } else {
            decode_observation_policy(fields, schema_version, &u64_at)?
        },
    };
    candidate.validate()?;
    let revision = u64_at(2)?;
    let fingerprint = u64_at(3)?;
    if fingerprint != SettingsSnapshot::hash_for_schema(&candidate, schema_version)? {
        return Err(SettingsError::CorruptRecord);
    }
    Ok(SettingsSnapshot {
        legacy_migration_pending: false,
        revision,
        fingerprint,
        schema_version,
        author: fields[5].to_owned(),
        reason: fields[6].to_owned(),
        timestamp_us: u64_at(4)?,
        candidate,
    })
}

fn decode_observation_policy(
    fields: &[&str],
    schema_version: u32,
    u64_at: &impl Fn(usize) -> Result<u64, SettingsError>,
) -> Result<ObservationPolicy, SettingsError> {
    let boolean = |index| match fields[index] {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(SettingsError::CorruptRecord),
    };
    let slice_c = slice_c::decode(fields, schema_version)?;
    let positioning = positioning::decode(fields, schema_version)?;
    Ok(ObservationPolicy {
        executed_trade_bridge: boolean(43)?,
        rpi_depth_source: boolean(44)?,
        reference_price_bridge: boolean(45)?,
        forced_liquidation_bridge: boolean(46)?,
        current_open_interest_bridge: boolean(47)?,
        historical_open_interest_sampler: boolean(48)?,
        global_account_ratio_sampler: boolean(49)?,
        top_trader_account_ratio_sampler: boolean(50)?,
        top_trader_position_ratio_sampler: boolean(51)?,
        companion_recording_enabled: boolean(52)?,
        operator_appendix_enabled: boolean(53)?,
        high_rate_queue_capacity: narrow(u64_at(54)?)?,
        depth_queue_capacity: narrow(u64_at(55)?)?,
        reference_queue_capacity: narrow(u64_at(56)?)?,
        liquidation_queue_capacity: narrow(u64_at(57)?)?,
        sampled_queue_capacity: narrow(u64_at(58)?)?,
        loss_lineage_capacity: narrow(u64_at(59)?)?,
        max_operator_appendix_bytes: narrow(u64_at(60)?)?,
        funding_policy_sampler_enabled: slice_c.funding_enabled,
        provider_basis_sampler_enabled: slice_c.basis_enabled,
        funding_policy_poll_us: slice_c.funding_poll_us,
        funding_policy_stale_after_us: slice_c.funding_stale_us,
        provider_basis_poll_us: slice_c.basis_poll_us,
        provider_basis_stale_after_us: slice_c.basis_stale_us,
        global_account_ratio_poll_us: positioning[0],
        global_account_ratio_stale_after_us: positioning[1],
        top_trader_account_ratio_poll_us: positioning[2],
        top_trader_account_ratio_stale_after_us: positioning[3],
        top_trader_position_ratio_poll_us: positioning[4],
        top_trader_position_ratio_stale_after_us: positioning[5],
    })
}

fn subscriptions(value: &str) -> Result<Vec<MarketSubscription>, SettingsError> {
    value
        .split(',')
        .map(|value| match value {
            "0" => Ok(MarketSubscription::Trades),
            "1" => Ok(MarketSubscription::Depth),
            "2" => Ok(MarketSubscription::MarkPrice),
            "3" => Ok(MarketSubscription::Funding),
            "4" => Ok(MarketSubscription::OpenInterest),
            _ => Err(SettingsError::CorruptRecord),
        })
        .collect()
}
