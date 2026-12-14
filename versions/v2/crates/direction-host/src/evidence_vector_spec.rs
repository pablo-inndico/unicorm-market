use crate::scenario_spec::sustained;
use crate::{Call, evidence_vector};

#[test]
fn a_rising_trend_leans_the_role_nets_up_and_the_mirror_leans_them_down() {
    let sided = |up: f64| {
        let records = sustained(up);
        let record = records
            .iter()
            .find(|record| matches!(record.call(), Call::Side { .. }))
            .expect("a side");
        evidence_vector(record)
    };
    let (rise, fall) = (sided(1.0), sided(-1.0));
    let value = |vector: &[(&str, f64)], name: &str| {
        vector.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
    };
    assert!(value(&rise, "thesis").unwrap() > 0.0);
    assert!(value(&fall, "thesis").unwrap() < 0.0);
    assert!(rise.iter().all(|(_, v)| v.is_finite()));
}

#[test]
fn the_derived_readings_carry_their_declared_sign() {
    let record = crate::measure_spec::measured("direction.mode = measure").unwrap();
    let vector = evidence_vector(&record);
    // The fixture has more buy liquidations: that leans down.
    let liquidations = vector.iter().find(|(n, _)| *n == "liquidations").unwrap().1;
    assert!(liquidations < 0.0);
    // Spot above the perpetual leans up.
    assert!(vector.iter().find(|(n, _)| *n == "basis").unwrap().1 > 0.0);
}
