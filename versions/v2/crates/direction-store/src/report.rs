use super::*;
use v2_measurement_storage::PinnedRead;

/// A committed direction snapshot held until the guard drops. Acquire before
/// reading Shadow, then release both readers before computing report statistics.
pub struct DirectionReport<'a>(PinnedRead<'a>);

impl SqliteDirectionLog {
    /// Fix the insertion high-water and take a shared rollback-journal lock.
    pub fn pin_report(&self) -> Result<DirectionReport<'_>, StoreError> {
        Ok(DirectionReport(PinnedRead::new(
            &self.connection,
            Lane::Direction,
        )?))
    }

    /// Bounded compatibility view with minimum and maximum included row IDs.
    pub fn report_rows(
        &self,
        scope: &str,
        fingerprint: u64,
        until: u64,
        limit: usize,
    ) -> Result<(i64, i64, Vec<LogRecord>), StoreError> {
        let page = self
            .pin_report()?
            .report_page(scope, fingerprint, until, limit)?;
        Ok((page.coverage.first_id, page.coverage.last_id, page.rows))
    }
}

impl DirectionReport<'_> {
    /// Latest verified rows observed through the cutoff, in observation order.
    pub fn report_page(
        &self,
        scope: &str,
        fingerprint: u64,
        until: u64,
        limit: usize,
    ) -> Result<ReportPage<LogRecord>, StoreError> {
        self.0.page("scope,record", until, limit, |r| {
            let identity: Option<String> = r.get(2)?;
            let record = codec::decode(&r.get::<_, String>(3)?).map_err(StoreError::Record)?;
            if identity.as_deref() != Some(scope)
                || record.settings_fingerprint != fingerprint
                || record.instant_us != r.get::<_, u64>(1)?
            {
                return Err(StoreError::Database(
                    "unverified direction record scope or time".into(),
                ));
            }
            Ok(record)
        })
    }
}
