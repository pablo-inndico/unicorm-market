use super::{
    RpiContinuationError as Error, RpiContinuationHeader as Header, RpiContinuationRow as Row, *,
};

pub(super) fn ensure(valid: bool, path: &'static str) -> Result<(), Error> {
    if valid {
        Ok(())
    } else {
        Err(Error::Invalid(path))
    }
}
pub(super) fn header(h: &Header, s: &SharedSettingsSnapshot, cut: u64) -> Result<(), Error> {
    if h.capacity > backing::MAX_PROFILE {
        return Err(Error::Unsupported);
    }
    if h.schema_version == 1 {
        return Err(Error::Unsupported);
    }
    ensure(h.schema_version == Header::SCHEMA_VERSION, "schema")?;
    ensure(
        h.settings_revision == s.revision()
            && h.settings_fingerprint == s.fingerprint()
            && h.pair.as_str() == s.pair().as_str(),
        "settings",
    )?;
    ensure(
        s.candidate()
            .observation_policy
            .high_rate_queue_capacity
            .checked_mul(32)
            == Some(h.capacity)
            && h.capacity > 0
            && h.window_us > 0
            && h.window_us == s.candidate().operation_profile().policy.fast_window_us,
        "policy",
    )?;
    ensure(
        h.retained_samples <= h.capacity
            && h.missing_non_rpi
                .checked_add(h.covered_non_rpi)
                .and_then(|n| n.checked_add(h.arithmetic_gaps))
                == Some(h.retained_samples),
        "counts",
    )?;
    ensure(
        h.last_receive_time_us <= cut
            && h.last_sequence
                .is_none_or(|n| n > 0 && n >= h.retained_samples as u64),
        "watermarks",
    )?;
    ensure(
        h.total_quantity.is_finite()
            && h.total_quantity >= 0.0
            && h.rpi_quantity.is_finite()
            && h.rpi_quantity >= 0.0,
        "accumulators",
    )?;
    ensure(
        ExactQuantity {
            words: h.total_words,
        }
        .rounded()
        .map(f64::to_bits)
            == Some(h.total_quantity.to_bits())
            && ExactQuantity { words: h.rpi_words }
                .rounded()
                .map(f64::to_bits)
                == Some(h.rpi_quantity.to_bits()),
        "accumulators.cache",
    )?;
    if !h.arithmetic_invalid {
        ensure(
            h.rpi_words
                .iter()
                .rev()
                .cmp(h.total_words.iter().rev())
                .is_le(),
            "share",
        )?;
    }
    let empty = h.retained_samples == 0;
    ensure(
        empty == h.last_sequence.is_none() && empty == (h.last_receive_time_us == 0),
        "empty",
    )?;
    if empty {
        ensure(
            h.total_quantity.to_bits() == 0
                && h.rpi_quantity.to_bits() == 0
                && h.missing_non_rpi == 0
                && h.covered_non_rpi == 0
                && h.arithmetic_gaps == 0
                && !h.arithmetic_invalid
                && h.total_words == [0; 34]
                && h.rpi_words == [0; 34]
                && h.capacity_loss_until_us == 0
                && h.overflow_until_us == 0,
            "empty.scalars",
        )?;
    }
    let upper = h.last_receive_time_us.saturating_add(h.window_us);
    ensure(
        h.capacity_loss_until_us <= upper && h.overflow_until_us <= upper,
        "deadlines",
    )
}

pub(super) fn row(v: Row, h: &Header, previous: Option<u64>) -> Result<(), Error> {
    ensure(
        v.receive_time_us > h.last_receive_time_us.saturating_sub(h.window_us)
            && v.receive_time_us <= h.last_receive_time_us
            && previous.is_none_or(|p| v.receive_time_us >= p),
        "row.time",
    )?;
    ensure(
        v.total_quantity.is_finite()
            && v.total_quantity >= 0.0
            && v.rpi_quantity
                .is_none_or(|r| r.is_finite() && r >= 0.0 && r <= v.total_quantity),
        "row.quantity",
    )?;
    ensure(
        match v.rpi_quantity {
            Some(_) => !v.missing_provider_quantity,
            None if v.missing_provider_quantity => true,
            None => {
                v.total_quantity.to_bits() == 0
                    && h.overflow_until_us >= v.receive_time_us.saturating_add(h.window_us)
            }
        },
        "row.kind",
    )
}
