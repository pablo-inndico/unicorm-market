use v2_market_observation::liquidation::LiquidationWindowView;

pub(super) fn first_difference(
    a: LiquidationWindowView,
    b: LiquidationWindowView,
) -> Option<&'static str> {
    macro_rules! fields {
        ($($field:ident),+) => { $(if a.$field != b.$field { return Some(concat!("result.", stringify!($field))); })+ };
    }
    fields!(
        formula_version,
        rate_basis,
        window_us,
        assessed_at_us,
        source,
        first_receive_time_us,
        last_receive_time_us,
        last_input_receive_time_us,
        covered_span_us,
        retained_samples,
        limitations,
        availability
    );
    for (index, (a, b)) in a.sides.into_iter().zip(b.sides).enumerate() {
        if a.notional.map(f64::to_bits) != b.notional.map(f64::to_bits) {
            return Some(if index == 0 {
                "result.sides[0].notional"
            } else {
                "result.sides[1].notional"
            });
        }
        if a.intensity.map(f64::to_bits) != b.intensity.map(f64::to_bits) {
            return Some(if index == 0 {
                "result.sides[0].intensity"
            } else {
                "result.sides[1].intensity"
            });
        }
        if a.side != b.side || a.samples != b.samples || a.limitations != b.limitations {
            return Some(if index == 0 {
                "result.sides[0].quality"
            } else {
                "result.sides[1].quality"
            });
        }
    }
    None
}
