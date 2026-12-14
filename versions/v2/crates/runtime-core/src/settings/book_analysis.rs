//! Canonical book-analysis policy and append-only Settings schema10 support.
use super::*;

pub(super) const SCHEMA_VERSION: u32 = 10;

/// Analysis configuration inside the COMPLETE shared Settings candidate.
#[derive(Clone, Debug, PartialEq)]
pub struct BookAnalysisPolicy {
    pub enabled: bool,
    pub band_edges_bps: Vec<BasisPoints>,
    pub sample_cadence_us: DurationMicros,
    pub concentration_min_share: Fraction,
    pub persistence_min_coverage_bps: u16,
    pub depletion_trigger_fraction: Fraction,
    pub recovery_fraction: Fraction,
}

impl Default for BookAnalysisPolicy {
    fn default() -> Self {
        Self {
            enabled: false,
            band_edges_bps: vec![5., 10., 25., 50., 100.],
            sample_cadence_us: 100_000,
            concentration_min_share: 0.25,
            persistence_min_coverage_bps: 9000,
            depletion_trigger_fraction: 0.20,
            recovery_fraction: 0.90,
        }
    }
}

impl BookAnalysisPolicy {
    /// Validate this policy against its actual fast window without cloning Settings.
    /// The complete candidate is still validated by the existing Apply authority.
    pub fn valid(&self, fast_window_us: DurationMicros) -> bool {
        let fraction = |x: f64| x.is_finite() && x > 0. && x <= 1.;
        !self.band_edges_bps.is_empty()
            && self.band_edges_bps.len() <= 8
            && self.band_edges_bps.iter().all(|x| x.is_finite() && *x > 0.)
            && self.band_edges_bps.windows(2).all(|x| x[0] < x[1])
            && self.sample_cadence_us > 0
            && self.sample_cadence_us.checked_mul(2).is_some()
            && fast_window_us
                .div_ceil(self.sample_cadence_us)
                .checked_add(1)
                .is_some_and(|count| count <= 4096)
            && fraction(self.concentration_min_share)
            && (1..=10000).contains(&self.persistence_min_coverage_bps)
            && fraction(self.depletion_trigger_fraction)
            && fraction(self.recovery_fraction)
    }
}

pub(super) fn fields(candidate: &SettingsCandidate) -> [String; 7] {
    let p = &candidate.book_analysis;
    [
        u8::from(p.enabled).to_string(),
        p.band_edges_bps
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(","),
        p.sample_cadence_us.to_string(),
        p.concentration_min_share.to_string(),
        p.persistence_min_coverage_bps.to_string(),
        p.depletion_trigger_fraction.to_string(),
        p.recovery_fraction.to_string(),
    ]
}

pub(super) fn decode(fields: &[&str], schema: u32) -> Result<BookAnalysisPolicy, SettingsError> {
    if !matches!(schema, SCHEMA_VERSION | adaptive_model::SCHEMA_VERSION) {
        return Ok(BookAnalysisPolicy::default());
    }
    let parse = |i: usize| {
        fields[i]
            .parse::<f64>()
            .map_err(|_| SettingsError::CorruptRecord)
    };
    Ok(BookAnalysisPolicy {
        enabled: match fields[73] {
            "0" => false,
            "1" => true,
            _ => return Err(SettingsError::CorruptRecord),
        },
        band_edges_bps: fields[74]
            .split(',')
            .map(|x| x.parse().map_err(|_| SettingsError::CorruptRecord))
            .collect::<Result<_, _>>()?,
        sample_cadence_us: fields[75]
            .parse()
            .map_err(|_| SettingsError::CorruptRecord)?,
        concentration_min_share: parse(76)?,
        persistence_min_coverage_bps: fields[77]
            .parse()
            .map_err(|_| SettingsError::CorruptRecord)?,
        depletion_trigger_fraction: parse(78)?,
        recovery_fraction: parse(79)?,
    })
}

pub(super) fn hash(candidate: &SettingsCandidate) -> u64 {
    let mut bytes =
        fingerprint::canonical_v8_bytes(candidate).replacen("settings-v8", "settings-v10", 1);
    for field in positioning::fields(candidate)
        .into_iter()
        .chain(fields(candidate))
    {
        bytes.push('|');
        bytes.push_str(&field);
    }
    fingerprint::fnv1a64(bytes.as_bytes())
}
