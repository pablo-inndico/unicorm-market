//! Regression proofs for the test-only paired diagnostic.
use super::fixture::{apply, ordinal, prepared, with_owner, with_setup};
use super::oracle::{Oracle, capture, equivalent};
use super::*;
use std::sync::Arc;

#[test]
fn paired_schedule_is_fixed_abba_baab_for_each_occupancy() {
    assert_eq!(ORDER, [true, false, false, true, false, true, true, false]);
    assert_eq!(ORDER.len() * 2, 16);
    for pair in ORDER.chunks_exact(2) {
        assert_ne!(pair[0], pair[1]);
    }
    assert_eq!((BATCH, UNITS), (8192, 16384));
    assert!(std::mem::size_of::<[Trial; 16]>() <= 4096);
    assert!(
        std::mem::size_of::<[Record; 16]>() + 8 * std::mem::size_of::<Result<(i128, i128), &str>>()
            <= 4096
    );
}

fn complete(clock_present: bool, wall_us: u64, cpu_us: u64) -> Trial {
    Trial {
        clock_present,
        wall_us: Some(wall_us),
        cpu_us: Some(cpu_us),
        inputs: BATCH,
        accepted: BATCH,
        units: UNITS,
        semantics_valid: true,
        period_valid: true,
        fence_delta: clock_present.then_some(UNITS),
    }
}

#[test]
fn fixture_executes_real_totals_and_ordinary_units_in_both_modes_then_joins() {
    let shared = settings();
    for present in [true, false] {
        let finished = fixture::with_owner(shared.clone(), present, |owner| {
            assert!(Arc::ptr_eq(&owner.settings, &shared));
            let before = fixture::ordinal(owner);
            let measured = fixture::measure(owner, fixture::prepared(&shared, 1..=2));
            assert_eq!(
                (measured.inputs, measured.units, measured.accepted),
                (2, 4, 2)
            );
            assert!(measured.wall_us.is_some() && measured.cpu_us.is_some());
            assert_eq!(measured.fence_delta, present.then_some(4));
            assert_eq!(owner.families[0].observed, 2);
            assert_eq!(
                fixture::ordinal(owner).zip(before).map(|(a, b)| a - b),
                present.then_some(4)
            );
        });
        assert!(finished.joined, "actual child must join before assertion");
        assert!(finished.owner_created);
        finished.result.unwrap();
    }
}

#[test]
fn paired_difference_is_always_a_minus_b_even_in_ba_execution_order() {
    let a = complete(true, 100, 40);
    let b = complete(false, 80, 45);
    assert_eq!(difference(a, b), Ok((20, -5)));
    assert_eq!(difference(b, a), Ok((20, -5)));
}

#[test]
fn incomplete_or_invalid_trials_cannot_form_a_valid_pair() {
    let a = complete(true, 100, 40);
    let b = complete(false, 80, 45);
    for mutation in 0..8 {
        let mut invalid = a;
        match mutation {
            0 => invalid.cpu_us = None,
            1 => invalid.inputs -= 1,
            2 => invalid.units -= 1,
            3 => invalid.semantics_valid = false,
            4 => invalid.period_valid = false,
            5 => invalid.fence_delta = None,
            6 => invalid.fence_delta = Some(UNITS + 1),
            _ => invalid.clock_present = false,
        }
        assert!(difference(invalid, b).is_err(), "invalid case {mutation}");
        assert!(
            difference(b, invalid).is_err(),
            "reversed invalid case {mutation}"
        );
    }
    let mut invalid_b = b;
    invalid_b.fence_delta = Some(UNITS);
    assert!(difference(a, invalid_b).is_err());
}

#[test]
fn construction_failure_after_history_acquisition_joins_before_reporting() {
    let finished = with_setup(
        super::settings(),
        true,
        || panic!("controlled failure after native history start, before owner construction"),
        |_| panic!("work must not execute after setup failure"),
    );
    assert!(!finished.owner_created);
    assert!(
        finished.joined,
        "last actual history owner must finish Drop/join"
    );
    assert!(finished.result.is_err());
}

#[test]
fn injected_work_failures_join_before_the_failure_is_exposed() {
    let shared = super::settings();
    for stage in 0..4 {
        let finished = with_owner(shared.clone(), true, |owner| {
            if stage == 0 {
                panic!("setup failure after actual owner acquisition");
            }
            for input in prepared(&shared, 1..=2) {
                assert!(apply(owner, input));
            }
            if stage == 1 {
                panic!("seed failure");
            }
            let before = ordinal(owner);
            for input in prepared(&shared, 3..=4) {
                assert!(apply(owner, input));
            }
            if stage == 2 {
                panic!("measurement failure");
            }
            assert_eq!(ordinal(owner), before.map(|n| n + 4));
            panic!("oracle failure");
        });
        assert!(
            finished.joined,
            "stage {stage}: actual join must precede failure"
        );
        assert!(finished.result.is_err(), "stage {stage}: no valid result");
    }
}

#[test]
fn fixed_oracle_checks_every_actual_row_and_rejects_non_time_mutations() {
    let shared = super::settings();
    let finished = super::fixture::with_owner(shared.clone(), true, |owner| {
        for input in super::fixture::prepared(&shared, 1..=2) {
            assert!(super::fixture::apply(owner, input));
        }
        capture(owner, 2)
    });
    assert!(finished.joined && finished.owner_created);
    let a = finished.result.unwrap();
    let mut b = a.clone();
    b.reference.next_admission_ordinal += 1;
    assert!(!equivalent(&a, &b), "ordinal is never a time exclusion");
    b = a.clone();
    b.rpi.domain.as_mut().unwrap().rpi_quantity += 1.0;
    assert!(!equivalent(&a, &b), "raw accumulator must match");
    b = a.clone();
    b.families.rows[0].telemetry.recoveries += 1;
    assert!(!equivalent(&a, &b), "only four named telemetry times vary");
    assert!(equivalent(&a, &a));
    b = a.clone();
    b.reference.latest.as_mut().unwrap().published_at_us += 1;
    assert!(
        !equivalent(&a, &b),
        "time qualification requires exact internal links"
    );
    assert!(std::mem::size_of::<[Oracle; 3]>() <= 65536);
}

#[test]
fn actual_full_profile_oracle_checks_all_262144_rows_and_capacity_loss() {
    let shared = super::settings();
    let finished = super::fixture::with_owner(shared.clone(), true, |owner| {
        for input in super::fixture::prepared(&shared, 1..=270336) {
            assert!(super::fixture::apply(owner, input));
        }
        capture(owner, 270336)
    });
    assert!(finished.joined && finished.owner_created);
    let state = finished.result.unwrap();
    assert!(equivalent(&state, &state));
    assert!(oracle::literal(&state));
    let mut corrupt = state.clone();
    for metric in corrupt.rpi.latest.as_mut().unwrap() {
        metric
            .limitations
            .insert(v2_market_observation::LimitationCode::ArithmeticOverflow);
    }
    assert!(
        !oracle::literal(&corrupt),
        "extra limitation is not a valid capacity-only outcome"
    );
    println!(
        "oracle_fixed_three_captures_bytes={}",
        std::mem::size_of::<[Oracle; 3]>()
    );
}

#[test]
fn unconfirmed_cleanup_prevents_the_next_fixture_and_keeps_remaining_unstarted() {
    let mut starts = Vec::new();
    let mut records = [Record::default(); 16];
    let count = run_schedule(|i, _| {
        starts.push(i);
        records[i].started = true;
        i != 3
    });
    assert_eq!(count, 4);
    assert_eq!(starts, [0, 1, 2, 3]);
    assert!(records[..4].iter().all(|r| r.started));
    assert!(records[4..].iter().all(|r| !r.started));
    assert_eq!(run_schedule(|_, _| true), 16);
}

#[test]
fn missing_wall_and_rejected_work_remain_visible_and_invalid() {
    let a = complete(true, 0, 0);
    let b = complete(false, 0, 0);
    assert_eq!(
        difference(a, b),
        Ok((0, 0)),
        "genuine zero samples are present"
    );
    let mut absent = a;
    absent.wall_us = None;
    assert_ne!(format!("{absent:?}"), format!("{a:?}"));
    assert!(difference(absent, b).is_err(), "missing wall is not zero");
    let mut rejected = a;
    rejected.accepted -= 1;
    assert_ne!(format!("{rejected:?}"), format!("{a:?}"));
    assert!(
        difference(rejected, b).is_err(),
        "accepted count cannot be discarded"
    );
}

#[test]
fn signed_zero_in_an_unexpected_scalar_slot_is_never_equivalent() {
    let shared = settings();
    let finished = with_owner(shared.clone(), true, |owner| {
        for input in prepared(&shared, 1..=2) {
            assert!(apply(owner, input));
        }
        capture(owner, 2)
    });
    assert!(finished.joined);
    let genuine = finished.result.unwrap();
    assert!(equivalent(&genuine, &genuine));
    let mut a = genuine.clone();
    let mut b = genuine;
    a.reference
        .latest
        .as_mut()
        .unwrap()
        .spot_perpetual_basis
        .metric
        .value = Some(0.0);
    b.reference
        .latest
        .as_mut()
        .unwrap()
        .spot_perpetual_basis
        .metric
        .value = Some(-0.0);
    assert_eq!(
        a.reference, b.reference,
        "derived equality demonstrates signed-zero weakness"
    );
    assert!(
        !equivalent(&a, &b),
        "literal shapes must refuse both unexpected occupied slots"
    );
}
