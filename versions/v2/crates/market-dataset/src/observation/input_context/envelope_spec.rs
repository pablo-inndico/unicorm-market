use super::{
    spec::{point_context, point_row},
    *,
};
use crate::observation::{decode_segment, encode_segment};

fn bytes() -> Vec<u8> {
    let bytes = encode_segment(&[point_row().with_input_context(point_context())]).unwrap();
    assert_eq!(
        &bytes[12..20],
        envelope::MAGIC,
        "optional context must have an explicit envelope"
    );
    bytes
}

#[test]
fn envelope_rejects_unknown_version_flags_truncation_and_extra_bytes() {
    let original = bytes();
    for mode in 0..4 {
        let mut bytes = original.clone();
        match mode {
            0 => bytes[20..22].copy_from_slice(&99_u16.to_le_bytes()),
            1 => {
                let base_len = u32::from_le_bytes(bytes[22..26].try_into().unwrap()) as usize;
                bytes[28 + base_len + 8] |= 128;
            }
            2 => {
                bytes.pop();
            }
            _ => {
                bytes.push(0);
                let len = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
                bytes[8..12].copy_from_slice(&(len + 1).to_le_bytes());
            }
        }
        assert!(decode_segment(&bytes).is_err(), "mode={mode}");
    }
}

#[test]
fn nested_envelope_is_refused_without_recursive_decoding() {
    let bytes = bytes();
    let result = envelope::wrap(bytes[12..].to_vec(), &point_context());
    assert!(result.is_err());
}

#[test]
fn envelope_size_limit_includes_context_and_framing() {
    let mut fake_legacy = vec![0; crate::observation::MAX_OBSERVATION_RECORD_BYTES];
    fake_legacy[..4]
        .copy_from_slice(&v2_market_observation::OBSERVATION_SCHEMA_VERSION.to_le_bytes());
    assert!(envelope::wrap(fake_legacy, &point_context()).is_err());
}
