use super::*;
use crate::combined::BaseReplayDisposition;
use std::sync::Arc;
#[path = "compatibility_fixture.rs"]
mod fixture;
use fixture::LegacyCapture;

#[test]
fn schema_two_is_readable_dataset_only_without_fabricating_modern_policy() {
    let c = LegacyCapture::new();
    let value = crate::combined::replay_capture(
        &c.base,
        &c.sidecars,
        c.settings.clone(),
        Request::default(),
    )
    .unwrap();
    assert_eq!(
        value.base_disposition,
        BaseReplayDisposition::ReadableSchema2DatasetOnly
    );
    assert!(Arc::ptr_eq(&value.settings, &c.settings));
    let crate::CausalReplayItem::Base(raw) = &value.items[0] else {
        panic!("preserve original raw base")
    };
    assert_eq!(raw.schema_version, 2);
    assert_eq!(raw.payload_schema, "typed-market-payload-v2");
    assert_eq!(raw.feature_version, "legacy-feature-v2");
    assert_eq!(
        raw.payload_json,
        r#"{"kind":"trade","price":1,"quantity":2}"#
    );
    assert_eq!((raw.event_time_us, raw.receive_time_us), (10, 11));
    assert_eq!(value.reference, O::Absent);
    assert_eq!(value.executed_trade, O::Absent);
    assert!(
        !crate::verify_capture_run(&c.base).complete,
        "unchanged schema3 verifier still refuses old policy"
    );
}

#[test]
fn current_schema_three_keeps_its_existing_verified_path() {
    let mut c = Capture::new();
    c.close();
    assert_eq!(
        c.replay(Request::default()).unwrap().base_disposition,
        BaseReplayDisposition::VerifiedSchema3
    );
}

#[test]
fn schema_two_uses_stored_source_identity_when_new_manifest_fields_were_absent() {
    let c = LegacyCapture::new();
    c.save_without(&[
        "settings_revision",
        "settings_fingerprint",
        "measurement_schema_version",
    ]);
    let value = crate::combined::replay_capture(
        &c.base,
        &c.sidecars,
        c.settings.clone(),
        Request::default(),
    )
    .unwrap();
    assert_eq!(
        value.base_disposition,
        BaseReplayDisposition::ReadableSchema2DatasetOnly
    );
    let crate::CausalReplayItem::Base(row) = &value.items[0] else {
        panic!("raw typed schema2")
    };
    assert_eq!(row.source_revision, c.settings.revision());
    assert_eq!(row.source_fingerprint, c.settings.fingerprint());
    assert_eq!(
        row.measurement_schema_version, 1,
        "retain actual row metadata; do not fill the absent manifest field"
    );
}

#[test]
fn explicit_zero_or_partial_settings_fields_are_not_absent_legacy_identity() {
    for mode in 0..3 {
        let mut c = LegacyCapture::new();
        c.manifest.settings_revision = 0;
        c.manifest.settings_fingerprint = 0;
        match mode {
            0 => c.save(),
            1 => c.save_without(&["settings_revision"]),
            _ => c.save_without(&["settings_fingerprint"]),
        }
        assert!(
            crate::combined::replay_capture(
                &c.base,
                &c.sidecars,
                c.settings.clone(),
                Request::default()
            )
            .is_err(),
            "explicit/partial zero identity accepted: mode={mode}"
        );
    }
}

#[test]
fn schema_two_asof_refuses_future_receive_time_and_retains_original_identity() {
    let c = LegacyCapture::new();
    let error = crate::combined::replay_capture(
        &c.base,
        &c.sidecars,
        c.settings.clone(),
        Request {
            assessed_at_us: Some(10),
            ..Request::default()
        },
    )
    .unwrap_err();
    assert!(error.reason.contains("assessment"), "{error:?}");
}

#[test]
fn legacy_missing_feature_checksum_loss_and_foreign_settings_fail_explicitly() {
    for mode in 0..7 {
        let mut c = LegacyCapture::new();
        match mode {
            0 => c.manifest.feature_versions.clear(),
            1 => c.manifest.checksum_sha256 = "0".repeat(64),
            2 => {
                c.manifest.complete = false;
                c.manifest.incomplete_reason = Some("recorded source loss".into());
            }
            3 => c.manifest.settings_fingerprint ^= 1,
            4 => c.manifest.row_count += 1,
            5 => c.manifest.schema_version = 4,
            _ => c.manifest.source_generations = vec![99],
        }
        c.save();
        assert!(
            crate::combined::replay_capture(
                &c.base,
                &c.sidecars,
                c.settings.clone(),
                Request::default()
            )
            .is_err(),
            "mode={mode}"
        );
    }
}
