//! RecordingON composition prepares the unchanged original9.5 saturation obligations.
use super::super::kernel::record_value;
use super::{Kernel, ObservationPipeline, f1, inputs, ownership, reference, rpi_source};
#[path = "recording_spec/close_spec.rs"]
mod close;
#[path = "recording_spec/fixture_spec.rs"]
mod fixture;
#[path = "recording_spec/history_spec.rs"]
mod history;
#[path = "recording_spec/inputs_spec.rs"]
mod public_inputs;

#[test]
#[ignore = "isolated recordingON history composition, not sustained9.5 acceptance"]
fn historical_rows_persist_without_mutating_current_online_oi() {
    assert!(!cfg!(debug_assertions), "release artifact required");
    let profile = super::super::Profile::begin();
    let mut f = fixture::Fixture::start();
    public_inputs::pulse(&mut f);
    let expected = history::exercise(&f);
    profile.checkpoint();
    close::verify(f, &expected);
    profile.finish();
}

#[cfg(unix)]
#[path = "recording_spec/campaign_spec.rs"]
mod campaign;
