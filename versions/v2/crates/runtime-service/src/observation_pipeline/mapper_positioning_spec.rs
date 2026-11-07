use super::*;
use v2_market_observation::positioning::GlobalAccountRatioDetails;
use v2_runtime_core::{FileSettingsRepository, SettingsCandidate, SettingsPort};

fn observation(settings: &SharedSettingsSnapshot) -> TypedObservation {
    let source = ObservationSourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::GlobalAccountRatio,
        IdentityProvenance::PayloadVerified,
        3,
        settings.revision(),
        settings.fingerprint(),
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::GlobalAccountRatio,
            ProviderSampleIdentity::new(source, 0, 1_000_000, 3_000_000).unwrap(),
            [],
        ),
        ObservationPayload::GlobalAccountRatioDetails(GlobalAccountRatioDetails {
            long_short_ratio: 2.5,
            long_account_fraction: 0.2,
            short_account_fraction: 0.4,
            period_us: 300_000_000,
            period_end_us: 1_000_000,
            request_started_us: 2_000_000,
            request_sequence: 7,
        }),
    )
}
fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.global_account_ratio_sampler = true;
    c.leverage = 3.0;
    c.observation_policy.global_account_ratio_stale_after_us = 700_000_000;
    SettingsPort::new().apply(c).unwrap()
}

#[test]
fn valid_global_fact_retains_the_exact_full_applied_settings_arc() {
    let settings = settings();
    let work = direct_work_item(observation(&settings), &settings).unwrap();
    assert!(std::sync::Arc::ptr_eq(&settings, &work.settings));
    assert_eq!(work.settings.candidate().leverage, 3.0);
    assert_eq!(
        work.settings
            .candidate()
            .observation_policy
            .global_account_ratio_stale_after_us,
        700_000_000
    );
}

#[test]
fn forged_global_values_clocks_origin_and_settings_are_refused_before_admission() {
    let settings = settings();
    let valid = observation(&settings);
    assert!(direct_work_item(valid, &settings).is_some());
    for case in 0..12 {
        let mut v = valid;
        match case {
            0 => v.header.sample.source.pair = PairIdentity::new("ETHUSDT").unwrap(),
            1 => v.header.sample.source.settings_revision += 1,
            2 => v.header.sample.source.settings_fingerprint ^= 1,
            3 => v.header.sample.provider_sequence = 7,
            4 => v.header.sample.source.route = SourceRoute::TopTraderAccountRatio,
            5 => v.header.sample.source.market_family = MarketFamily::Spot,
            6 => v.header.sample.source.provenance = IdentityProvenance::CompatibilityRoute,
            7 => v.header.sample.event_time_us += 1,
            8 => v.header.sample.receive_time_us = 999_999,
            9 => v.header.schema_version += 1,
            10 => {
                let ObservationPayload::GlobalAccountRatioDetails(ref mut p) = v.payload else {
                    unreachable!()
                };
                p.long_account_fraction = 1.1;
            }
            _ => {
                let ObservationPayload::GlobalAccountRatioDetails(ref mut p) = v.payload else {
                    unreachable!()
                };
                p.long_short_ratio = f64::NAN;
            }
        }
        assert!(direct_work_item(v, &settings).is_none(), "case{case}");
    }
}

#[test]
fn legacy_reserved_flag_requires_explicit_closed_apply_before_global_admission() {
    const OLD: &str = "V2|7|41|16820635074682633096|1700000000123456|original-author|original-reason|BTCUSDT|10000|1|10000|600000000|0.01|0.25|5|5|10|0|1|0|0|5|3000000|1|0|0|8|250000|0,1|0,1,2,3|0,1|5000000|3000000|3000000|15000000|5000000|1000000|institutional-public-v1|1|4096|10000|64|fnv1a64-v1|1|0|0|0|0|0|1|1|1|0|1|8192|512|128|128|32|64|65536";
    struct File(std::path::PathBuf);
    impl Drop for File {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let path = std::env::temp_dir().join(format!(
        "v2-f1-legacy-admission-{}-{}.settings",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .unwrap();
    let owned = File(path);
    std::io::Write::write_all(&mut file, OLD.as_bytes()).unwrap();
    drop(file);
    let port = SettingsPort::new();
    let old = port
        .restore(&FileSettingsRepository::new(&owned.0))
        .unwrap()
        .unwrap();
    assert!(
        old.candidate()
            .observation_policy
            .global_account_ratio_sampler
    );
    assert!(direct_work_item(observation(&old), &old).is_none());
    let migrated = port.apply(old.candidate().clone()).unwrap();
    assert!(direct_work_item(observation(&migrated), &migrated).is_some());
}
