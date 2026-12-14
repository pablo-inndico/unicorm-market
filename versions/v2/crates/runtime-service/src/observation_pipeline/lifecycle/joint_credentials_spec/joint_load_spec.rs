//! Additional actual-owner composition evidence; accepted component tests are not rerun.
use super::{ObservationPipeline, f1, inputs, kernel::Kernel, ownership, reference};
#[path = "joint_load_spec/drive_spec.rs"]
mod drive;
#[path = "joint_load_spec/fixture_spec.rs"]
mod fixture;
#[path = "joint_load_spec/rpi_source_spec.rs"]
mod rpi_source;
#[path = "joint_load_spec/schedule_spec.rs"]
mod schedule;
#[path = "joint_load_spec/validation_spec.rs"]
mod validation;

#[test]
#[ignore = "isolated release fixture qualification, not original9.5 acceptance"]
fn actual_mixed_sources_reach_typed_owners_without_recording() {
    assert!(!cfg!(debug_assertions), "release artifact required");
    let profile = super::Profile::begin();
    let fixture = fixture::Fixture::start();
    let counts = drive::run(&fixture, 2_000);
    validation::verify(&fixture, &counts);
    profile.checkpoint();
    fixture.close();
    profile.finish();
}

#[path = "joint_load_spec/recording_spec.rs"]
mod recording;
