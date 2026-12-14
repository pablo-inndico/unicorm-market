use super::*;
use crate::{RecordedInputContext, read_observation_family};

macro_rules! check {
    ($name:ident,$seed:ident,$family:ident,$target:ident,$replay:ident) => {
        #[test]
        fn $name() {
            let mut c = Capture::new();
            $seed(&c, false);
            c.close();
            let mut data = read_observation_family(
                &c.root,
                &c.id,
                c.settings.revision(),
                c.settings.fingerprint(),
                ObservationFamily::$family,
            )
            .unwrap();
            let at = 2 * P + 25;
            data.records[1].input_context = Some(Box::new(RecordedInputContext {
                recorded_at_us: at + 1,
                point: None,
                rpi: None,
                quality_application: None,
            }));
            // The exact owner-prefix target still permits a later suffix.
            assert!(
                crate::$replay(
                    &data,
                    c.settings.clone(),
                    crate::$target {
                        assessed_at_us: P + 25,
                        source_generation: 1,
                        application_ordinal: Some(1),
                    }
                )
                .unwrap()
                .is_some()
            );
            assert!(
                crate::$replay(
                    &data,
                    c.settings.clone(),
                    crate::$target {
                        assessed_at_us: at,
                        source_generation: 1,
                        application_ordinal: Some(2),
                    }
                )
                .is_err(),
                "selected prefix contains future recorded evidence"
            );
        }
    };
}
check!(
    f1_selected_prefix_honors_recording_time_without_consuming_the_suffix,
    global,
    GlobalAccountRatio,
    GlobalAccountReplayTarget,
    replay_global_account_family_at
);
check!(
    f2_selected_prefix_honors_recording_time_without_consuming_the_suffix,
    account,
    TopTraderAccountRatio,
    TopTraderAccountReplayTarget,
    replay_top_account_family_at
);
check!(
    f3_selected_prefix_honors_recording_time_without_consuming_the_suffix,
    position,
    TopTraderPositionRatio,
    TopTraderPositionReplayTarget,
    replay_top_position_family_at
);
