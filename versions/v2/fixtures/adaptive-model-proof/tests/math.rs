use v2_market_analysis::{LinearSample, fit_native_linear};
#[test]
fn reused_ridge_kernel_matches_a_closed_form_and_native_units() {
    let rows: Vec<_> = [-1., 1., -1., 1.]
        .into_iter()
        .map(|x| LinearSample {
            features: [x, 0., 0., 0., 0., 0.],
            outcome_bps: 2. * x,
        })
        .collect();
    let f = fit_native_linear(&rows, [true, false, false, false, false, false]).unwrap();
    assert_eq!(f.intercept_bps, 0.);
    assert!((f.coefficients[0] - 1.).abs() < 1e-12);
    assert!((f.center([2., 0., 0., 0., 0., 0.]).unwrap() - 2.).abs() < 1e-12);
}
#[test]
fn recent_fit_changes_a_new_value_without_mutating_the_old_fit() {
    let a = vec![
        LinearSample {
            features: [0.; 6],
            outcome_bps: 2.
        };
        128
    ];
    let old = fit_native_linear(&a, [true; 6]).unwrap();
    let b = vec![
        LinearSample {
            features: [0.; 6],
            outcome_bps: 5.
        };
        128
    ];
    let new = fit_native_linear(&b, [true; 6]).unwrap();
    assert_eq!(old.intercept_bps, 2.);
    assert_eq!(new.intercept_bps, 5.);
    assert!(fit_native_linear(&[], [true; 6]).is_err());
    let invalid = [LinearSample {
        features: [f64::NAN; 6],
        outcome_bps: 0.,
    }];
    assert!(fit_native_linear(&invalid, [true; 6]).is_err());
}
