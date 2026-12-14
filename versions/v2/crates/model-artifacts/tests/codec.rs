#[path = "../../market-analysis/tests/estimator_common/mod.rs"]
mod common;
use common::*;
use v2_analysis_contracts::*;
use v2_model_artifacts::*;
#[test]
fn bounded_strict_json_preserves_native_identity_and_rejects_tampering() {
    for kind in [BaselineModel::B0, BaselineModel::B1, BaselineModel::C1] {
        let (a, r, _) = fixture(kind);
        let bytes = encode_artifact(&a).unwrap();
        let loaded = decode_artifact(&bytes, &r).unwrap();
        assert_eq!(loaded.digest(), r.content_digest);
        assert_eq!(&loaded.manifest().identity, &r.expected);
        let mut value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        value["body"]["intercept_bps"] = serde_json::json!(99.);
        assert!(matches!(
            decode_artifact(&serde_json::to_vec(&value).unwrap(), &r),
            Err(ArtifactError::DigestMismatch)
        ));
    }
}
#[test]
fn missing_oversized_unknown_unit_and_self_admission_are_unavailable() {
    let (a, r, _) = fixture(BaselineModel::B1);
    assert!(matches!(
        decode_artifact(&[], &r),
        Err(ArtifactError::Contract(InputReason::MissingArtifact))
    ));
    assert!(matches!(
        decode_artifact(&vec![b' '; MAX_ARTIFACT_BYTES + 1], &r),
        Err(ArtifactError::Contract(InputReason::Capacity))
    ));
    let original: serde_json::Value =
        serde_json::from_slice(&encode_artifact(&a).unwrap()).unwrap();
    let mut v = original.clone();
    v["body"]["target_unit"] = serde_json::json!("ratio");
    assert!(matches!(
        decode_artifact(&serde_json::to_vec(&v).unwrap(), &r),
        Err(ArtifactError::Contract(InputReason::WrongUnit))
    ));
    let mut v = original.clone();
    v["admission"] = serde_json::json!({"accepted":true});
    assert!(matches!(
        decode_artifact(&serde_json::to_vec(&v).unwrap(), &r),
        Err(ArtifactError::Malformed)
    ));
    let mut v = original;
    v["body"]["ordered_residuals_bps"] = serde_json::json!(vec![0.; 4097]);
    assert!(decode_artifact(&serde_json::to_vec(&v).unwrap(), &r).is_err());
}
#[test]
fn decoding_reserves_peak_bytes_before_deserializing_rejected_metadata() {
    let (a, mut r, _) = fixture(BaselineModel::B1);
    let mut wire: serde_json::Value =
        serde_json::from_slice(&encode_artifact(&a).unwrap()).unwrap();
    wire["body"]["label"] = serde_json::json!("x".repeat(180000));
    let data = serde_json::to_vec(&wire).unwrap();
    assert!(data.len() < MAX_ARTIFACT_BYTES);
    r.available_bytes = 150000;
    assert!(r.validate_boundary().is_ok());
    assert!(matches!(
        decode_artifact(&data, &r),
        Err(ArtifactError::Contract(InputReason::Capacity))
    ));
}
#[test]
fn decimal_json_roundtrips_the_exact_coefficient_bits_used_by_the_content_pin() {
    for bits in [
        1,
        0x3fb999999999999b,
        0xc04f8199a9a5dba4,
        0x0010000000000000,
        0x7fefffffffffffff,
    ] {
        let (mut a, r, input) = fixture(BaselineModel::B1);
        a.coefficients[0] = f64::from_bits(bits);
        let (a, r, _) = request(a, r.settings, input);
        let wire = encode_artifact(&a).unwrap();
        let decoded = decode_artifact(&wire, &r).unwrap();
        assert_eq!(decoded.artifact().coefficients[0].to_bits(), bits);
    }
}
