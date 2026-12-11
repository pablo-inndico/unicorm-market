//! Barriers follow volatility and never cross the nearest opposing zone.
use v2_operation_settings::OperationCandidate;

use crate::barriers::{Barriers, MidWindow, place};

const T0: u64 = 20_796 * 86_400_000_000;
const SECOND: u64 = 1_000_000;

#[test]
fn volatility_is_stated_only_over_a_covered_and_fresh_window() {
    let keys = OperationCandidate::default().barriers;
    let mut window = MidWindow::new(&keys);
    // One basis point up or down every second: sigma of 600 s is sqrt(600).
    for second in 0..600u64 {
        let mid = 100_000.0 * if second % 2 == 0 { 1.0 } else { 1.0001 };
        window.push(T0 + second * SECOND, mid);
        if second < 539 {
            assert_eq!(window.sigma_bps(T0 + second * SECOND), None, "{second}");
        }
    }
    let now = T0 + 599 * SECOND;
    let sigma = window.sigma_bps(now).unwrap();
    assert!((sigma - 600f64.sqrt()).abs() < 0.05, "{sigma}");
    // A second sample inside the same second changes nothing.
    window.push(now + 1, 250_000.0);
    assert_eq!(window.sigma_bps(now), Some(sigma));
    // Five seconds without a sample and the estimate is stale.
    assert_eq!(window.sigma_bps(now + 5 * SECOND + 1), None);
}

#[test]
fn the_target_never_lies_beyond_the_nearest_opposing_zone() {
    let keys = OperationCandidate::default().barriers;
    let open = place(20.0, None, 7.0, &keys).unwrap();
    assert_eq!(
        open,
        Barriers {
            target_bps: 30.0,
            stop_bps: 20.0,
            sigma_bps: 20.0
        }
    );
    // A far zone changes nothing; a near one caps the target.
    assert_eq!(place(20.0, Some(45.0), 7.0, &keys), Some(open));
    let capped = place(20.0, Some(24.0), 7.0, &keys).unwrap();
    assert_eq!((capped.target_bps, capped.stop_bps), (24.0, 20.0));
    // Closer than three times the round-trip cost there is no room.
    assert_eq!(place(20.0, Some(20.9), 7.0, &keys), None);
    // Quiet and wild markets stay inside the bounds of the settings.
    let quiet = place(2.0, None, 7.0, &keys).unwrap();
    assert_eq!((quiet.target_bps, quiet.stop_bps), (21.0, 8.0));
    let wild = place(400.0, None, 7.0, &keys).unwrap();
    assert_eq!((wild.target_bps, wild.stop_bps), (200.0, 80.0));
    assert_eq!(place(f64::NAN, None, 7.0, &keys), None);
}
