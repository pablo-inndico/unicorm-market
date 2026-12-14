//! Cold test-only construction; standard behavior stays diagnostic-free.
use super::*;
impl Fixture {
    pub(super) fn initialize(diagnostic: bool) -> Self {
        Self::initialize_with_body(diagnostic, false)
    }
    fn initialize_with_body(diagnostic: bool, body: bool) -> Self {
        Self::initialize_with_queue(diagnostic, body, None)
    }
    fn initialize_with_queue(
        diagnostic: bool,
        body: bool,
        queue: Option<crate::observation_pipeline_spec::processing_timing_spec::queue_owner::Mode>,
    ) -> Self {
        Self::initialize_profile(diagnostic, body, queue, false)
    }
    fn initialize_profile(
        diagnostic: bool,
        body: bool,
        queue: Option<crate::observation_pipeline_spec::processing_timing_spec::queue_owner::Mode>,
        campaign: bool,
    ) -> Self {
        use crate::observation_pipeline_spec::processing_timing_spec::queue_owner::ClockMode;
        Self::initialize_clock_profile(diagnostic, body, queue, campaign, ClockMode::Full)
    }
    fn initialize_clock_profile(
        diagnostic: bool,
        body: bool,
        queue: Option<crate::observation_pipeline_spec::processing_timing_spec::queue_owner::Mode>,
        campaign: bool,
        clock_mode: crate::observation_pipeline_spec::processing_timing_spec::queue_owner::ClockMode,
    ) -> Self {
        let port = SettingsPort::new();
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.dataset_policy.enabled = false;
        c.observation_policy.companion_recording_enabled = false;
        c.observation_policy.top_trader_position_ratio_sampler = true;
        assert!(c.observation_policy.top_trader_position_ratio_sampler);
        assert!(!c.observation_policy.top_trader_account_ratio_sampler);
        c.observation_policy.executed_trade_bridge = true;
        c.observation_policy.sampled_queue_capacity = 32;
        let settings = port.apply(c).unwrap();
        if diagnostic {
            assert!(
                crate::observation_pipeline_spec::processing_timing_spec::actual_owner::configure(
                    settings.clone(),
                    true
                )
            );
        }
        if body {
            assert!(diagnostic);
            assert!(
                crate::observation_pipeline_spec::processing_timing_spec::body_owner::configure(
                    settings.clone()
                )
            );
        }
        if let Some(mode) = queue {
            use crate::observation_pipeline_spec::processing_timing_spec::queue_owner as q;
            let configured = if campaign {
                assert_eq!(mode, q::Mode::Off);
                match clock_mode {
                    q::ClockMode::Full => q::configure_campaign(settings.clone()),
                    q::ClockMode::WallOnly => q::configure_wall_campaign(settings.clone()),
                }
            } else {
                assert_eq!(clock_mode, q::ClockMode::Full);
                q::configure(settings.clone(), mode)
            };
            assert!(configured);
        }
        let runtime = SessionRuntime::new(port, 128);
        assert!(Arc::ptr_eq(
            runtime.applied_settings_snapshot().unwrap(),
            &settings
        ));
        let root = std::env::temp_dir().join(format!(
            "v2-f3-async-absent-{}-{}",
            std::process::id(),
            crate::now_us()
        ));
        assert!(!root.try_exists().unwrap());
        let factory = FakeFactory::default();
        let p = ObservationPipeline::with_top_position_recording_root(
            root.clone(),
            None,
            Arc::new(factory.clone()),
        );
        let mut f = Self {
            pipeline: Some(p),
            coverage: receipts::Coverage::new(),
            factory,
            settings,
            runtime,
            root,
            end: crate::now_us() - 1_000,
            last: None,
            closing: false,
            closed: false,
            deferrals: 0,
            emission_wait_max_us: 0,
        };
        f.activate();
        eprintln!("F3 async stage: seed predecessor and drain");
        f.emit_at(f.end - TOP_TRADER_POSITION_PERIOD_US, 1.0);
        f.drain(1, 0);
        eprintln!("F3 async stage: seed current and drain");
        f.emit_at(f.end, 4.0);
        f.drain(2, 0);
        f
    }
}
impl ObservationPipeline {
    pub(crate) fn top_position_async_diagnostic_fixture() -> Fixture {
        Fixture::initialize(true)
    }
}

impl ObservationPipeline {
    pub(crate) fn top_position_async_body_witness_fixture() -> Fixture {
        Fixture::initialize_with_body(true, true)
    }
}

impl ObservationPipeline {
    pub(crate) fn top_position_async_queue_witness_fixture(
        mode: crate::observation_pipeline_spec::processing_timing_spec::queue_owner::Mode,
    ) -> Fixture {
        Fixture::initialize_with_queue(false, false, Some(mode))
    }
}

impl ObservationPipeline {
    pub(crate) fn top_position_async_queue_campaign_fixture() -> Fixture {
        use crate::observation_pipeline_spec::processing_timing_spec::queue_owner::Mode;
        Fixture::initialize_profile(false, false, Some(Mode::Off), true)
    }
}

impl ObservationPipeline {
    pub(crate) fn top_position_async_queue_wall_fixture() -> Fixture {
        use crate::observation_pipeline_spec::processing_timing_spec::queue_owner::{
            ClockMode, Mode,
        };
        Fixture::initialize_clock_profile(false, false, Some(Mode::Off), true, ClockMode::WallOnly)
    }
}
