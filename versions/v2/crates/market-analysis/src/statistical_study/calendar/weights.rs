use super::*;
pub(super) struct Geometry {
    knots: Vec<u64>,
    picks: Vec<(usize, usize)>,
    brownian: Vec<f64>,
    width: u64,
}
impl Geometry {
    pub fn new(times: &[u64], width: u64) -> Result<Self, InputReason> {
        if times.is_empty() || times.len() > 642 || width == 0 {
            return Err(InputReason::WrongScope);
        }
        let mut knots = Vec::new();
        let mut picks = Vec::new();
        let mut brownian = Vec::new();
        knots
            .try_reserve_exact(2 * times.len())
            .map_err(|_| InputReason::Capacity)?;
        for t in times {
            let relative = t.checked_sub(times[0]).ok_or(InputReason::OutOfOrder)?;
            knots.push(relative);
            knots.push(relative.checked_add(width).ok_or(InputReason::OutOfRange)?);
        }
        knots.sort_unstable();
        knots.dedup();
        picks
            .try_reserve_exact(times.len())
            .map_err(|_| InputReason::Capacity)?;
        for t in times {
            let t = t - times[0];
            picks.push((
                knots
                    .binary_search(&t)
                    .map_err(|_| InputReason::WrongScope)?,
                knots
                    .binary_search(&(t + width))
                    .map_err(|_| InputReason::WrongScope)?,
            ));
        }
        brownian
            .try_reserve_exact(knots.len())
            .map_err(|_| InputReason::Capacity)?;
        brownian.resize(knots.len(), 0.);
        Ok(Self {
            knots,
            picks,
            brownian,
            width,
        })
    }
    pub fn fill(
        &mut self,
        mut normal: impl FnMut() -> f64,
        out: &mut [f64],
    ) -> Result<(), InputReason> {
        if out.len() != self.picks.len() {
            return Err(InputReason::WrongScope);
        }
        self.brownian[0] = 0.;
        for i in 1..self.knots.len() {
            let dt = (self.knots[i] - self.knots[i - 1]) as f64 / self.width as f64;
            self.brownian[i] = self.brownian[i - 1] + dt.sqrt() * normal();
        }
        for (out, (a, b)) in out.iter_mut().zip(&self.picks) {
            *out = self.brownian[*b] - self.brownian[*a];
            if !out.is_finite() {
                return Err(InputReason::NonFinite);
            }
        }
        Ok(())
    }
}
pub(super) struct Gaussian {
    seed: u64,
    spare: Option<f64>,
}
impl Gaussian {
    pub fn new(seed: u64) -> Self {
        Self { seed, spare: None }
    }
    fn uniform(&mut self) -> f64 {
        self.seed = self.seed.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^= z >> 31;
        ((z >> 11) as f64 + 1.) / ((1u64 << 53) as f64 + 2.)
    }
    pub fn sample(&mut self) -> f64 {
        if let Some(x) = self.spare.take() {
            return x;
        }
        let radius = (-2. * self.uniform().ln()).sqrt();
        let (sin, cos) = (std::f64::consts::TAU * self.uniform()).sin_cos();
        self.spare = Some(radius * sin);
        radius * cos
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar_v3_gaussian_geometry_keeps_covariance_across_strata_and_real_gaps() {
        // Last intended slot before a36h boundary and the next stratum's first.
        let mut g = Geometry::new(&[128_865, 129_600, 150_000], 6050).unwrap();
        let mut covariance = [[0.; 3]; 3];
        for basis in 0..g.knots.len() - 1 {
            let mut i = 0;
            let mut weights = [0.; 3];
            g.fill(
                || {
                    let x = if i == basis { 1. } else { 0. };
                    i += 1;
                    x
                },
                &mut weights,
            )
            .unwrap();
            for a in 0..3 {
                for b in 0..3 {
                    covariance[a][b] += weights[a] * weights[b];
                }
            }
        }
        assert!((covariance[0][0] - 1.).abs() < 1e-12);
        assert!((covariance[0][1] - (1. - 735. / 6050.)).abs() < 1e-12);
        assert!(
            covariance[0][2].abs() < 1e-12,
            "a long gap must not become adjacency"
        );
    }
}
