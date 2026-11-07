use super::{
    RpiContinuationError as Error, RpiContinuationHeader as Header, RpiContinuationRow as Row, *,
};

/// Cold transactional restore: one destination backing, never live replay or sum reconstruction.
pub struct RpiRestoreBuilder {
    header: Header,
    settings: SharedSettingsSnapshot,
    target: RpiExecutedReducer,
    previous: Option<u64>,
    missing: usize,
    covered: usize,
    gaps: usize,
    observed_total: ExactQuantity,
    observed_rpi: ExactQuantity,
    failed: bool,
}
impl RpiRestoreBuilder {
    pub fn new(
        header: Header,
        settings: &SharedSettingsSnapshot,
        cut: UnixMicros,
    ) -> Result<Self, Error> {
        validation::header(&header, settings, cut)?;
        Ok(Self {
            target: RpiExecutedReducer::new(header.window_us, header.capacity)
                .ok_or(Error::Invalid("policy"))?,
            header,
            settings: settings.clone(),
            previous: None,
            missing: 0,
            covered: 0,
            gaps: 0,
            observed_total: ExactQuantity::default(),
            observed_rpi: ExactQuantity::default(),
            failed: false,
        })
    }
    #[must_use]
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    /// Every rejected/excess row permanently invalidates this builder.
    pub fn push(&mut self, row: Row) -> Result<(), Error> {
        if self.failed {
            return Err(Error::Invalid("restore.failed"));
        }
        self.failed = true;
        validation::ensure(
            self.target.values.len() < self.header.retained_samples,
            "restore.excess",
        )?;
        validation::row(row, &self.header, self.previous)?;
        validation::ensure(
            self.observed_total.checked_add(row.total_quantity)
                && self
                    .observed_rpi
                    .checked_add(row.rpi_quantity.unwrap_or_default()),
            "restore.sums",
        )?;
        if row.rpi_quantity.is_some() {
            self.covered += 1;
        } else if row.missing_provider_quantity {
            self.missing += 1;
        } else {
            self.gaps += 1;
        }
        self.previous = Some(row.receive_time_us);
        self.target.values.push_back(row.into());
        self.failed = false;
        Ok(())
    }
    pub fn finish(mut self) -> Result<RpiExecutedReducer, Error> {
        validation::ensure(!self.failed, "restore.failed")?;
        let h = self.header;
        validation::ensure(
            self.target.values.len() == h.retained_samples
                && self.missing == h.missing_non_rpi
                && self.covered == h.covered_non_rpi
                && self.gaps == h.arithmetic_gaps
                && self.previous == h.last_sequence.map(|_| h.last_receive_time_us),
            "restore.counts",
        )?;
        validation::ensure(
            h.arithmetic_invalid
                || (self.observed_total.words == h.total_words
                    && self.observed_rpi.words == h.rpi_words),
            "restore.sums",
        )?;
        self.target.arithmetic = ArithmeticState {
            total: ExactQuantity {
                words: h.total_words,
            },
            rpi: ExactQuantity { words: h.rpi_words },
            total_quantity: h.total_quantity,
            rpi_quantity: h.rpi_quantity,
            gaps: h.arithmetic_gaps,
            invalid: h.arithmetic_invalid,
        };
        self.target.missing_non_rpi = h.missing_non_rpi;
        self.target.covered_non_rpi = h.covered_non_rpi;
        self.target.last_sequence = h.last_sequence;
        self.target.last_receive_time_us = h.last_receive_time_us;
        self.target.capacity_loss_until_us = h.capacity_loss_until_us;
        self.target.overflow_until_us = h.overflow_until_us;
        Ok(self.target)
    }
}
