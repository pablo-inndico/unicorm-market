use super::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};
#[test]
fn fixed_scalar_bytes_preserve_zero_sign_option_and_strict_tags() {
    let s = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let state = [Some(-0.0f64), Some(0.0), None];
    let mut buffer = [0; <[Option<f64>; 3]>::MAX_BYTES];
    let n = put(EncodeRequest {
        state: &state,
        settings: &s,
        cut: 0,
        buffer: &mut buffer,
    })
    .unwrap();
    assert_eq!(
        &buffer[..n],
        &[1, 0, 0, 0, 0, 0, 0, 0, 128, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    let parsed: [Option<f64>; 3] = get(&DecodeRequest {
        bytes: &buffer[..n],
        settings: &s,
        cut: 0,
    })
    .unwrap();
    assert_eq!(
        parsed.map(|v| v.map(f64::to_bits)),
        state.map(|v| v.map(f64::to_bits))
    );
    buffer[0] = 2;
    assert!(
        get::<[Option<f64>; 3]>(&DecodeRequest {
            bytes: &buffer[..n],
            settings: &s,
            cut: 0
        })
        .is_err()
    );
}

#[test]
fn frozen_vocabulary_and_capture_bytes_reject_before_heap_allocation() {
    use v2_market_observation::{LimitationSet, ObservationFamily, PairIdentity};
    use v2_runtime_core::MeasurementUnit;
    let s = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    for bytes in [vec![129, 0], vec![1, 0, b'/'], vec![128, 0], vec![0, 0]] {
        let (result, allocations) =
            crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
                get::<v2_market_dataset::BaseCaptureRunId>(&DecodeRequest {
                    bytes: &bytes,
                    settings: &s,
                    cut: 0,
                })
            });
        assert!(result.is_err());
        assert_eq!(allocations, 0);
    }
    assert!(
        get::<ObservationFamily>(&DecodeRequest {
            bytes: &13u16.to_le_bytes(),
            settings: &s,
            cut: 0
        })
        .is_err()
    );
    assert!(
        get::<LimitationSet>(&DecodeRequest {
            bytes: &(1u64 << 31).to_le_bytes(),
            settings: &s,
            cut: 0
        })
        .is_err()
    );
    let mut buffer = [0; 25];
    assert!(
        put(EncodeRequest {
            state: &LimitationSet::from_bits(1u64 << 63),
            settings: &s,
            cut: 0,
            buffer: &mut buffer
        })
        .is_err()
    );
    assert!(
        get::<MeasurementUnit>(&DecodeRequest {
            bytes: &[18],
            settings: &s,
            cut: 0
        })
        .is_err()
    );
    assert!(
        get::<MeasurementUnit>(&DecodeRequest {
            bytes: &[3, b'n', b'e', b'w'],
            settings: &s,
            cut: 0
        })
        .is_err()
    );
    assert!(
        get::<PairIdentity>(&DecodeRequest {
            bytes: &[25],
            settings: &s,
            cut: 0
        })
        .is_err()
    );
    for bytes in [b"\x05btcus".as_slice(), b"\x05BTC/U", b"\x05BTC_U"] {
        assert!(
            get::<PairIdentity>(&DecodeRequest {
                bytes,
                settings: &s,
                cut: 0
            })
            .is_err()
        );
    }
    let pair = PairIdentity::new("BTCUSDT").unwrap();
    let n = put(EncodeRequest {
        state: &pair,
        settings: &s,
        cut: 0,
        buffer: &mut buffer,
    })
    .unwrap();
    assert_eq!(&buffer[..n], b"\x07BTCUSDT");
    let unit = MeasurementUnit::UnixMicroseconds;
    let n = put(EncodeRequest {
        state: &unit,
        settings: &s,
        cut: 0,
        buffer: &mut buffer,
    })
    .unwrap();
    assert_eq!(&buffer[..n], b"\x11unix_microseconds");
}

#[test]
fn declared_type_budget_is_enforced_even_with_larger_caller_scratch() {
    struct Misreported;
    impl Wire for Misreported {
        const MAX_BYTES: usize = 1;
        fn put(&self, out: &mut Encoder<'_>) -> Result<()> {
            out.push(&[1, 2])
        }
        fn get(_: &mut Decoder<'_>) -> Result<Self> {
            Err(CodecError::Invalid("unused test decoder"))
        }
    }
    let s = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let mut buffer = [0; 16];
    assert_eq!(
        put(EncodeRequest {
            state: &Misreported,
            settings: &s,
            cut: 0,
            buffer: &mut buffer
        }),
        Err(CodecError::Bounds)
    );
}
