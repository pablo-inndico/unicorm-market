//! Joint-source characterization through the actual public runtime pipeline.
use crate::observation_pipeline::ObservationPipeline;
use crate::observation_pipeline_spec::joint_allocation::Profile;
#[path = "joint_credentials_spec/checks.rs"]
mod checks;
#[path = "joint_credentials_spec/f1.rs"]
mod f1;
#[path = "joint_credentials_spec/fixture.rs"]
mod fixture;
#[path = "joint_credentials_spec/inputs.rs"]
mod inputs;
#[path = "joint_credentials_spec/kernel.rs"]
mod kernel;
#[path = "joint_credentials_spec/ownership.rs"]
mod ownership;
#[path = "joint_credentials_spec/recording.rs"]
mod recording;
#[path = "joint_credentials_spec/reference.rs"]
mod reference;
#[path = "joint_credentials_spec/rpi.rs"]
mod rpi;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Case {
    Healthy,
    MissingBoth,
    MissingF2,
    RejectedF2,
    MissingF3,
    RejectedF3,
    RejectedBoth,
}
impl Case {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::MissingBoth => "missing-both",
            Self::MissingF2 => "missing-f2",
            Self::RejectedF2 => "rejected-f2",
            Self::MissingF3 => "missing-f3",
            Self::RejectedF3 => "rejected-f3",
            Self::RejectedBoth => "rejected-both",
        }
    }
    pub(super) fn missing_f2(self) -> bool {
        matches!(self, Self::MissingBoth | Self::MissingF2)
    }
    pub(super) fn missing_f3(self) -> bool {
        matches!(self, Self::MissingBoth | Self::MissingF3)
    }
    pub(super) fn rejected_f2(self) -> bool {
        matches!(self, Self::RejectedF2 | Self::RejectedBoth)
    }
    pub(super) fn rejected_f3(self) -> bool {
        matches!(self, Self::RejectedF3 | Self::RejectedBoth)
    }
}
macro_rules! scenario {
    ($name:ident,$case:ident) => {
        #[test]
        #[ignore = "owned native joint-source fixture; explicit admission required"]
        fn $name() {
            assert!(!cfg!(debug_assertions), "release artifact required");
            let profile = Profile::begin();
            fixture::exercise(Case::$case, &profile);
            profile.finish();
        }
    };
}
scenario!(
    healthy_credential_families_preserve_full_public_pipeline,
    Healthy
);
scenario!(
    missing_both_credentials_keeps_public_pipeline_active,
    MissingBoth
);
scenario!(missing_f2_keeps_f3_and_public_pipeline_active, MissingF2);
scenario!(rejected_f2_keeps_f3_and_public_pipeline_active, RejectedF2);
scenario!(missing_f3_keeps_f2_and_public_pipeline_active, MissingF3);
scenario!(rejected_f3_keeps_f2_and_public_pipeline_active, RejectedF3);
scenario!(rejected_both_keeps_public_pipeline_active, RejectedBoth);

#[test]
#[ignore = "post-exit semantic verifier; parent must first reap scenario process"]
fn verify_closed_process_capture_and_source_isolation() {
    recording::verify_post_exit(&ownership::root());
}

#[path = "joint_credentials_spec/joint_load_spec.rs"]
mod joint_load_spec;
