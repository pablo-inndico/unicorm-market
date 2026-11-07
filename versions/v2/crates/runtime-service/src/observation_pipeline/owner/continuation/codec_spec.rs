use super::super::ParentCapture;
use super::*;
use crate::observation_pipeline::owner::shutdown_spec::{fixture, shutdown};
use crate::observation_pipeline::shell_state::codec::{DecodeRequest, Wire};
use std::{
    fs,
    panic::{AssertUnwindSafe, catch_unwind},
};
use v2_market_dataset::{
    BaseCaptureRunId,
    continuation::{CandidateScope, inspect_candidate_framing},
};

#[test]
fn actual_parent_headers_write_all_complete_roles_and_poison_failed_operations() {
    let (mut owner, _audit, root) = fixture("codec-parent-actual", false);
    let proof = catch_unwind(AssertUnwindSafe(|| {
        let mut capture = ParentCapture::try_from(&owner).unwrap();
        let h = capture.as_ref();
        let scope = CandidateScope {
            capture: BaseCaptureRunId::new("chosen-file-scope").unwrap(),
            fence: h.fence,
            admitted_at_us: h.admitted_at_us,
            expected_rpi_rows: h.rpi.domain.map_or(0, |v| v.retained_samples as u32),
        };
        let mut writer = CandidateWriter::open(&root, h.settings.clone(), scope.clone()).unwrap();
        let mut scratch = [0; CandidateWriter::MAX_STATE_PAYLOAD_BYTES];
        for kind in [
            Kind::OpenInterestState,
            Kind::ReferenceState,
            Kind::FamilyAdmissionState,
            Kind::ExecutedRpiState,
        ] {
            <()>::try_from(StateFrameRequest {
                header: h,
                kind,
                writer: &mut writer,
                scratch: &mut scratch,
            })
            .unwrap();
        }
        assert_eq!(
            capture.next(),
            None,
            "even an empty real cursor needs terminal validation before end"
        );
        writer.finish_candidate().unwrap();
        let path = writer.path().to_owned();
        drop(writer);
        let summary = inspect_candidate_framing(&path, owner.settings.clone(), &scope).unwrap();
        assert_eq!(summary.frame_count, 4);
        // Direct component I/O, NOT execution on the custodied exporter. Chosen
        // file capture identity above has not been authenticated by this header.
        let bytes = fs::read(path).unwrap();
        let mut at = 70 + scope.capture.as_str().len();
        for expected_kind in 1u16..=4 {
            let len = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize + 4;
            assert_eq!(
                u16::from_le_bytes(bytes[at + 12..at + 14].try_into().unwrap()),
                expected_kind
            );
            let payload = &bytes[at + 22..at + len - 32];
            let request = DecodeRequest {
                bytes: payload,
                settings: &owner.settings,
                cut: scope.admitted_at_us,
            };
            match expected_kind {
                1 => {
                    let state=crate::observation_pipeline::open_interest_owner::continuation::OpenInterestShellState::try_from(request).unwrap();
                    assert_eq!(state, capture.as_ref().open_interest);
                }
                2 => {
                    let state=crate::observation_pipeline::reference_owner::continuation::ReferenceShellState::try_from(request).unwrap();
                    assert_eq!(state, capture.as_ref().reference);
                }
                3 => {
                    let state=crate::observation_pipeline::family_state::continuation::FamilyContinuationState::try_from(request).unwrap();
                    assert_eq!(state, capture.as_ref().families);
                }
                _ => {
                    let state=crate::observation_pipeline::rpi_trade::continuation::RpiShellState::try_from(request).unwrap();
                    assert_eq!(state, capture.as_ref().rpi);
                }
            }
            at += len;
        }
        for case in 0..5 {
            let mut scope = scope.clone();
            scope.capture = BaseCaptureRunId::new(format!("bad-{case}")).unwrap();
            if case == 0 {
                scope.fence = v2_market_observation::continuation::ProcessingFence::new(
                    scope.fence.instance(),
                    scope.fence.ordinal() + 1,
                );
            }
            let settings = if case == 1 {
                Arc::new((*owner.settings).clone())
            } else {
                owner.settings.clone()
            };
            let mut writer = CandidateWriter::open(&root, settings, scope).unwrap();
            if case == 4 {
                <()>::try_from(StateFrameRequest {
                    header: capture.as_ref(),
                    kind: Kind::OpenInterestState,
                    writer: &mut writer,
                    scratch: &mut scratch,
                })
                .unwrap();
            }
            let before = fs::read(writer.path()).unwrap();
            let original_schema = capture.header.reference.schema_version;
            if case == 4 {
                capture.header.reference.schema_version = 2;
            }
            let buffer = if case == 2 {
                &mut scratch[..0]
            } else {
                &mut scratch[..]
            };
            let hook_entries = std::cell::Cell::new(0usize);
            let operation = catch_unwind(AssertUnwindSafe(|| {
                append_observed(
                    StateFrameRequest {
                        header: capture.as_ref(),
                        kind: if case == 4 {
                            Kind::ReferenceState
                        } else {
                            Kind::OpenInterestState
                        },
                        writer: &mut writer,
                        scratch: buffer,
                    },
                    || {
                        hook_entries.set(hook_entries.get() + 1);
                        if case == 3 {
                            panic!("fixture pre-append unwind");
                        }
                    },
                )
            }));
            if case == 3 {
                assert_eq!(hook_entries.get(), 1, "unwind proof never reached its hook");
                assert!(operation.is_err(), "pre-append hook did not unwind");
            } else {
                assert_eq!(hook_entries.get(), 0, "invalid input reached append hook");
                assert!(
                    matches!(operation, Ok(Err(_))),
                    "expected ordinary pre-append rejection"
                );
            }
            assert_eq!(
                fs::read(writer.path()).unwrap(),
                before,
                "pre-append failure wrote bytes in case{case}"
            );
            assert!(writer.finish_candidate().is_err());
            assert!(writer.append_state(Kind::OpenInterestState, &[1]).is_err());
            capture.header.reference.schema_version = original_schema;
        }
        const {
            assert!(
                crate::observation_pipeline::rpi_trade::continuation::RpiShellState::MAX_BYTES
                    <= CandidateWriter::MAX_STATE_PAYLOAD_BYTES
            );
            assert!(crate::observation_pipeline::family_state::continuation::FamilyContinuationState::MAX_BYTES<=CandidateWriter::MAX_STATE_PAYLOAD_BYTES);
            assert!(crate::observation_pipeline::reference_owner::continuation::ReferenceShellState::MAX_BYTES<=CandidateWriter::MAX_STATE_PAYLOAD_BYTES);
            assert!(crate::observation_pipeline::open_interest_owner::continuation::OpenInterestShellState::MAX_BYTES<=CandidateWriter::MAX_STATE_PAYLOAD_BYTES);
        }
    }));
    shutdown(&mut owner);
    fs::remove_dir_all(root).unwrap();
    if let Err(payload) = proof {
        std::panic::resume_unwind(payload);
    }
}
