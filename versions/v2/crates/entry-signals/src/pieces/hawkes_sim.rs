#![cfg(test)]
//! Deterministic synthetic event series with known Hawkes parameters.

/// SplitMix64 stream of uniforms in `(0, 1)`.
struct Uniform(u64);

impl Uniform {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1_u64 << 53) as f64 + f64::EPSILON
    }

    fn wait(&mut self, rate_per_s: f64) -> f64 {
        -self.next().ln() / rate_per_s
    }
}

/// Event times, in microseconds from zero, of a self-exciting process over
/// `seconds`: immigrants arrive at `baseline_per_s` and every event leaves
/// on average `branching` children after exponential delays of rate
/// `decay_per_s`. A branching of zero is a Poisson series.
pub(crate) fn series(
    seed: u64,
    baseline_per_s: f64,
    branching: f64,
    decay_per_s: f64,
    seconds: f64,
) -> Vec<u64> {
    let mut uniform = Uniform(seed);
    let mut events = Vec::new();
    let mut at = uniform.wait(baseline_per_s);
    while at < seconds {
        events.push(at);
        at += uniform.wait(baseline_per_s);
    }
    let mut parent = 0;
    while parent < events.len() {
        let mut mass = uniform.wait(1.0);
        while mass < branching {
            let child = events[parent] + uniform.wait(decay_per_s);
            if child < seconds {
                events.push(child);
            }
            mass += uniform.wait(1.0);
        }
        parent += 1;
    }
    events.sort_by(f64::total_cmp);
    events.iter().map(|at| (at * 1e6) as u64).collect()
}
