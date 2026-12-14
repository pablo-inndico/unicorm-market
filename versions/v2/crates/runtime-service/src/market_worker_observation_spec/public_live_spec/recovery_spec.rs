#![cfg(all(test, unix))]
//! One short witness of real source values reaching the existing TUI publication.
use super::*;

#[test]
#[ignore = "bounded real Binance RPI/funding recovery witness; owned root required"]
fn real_rpi_and_funding_reach_the_operator_publication() {
    let mut probe = setup::Probe::start();
    let deadline = Instant::now() + Duration::from_secs(25);
    let mut funding = None;
    let mut rpi = None;
    let mut wire = None;
    let mut previous_rpi = None;
    let mut completion = None;
    while Instant::now() < deadline {
        probe.turn();
        if completion.is_none() && probe.observation.ordinary_ready_for_test(&probe.settings) {
            completion = Some(probe.observation.active_completion());
        }
        if let Some(snapshot) = probe.observation.snapshot() {
            assert_eq!(
                (snapshot.settings_revision, snapshot.settings_fingerprint),
                (probe.settings.revision(), probe.settings.fingerprint())
            );
            if let Some(value) = snapshot.reference.and_then(|s| s.funding_policy) {
                funding = Some(value);
            }
        }
        let refreshed = crate::workers_observer::try_refresh_operator_snapshot(
            &probe.state,
            &probe.projection,
            &probe.evidence,
            &probe.published,
            &probe.observation,
        );
        if refreshed {
            rpi = None; // Qualification belongs to this frame, never an earlier one.
            let core = probe.published.read().unwrap();
            assert_eq!(
                (core.applied_revision, core.applied_fingerprint),
                (
                    Some(probe.settings.revision()),
                    Some(probe.settings.fingerprint())
                )
            );
            if let Some(appendix) = core.observation_appendix.as_deref() {
                let payload = decode(appendix);
                if let Some(row) = payload.split(';').find(|row| row.starts_with("r2,")) {
                    let fields = row.split(',').collect::<Vec<_>>();
                    let ordinal = fields
                        .get(24)
                        .and_then(|v| v.parse::<u64>().ok())
                        .unwrap_or(0);
                    let state = (fields[3].to_owned(), fields[4].to_owned(), ordinal);
                    if previous_rpi.as_ref() != Some(&state) {
                        println!("SOURCE_RECOVERY_RPI={row}");
                        previous_rpi = Some(state);
                    }
                    if fields[3] == "2"
                        && fields[7] == "1"
                        && fields[8] == "1000"
                        && fields[9] == "1000"
                        && fields[16] == "1"
                        && fields[19] == "BTCUSDT"
                        && ordinal >= 10
                    {
                        rpi = Some(row.to_owned());
                    }
                }
                if let Some(value) = funding.filter(|_| rpi.is_some()) {
                    if funding_is_published(
                        &payload,
                        value.fact.adjusted_rate_cap,
                        value.fact.adjusted_rate_floor,
                        value.fact.funding_interval_hours,
                    ) {
                        wire = Some(v2_runtime_core::encode_operator_snapshot(&core));
                        break;
                    }
                }
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
    let source_snapshot = probe.observation.snapshot();
    let appendix = probe.observation.operator_appendix();
    let stop = Instant::now();
    probe.disable();
    if let Some(completion) = completion {
        probe.finish_disabled(|| completion.finished(), stop + Duration::from_secs(10));
        assert_eq!(completion.joined_cleanup_ok_for_test(), Some(true));
    }
    assert!(!probe.root.join("base").exists() && !probe.root.join("companion").exists());
    println!(
        "SOURCE_RECOVERY_STOP_US={};recording=false",
        stop.elapsed().as_micros()
    );
    let funding =
        funding.unwrap_or_else(|| panic!("no real funding policy; snapshot={source_snapshot:?}"));
    println!("SOURCE_RECOVERY_FUNDING={funding:?}");
    assert!(funding.fact.adjusted_rate_cap.is_finite());
    assert!(funding.fact.adjusted_rate_floor <= funding.fact.adjusted_rate_cap);
    assert!(funding.fact.funding_interval_hours > 0);
    assert!(
        rpi.is_some(),
        "no continuous L1000 RPI book with ten deltas; appendix={appendix:?}"
    );
    let wire = wire.expect("both sources must reach the existing operator publication");
    assert!(wire.len() <= 262_144);
    println!("SOURCE_RECOVERY_OPERATOR_WIRE={wire}");
}

fn funding_is_published(payload: &str, cap: f64, floor: f64, interval: u32) -> bool {
    let Some(reference) = payload.split(';').find(|row| row.starts_with("ref1,")) else {
        return false;
    };
    let parts = reference.splitn(3, ',').collect::<Vec<_>>();
    let body = decode(&format!("obs1:{}:{}", parts[1], parts[2]));
    let Some(row) = body.split(';').find(|row| row.starts_with("p,5,")) else {
        return false;
    };
    let fields = row.split(',').collect::<Vec<_>>();
    fields[4] == "1"
        && fields[5] == "1"
        && fields[7] == "1"
        && fields[6] == cap.to_bits().to_string()
        && fields[8] == floor.to_bits().to_string()
        && fields[15] == interval.to_string()
}

fn decode(appendix: &str) -> String {
    let parts = appendix.splitn(3, ':').collect::<Vec<_>>();
    assert_eq!(parts[0], "obs1");
    let bytes = parts[2]
        .as_bytes()
        .chunks_exact(2)
        .map(|v| u8::from_str_radix(std::str::from_utf8(v).unwrap(), 16).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(bytes.len(), parts[1].parse::<usize>().unwrap());
    String::from_utf8(bytes).unwrap()
}
