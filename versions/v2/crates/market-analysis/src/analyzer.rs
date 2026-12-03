use crate::{BookImbalance, BookPersistence, BookProfile, BookRecovery, BookStructure};
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::SharedSettingsSnapshot;

/// Pure replaceable composition. Scheduling/I/O belongs to the outer runtime.
/// This owner never starts a thread, socket, recorder or estimator.
pub struct BookAnalyzer {
    settings: SharedSettingsSnapshot,
    profile: BookProfile,
    imbalance: BookImbalance,
    structure: BookStructure,
    persistence: BookPersistence,
    recovery: BookRecovery,
    latest: Option<Arc<BookAnalysisSnapshot>>,
    last_error: Option<AnalysisError>,
    watermark: Option<(String, u64, u64)>,
    barrier: Option<(String, u64, u64)>,
}
impl BookAnalyzer {
    /// Requested retained storage; includes the shared Settings allocation once.
    pub fn requested_owned_bytes(&self) -> Option<usize> {
        let bytes = std::mem::size_of::<Self>()
            + 16
            + self.persistence.retained_heap_bytes()
            + self.recovery.retained_heap_bytes()
            + self
                .latest
                .as_ref()
                .map_or(0, |s| s.requested_owned_bytes())
            + self.watermark.as_ref().map_or(0, |s| s.0.capacity())
            + self.barrier.as_ref().map_or(0, |s| s.0.capacity());
        bytes.checked_add(self.settings.requested_allocation_bytes()?)
    }
    pub fn new(settings: SharedSettingsSnapshot) -> Self {
        Self {
            profile: BookProfile::new(settings.clone()),
            imbalance: BookImbalance::new(settings.clone()),
            structure: BookStructure::new(settings.clone()),
            persistence: BookPersistence::new(settings.clone()),
            recovery: BookRecovery::new(settings.clone()),
            settings,
            latest: None,
            last_error: None,
            watermark: None,
            barrier: None,
        }
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    pub fn last_error(&self) -> Option<AnalysisError> {
        self.last_error
    }
    /// Expired or future-assessed cached data is never returned as current.
    pub fn latest_at(&self, as_of_us: u64) -> Option<&Arc<BookAnalysisSnapshot>> {
        self.latest.as_ref().filter(|v| {
            as_of_us >= v.identity.assessed_at_us
                && as_of_us
                    .checked_sub(v.identity.received_at_us)
                    .is_some_and(|age| age <= self.settings.candidate().stale_after_us)
        })
    }
    pub fn invalidate(&mut self) {
        self.persistence.invalidate();
        self.recovery.invalidate();
        self.latest = None;
    }
    pub fn assess(
        &mut self,
        input: &BookInput,
        as_of_us: u64,
    ) -> Result<Arc<BookAnalysisSnapshot>, AnalysisError> {
        match self.calculate(input, as_of_us) {
            Ok(value) => {
                let result = Arc::new(value);
                self.watermark = Some((
                    input.route.clone(),
                    input.market.source_generation,
                    input.market.last_update_id,
                ));
                self.barrier = None;
                self.latest = Some(result.clone());
                self.last_error = None;
                Ok(result)
            }
            Err(error) => {
                let old_job = self.latest.as_ref().is_some_and(|v| {
                    v.identity.route == input.route
                        && (input.market.source_generation < v.identity.source_generation
                            || (input.market.source_generation == v.identity.source_generation
                                && input.market.last_update_id < v.identity.sequence))
                });
                if !old_job
                    && !matches!(
                        error,
                        AnalysisError::ForeignSettings
                            | AnalysisError::Duplicate
                            | AnalysisError::BeforeCadence
                            | AnalysisError::OutOfOrder
                            | AnalysisError::UnsupportedSchema
                            | AnalysisError::FutureInput
                    )
                {
                    self.invalidate();
                    self.last_error = Some(error);
                    self.barrier = Some((
                        input.route.clone(),
                        input.market.source_generation,
                        input.market.last_update_id,
                    ));
                }
                Err(error)
            }
        }
    }
    fn calculate(
        &mut self,
        input: &BookInput,
        as_of_us: u64,
    ) -> Result<BookAnalysisSnapshot, AnalysisError> {
        let frame = input.admit(&self.settings, as_of_us)?;
        for (limit, inclusive) in [(&self.watermark, false), (&self.barrier, true)] {
            if let Some((route, generation, sequence)) = limit {
                if route == &input.route
                    && (input.market.source_generation < *generation
                        || (input.market.source_generation == *generation
                            && (input.market.last_update_id < *sequence
                                || (inclusive && input.market.last_update_id == *sequence))))
                {
                    return Err(AnalysisError::OutOfOrder);
                }
            }
        }
        let profile = self.profile.calculate(&frame)?;
        let imbalance = self.imbalance.calculate(&profile)?;
        let structure = self.structure.calculate(&profile)?;
        let persistence = self.persistence.update(&frame, &profile)?;
        let recovery = self.recovery.update(&frame)?;
        Ok(BookAnalysisSnapshot {
            schema_version: BOOK_ANALYSIS_SCHEMA_VERSION,
            identity: profile.identity.clone(),
            profile,
            imbalance,
            structure,
            persistence,
            recovery,
        })
    }
}
