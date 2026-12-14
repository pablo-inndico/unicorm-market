use v2_operation_settings::ConvictionSettings;

use super::Conviction;

const S: u64 = 1_000_000;

fn keys() -> ConvictionSettings {
    ConvictionSettings {
        sample_us: S,
        min_samples: 10,
        min_components: 2,
        ..ConvictionSettings::default()
    }
}

/// Twenty seconds of readings `a` and `b` alternating around zero.
fn warmed() -> Conviction {
    let mut conviction = Conviction::new(keys());
    for s in 0..20 {
        let wiggle = if s % 2 == 0 { 1.0 } else { -1.0 };
        conviction.observe(s * S, &[("a", wiggle), ("b", wiggle)]);
    }
    conviction
}

#[test]
fn readings_far_above_their_day_make_a_full_conviction_up() {
    let mut conviction = warmed();
    let reading = conviction
        .observe(30 * S, &[("a", 50.0), ("b", 50.0)])
        .expect("read");
    // Median 1, MAD 2: both z-scores clip at +3, a full conviction.
    assert!((reading.value - 1.0).abs() < 1e-12);
}

#[test]
fn readings_that_disagree_cancel() {
    let mut conviction = Conviction::new(keys());
    for s in 0..20 {
        let x = s as f64;
        conviction.observe(s * S, &[("up", x), ("down", x)]);
    }
    // "up" far above its day, "down" far below: z +3 and -3.
    let reading = conviction
        .observe(30 * S, &[("up", 100.0), ("down", -100.0)])
        .unwrap();
    assert!(reading.value.abs() < 1e-12, "{}", reading.value);
    assert_eq!(reading.scores.len(), 2);
}

#[test]
fn too_few_readings_or_samples_read_nothing() {
    let mut conviction = Conviction::new(keys());
    assert!(conviction.observe(0, &[("a", 1.0), ("b", 1.0)]).is_none());
    let mut warm = warmed();
    assert!(
        warm.observe(30 * S, &[("a", 1.0)]).is_none(),
        "one component"
    );
}

#[test]
fn the_rank_places_the_size_in_its_day() {
    let mut conviction = Conviction::new(keys());
    for s in 0..40 {
        let x = s as f64;
        conviction.observe(s * S, &[("a", x), ("b", x)]);
    }
    let reading = conviction
        .observe(41 * S, &[("a", 1_000.0), ("b", 1_000.0)])
        .unwrap();
    assert_eq!(reading.rank, Some(1.0));
}

#[test]
fn a_resumed_day_scores_at_once() {
    let keys = v2_operation_settings::ConvictionSettings {
        min_samples: 5,
        min_components: 1,
        ..v2_operation_settings::ConvictionSettings::default()
    };
    let mut first = super::Conviction::new(keys);
    let step = keys.sample_us;
    for i in 0..6u64 {
        first.observe(i * step, &[("thesis", i as f64)]);
    }
    let (readings, sizes) = first.day();
    assert_eq!(readings[0].1.len(), 6);
    let mut second = super::Conviction::new(keys);
    second.resume(readings, sizes);
    let reading = second
        .observe(7 * step, &[("thesis", 10.0)])
        .expect("scored");
    // Median 3, MAD 2: (10 - 3) / (1.4826 x 2).
    assert!((reading.scores[0].1 - 7.0 / 2.9652).abs() < 1e-9);
}

#[test]
fn a_family_counts_once_however_many_readings_it_has() {
    let mut conviction = Conviction::new(keys());
    let names = ["ofi", "sweep", "sweep@thesis", "floor"];
    for s in 0..20 {
        let wiggle = if s % 2 == 0 { 1.0 } else { -1.0 };
        let vector: Vec<(&'static str, f64)> = names.iter().map(|n| (*n, wiggle)).collect();
        conviction.observe(s * S, &vector);
    }
    // Book (ofi, sweep) and flow (sweep@thesis) far up; levels (floor) far down.
    let reading = conviction
        .observe(
            30 * S,
            &[
                ("ofi", 50.0),
                ("sweep", 50.0),
                ("sweep@thesis", 50.0),
                ("floor", -50.0),
            ],
        )
        .unwrap();
    // Three families: (+1 + 1 - 1) / 3; equal weights per reading gave 0.5.
    assert!(
        (reading.value - 1.0 / 3.0).abs() < 1e-12,
        "{}",
        reading.value
    );
}

#[test]
fn a_slow_reading_held_high_counts_as_no_change() {
    let keys = ConvictionSettings {
        change_us: 5 * S,
        ..keys()
    };
    let mut conviction = Conviction::new(keys);
    for s in 0..30 {
        // The context stepped up once and stays there; the fast reading wiggles.
        let level = if s < 10 { 0.0 } else { 1.0 };
        let wiggle = if s % 2 == 0 { 1.0 } else { -1.0 };
        conviction.observe(s * S, &[("context_0", level), ("ofi", wiggle)]);
    }
    let reading = conviction
        .observe(30 * S, &[("context_0", 1.0), ("ofi", 1.0)])
        .unwrap();
    let context = reading
        .scores
        .iter()
        .find(|(n, _)| *n == "context_0")
        .unwrap();
    assert!(
        context.1.abs() < 1e-12,
        "held level, no change: {}",
        context.1
    );
}
