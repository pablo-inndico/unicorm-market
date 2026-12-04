mod study_common;
use std::sync::Arc;
use study_common::*;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
#[test]
fn rejected_observations_censor_pending_labels_without_admitting_oversized_input() {
    let f = fixture();
    for capacity in [false, true] {
        let p = FrozenStudyProtocol::v1(f.1.settings.clone(), NOW, 16 * 1024 * 1024).unwrap();
        let mut s = StatisticalStudy::new(p.clone()).unwrap();
        let (input, c) = sample(&f, NOW, 10000., 20, 0.5);
        s.capture_origin(input, &c).unwrap();
        let h = c.settings.candidate().operation_horizon_us;
        let (mut input, mut c) = sample(&f, NOW + h - 1, 10010., 21, 0.5);
        if capacity {
            Arc::make_mut(
                &mut Arc::make_mut(&mut input)
                    .evidence
                    .as_mut()
                    .unwrap()
                    .snapshot,
            )
            .liquidity
            .limitation = String::with_capacity(16 * 1024 * 1024);
        } else {
            c.settings = Arc::new((*c.settings).clone());
        }
        assert!(s.observe(input, &c).is_err());
        let (input, c) = sample(&f, NOW + h, 10010., 22, 0.5);
        s.observe(input, &c).unwrap();
        assert!(
            matches!(
                s.timeline().rows()[0].state,
                EvaluationLabelState::Excluded(_)
            ),
            "capacity={capacity}"
        );
    }
}
#[test]
fn cohort_digest_binds_endpoint_publication_even_when_return_is_identical() {
    let f = fixture();
    let mut digests = Vec::new();
    for extra_revision in [0, 1] {
        let p = FrozenStudyProtocol::v1(f.1.settings.clone(), NOW, 16 * 1024 * 1024).unwrap();
        let mut s = StatisticalStudy::new(p.clone()).unwrap();
        let (input, c) = sample(&f, NOW, 10000., 20, 0.5);
        s.capture_origin(input, &c).unwrap();
        let (mut input, c) = sample(
            &f,
            NOW + c.settings.candidate().operation_horizon_us,
            10010.,
            21,
            0.5,
        );
        Arc::make_mut(
            Arc::make_mut(&mut input)
                .context
                .as_mut()
                .unwrap()
                .source
                .as_mut()
                .unwrap(),
        )
        .publication_revision += extra_revision;
        s.observe(input, &c).unwrap();
        assert!(matches!(
            s.timeline().rows()[0].state,
            EvaluationLabelState::Matured(_)
        ));
        digests.push(s.finish(p.timeline().test.end_us).unwrap().cohort_digest);
    }
    assert_ne!(digests[0], digests[1]);
}
