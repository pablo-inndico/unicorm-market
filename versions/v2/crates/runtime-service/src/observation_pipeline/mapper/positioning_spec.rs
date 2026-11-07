use super::*;
use v2_market_observation::LimitationSet;
use v2_market_observation::positioning::quality::{
    GlobalAccountQuality, GlobalAccountQualityKind as K,
};
use v2_runtime_core::{FileSettingsRepository, SettingsCandidate, SettingsPort};
fn quality(settings: &SharedSettingsSnapshot, kind: K) -> TypedObservation {
    let q = GlobalAccountQuality {
        assessment_sequence: 1,
        assessed_at_us: 3_000_000,
        kind,
        request_sequence: None,
        request_started_us: None,
        received_at_us: None,
        period_end_us: None,
        unknown_lineage_overflows: 0,
        sampler_reason: None,
        telemetry: None,
    };
    let source = ObservationSourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::GlobalAccountRatio,
        IdentityProvenance::RouteConfigured,
        3,
        settings.revision(),
        settings.fingerprint(),
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::QualityMetadata,
            ObservationFamily::GlobalAccountRatio,
            ProviderSampleIdentity::new(source, 0, q.assessed_at_us, q.assessed_at_us).unwrap(),
            q.limitations().iter(),
        ),
        ObservationPayload::GlobalAccountQuality(q),
    )
}
fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.global_account_ratio_sampler = true;
    c.leverage = 3.0;
    SettingsPort::new().apply(c).unwrap()
}
#[test]
fn quality_admission_retains_the_original_complete_settings_arc() {
    let s = settings();
    let work = super::super::direct_work_item(quality(&s, K::Starting), &s).unwrap();
    assert!(std::sync::Arc::ptr_eq(&work.settings, &s));
    assert_eq!(work.settings.candidate().leverage, 3.0);
}
#[test]
fn legacy_positioning_admits_only_explicit_upgrade_required_quality_without_io_policy() {
    const OLD: &str = "V2|7|41|16820635074682633096|1700000000123456|original-author|original-reason|BTCUSDT|10000|1|10000|600000000|0.01|0.25|5|5|10|0|1|0|0|5|3000000|1|0|0|8|250000|0,1|0,1,2,3|0,1|5000000|3000000|3000000|15000000|5000000|1000000|institutional-public-v1|1|4096|10000|64|fnv1a64-v1|1|0|0|0|0|0|1|1|1|0|1|8192|512|128|128|32|64|65536";
    assert!(OLD.len() < 1024);
    struct Owned(std::path::PathBuf);
    impl Drop for Owned {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let path = std::env::temp_dir().join(format!(
        "v2-f1-quality-policy-{}-{}.settings",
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
    let owned = Owned(path);
    std::io::Write::write_all(&mut file, OLD.as_bytes()).unwrap();
    drop(file);
    let port = SettingsPort::new();
    let s = port
        .restore(&FileSettingsRepository::new(&owned.0))
        .unwrap()
        .unwrap();
    assert_eq!(
        (s.schema_version(), s.revision(), s.fingerprint()),
        (7, 41, 16_820_635_074_682_633_096)
    );

    assert!(super::super::direct_work_item(quality(&s, K::PolicyUpgradeRequired), &s).is_some());
    for kind in [K::Starting, K::Stopped, K::WorkerDisconnected] {
        assert!(super::super::direct_work_item(quality(&s, kind), &s).is_none());
    }
    assert_eq!(std::fs::read_to_string(&owned.0).unwrap(), OLD);
}
#[test]
fn forged_scope_or_quality_origin_never_passes_direct_admission() {
    let s = settings();
    let valid = quality(&s, K::Starting);
    for case in 0..7 {
        let mut bad = valid;
        match case {
            0 => bad.header.sample.source.settings_revision += 1,
            1 => bad.header.sample.source.settings_fingerprint ^= 1,
            2 => bad.header.sample.source.pair = PairIdentity::new("ETHUSDT").unwrap(),
            3 => bad.header.sample.source.provenance = IdentityProvenance::PayloadVerified,
            4 => bad.header.sample.source.market_family = MarketFamily::CoinM,
            5 => bad.header.sample.provider_sequence = 1,
            _ => bad.header.limitations = LimitationSet::default(),
        };
        assert!(
            super::super::direct_work_item(bad, &s).is_none(),
            "case{case}"
        );
    }
}
