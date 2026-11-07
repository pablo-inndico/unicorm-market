//! Actual volatile parent metadata; not a durable capture or producer fence.
use super::state::OwnerState;
use crate::observation_pipeline::{
    family_state::continuation::FamilyContinuationState,
    open_interest_owner::continuation::OpenInterestShellState,
    reference_owner::continuation::ReferenceShellState,
    rpi_trade::continuation::{RpiShellCapture, RpiShellState},
    shell_state::ShellStateError,
};
use std::{
    collections::hash_map::RandomState,
    hash::BuildHasher,
    sync::atomic::{AtomicU64, Ordering},
};
use v2_market_observation::continuation::{ContinuationError, ProcessingFence};
use v2_market_observation::continuation::{
    ContinuationInstanceId, ProcessingClock, ProcessingTicket,
};
use v2_market_observation::{RpiContinuationError, RpiContinuationRow};
use v2_runtime_core::SharedSettingsSnapshot;

static NEXT_INSTANCE: AtomicU64 = AtomicU64::new(1);
pub(in crate::observation_pipeline) mod codec;
#[cfg(test)]
pub(in crate::observation_pipeline) mod control_spec;
#[cfg(test)]
pub(in crate::observation_pipeline) mod custody_support;
mod service;

/// Cold process-local uniqueness only. Storage must separately reject namespace
/// collisions across processes before committing any artifact.
pub(super) fn fresh_clock() -> Option<ProcessingClock> {
    let epoch = NEXT_INSTANCE
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
        .ok()?;
    let nonce = RandomState::new().hash_one(std::process::id()).max(1);
    Some(ProcessingClock::new(
        ContinuationInstanceId::new(nonce, epoch).ok()?,
    ))
}

pub(super) fn begin(clock: &mut Option<ProcessingClock>) -> Option<ProcessingTicket> {
    clock.as_mut()?.begin().ok()
}

/// Metadata failure disables continuation, never the existing live operation.
pub(super) fn finish(clock: &mut Option<ProcessingClock>, ticket: Option<ProcessingTicket>) {
    if let (Some(clock), Some(ticket)) = (clock, ticket) {
        let _ = clock.complete(ticket);
    }
}

pub(super) fn invalidate(clock: &mut Option<ProcessingClock>) {
    if let Some(clock) = clock {
        clock.invalidate();
    }
}

/// Original rows, not Rust memory-layout serialization or a persisted format.
#[derive(Clone, Copy)]
struct PrefixRow([u64; 4]);
impl From<RpiContinuationRow> for PrefixRow {
    fn from(v: RpiContinuationRow) -> Self {
        Self([
            v.receive_time_us,
            v.total_quantity.to_bits(),
            v.rpi_quantity.map_or(0, f64::to_bits),
            u64::from(v.rpi_quantity.is_some()) | (u64::from(v.missing_provider_quantity) << 1),
        ])
    }
}
impl From<PrefixRow> for RpiContinuationRow {
    fn from(PrefixRow(v): PrefixRow) -> Self {
        Self {
            receive_time_us: v[0],
            total_quantity: f64::from_bits(v[1]),
            rpi_quantity: (v[3] & 1 != 0).then(|| f64::from_bits(v[2])),
            missing_provider_quantity: v[3] & 2 != 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ParentCaptureError {
    Invalid(&'static str),
    Clock(ContinuationError),
    Shell(ShellStateError),
}
impl From<ContinuationError> for ParentCaptureError {
    fn from(v: ContinuationError) -> Self {
        Self::Clock(v)
    }
}
impl From<ShellStateError> for ParentCaptureError {
    fn from(v: ShellStateError) -> Self {
        Self::Shell(v)
    }
}

/// Read-only through the sealed capture's AsRef boundary. A copied descriptor
/// is data, never independent authority for a completed phase or stored seed.
pub(in crate::observation_pipeline) struct ParentCaptureHeader {
    pub settings: SharedSettingsSnapshot,
    pub fence: ProcessingFence,
    pub admitted_at_us: u64,
    pub reference: ReferenceShellState,
    pub open_interest: OpenInterestShellState,
    pub families: FamilyContinuationState,
    pub rpi: RpiShellState,
}

/// One actual parent phase. This is NOT a committed seed, queue restoration,
/// producer fence, full-history certificate or child-service readiness claim.
pub(in crate::observation_pipeline) struct ParentCapture {
    header: ParentCaptureHeader,
    rpi: RpiShellCapture,
    prefix: Box<[PrefixRow]>,
    offset: usize,
    // Last field: the TEST witness observes preceding capture-field destruction.
    #[cfg(test)]
    tail: Option<custody_support::Tail>,
}
impl AsRef<ParentCaptureHeader> for ParentCapture {
    fn as_ref(&self) -> &ParentCaptureHeader {
        &self.header
    }
}
impl ParentCapture {
    /// Original idle/terminal validity, without consuming rows or refreshing time.
    pub(in crate::observation_pipeline) fn validate(&self) -> Result<(), RpiContinuationError> {
        self.rpi.validate()
    }
    /// Actor-owned cancellation; no prefix/directory ownership escapes.
    pub(in crate::observation_pipeline) fn cancel(&self) {
        self.rpi.cancel();
    }
}
impl TryFrom<&OwnerState> for ParentCapture {
    type Error = ParentCaptureError;
    /// Capture on the owning thread between completed units. No refresh, receiver
    /// poll, external status read, I/O or complete retained-window clone.
    fn try_from(owner: &OwnerState) -> Result<Self, Self::Error> {
        if owner
            .settings
            .candidate()
            .observation_policy
            .global_account_ratio_sampler
        {
            return Err(ParentCaptureError::Invalid(
                "parent.f1_continuation_unsupported",
            ));
        }
        if owner.failed || owner.disposal_failed {
            return Err(ParentCaptureError::Invalid("parent.failed"));
        }
        if owner.shutdown_started.is_some()
            || owner.ingress.is_closed()
            || !owner.running.load(Ordering::Acquire)
        {
            return Err(ParentCaptureError::Invalid("parent.closing"));
        }
        if owner.current.is_some()
            || owner.current_audit.is_some()
            || owner.losses.is_some()
            || owner.loss_cursor != 0
            || owner.loss_in_flight
            || owner.timer_active
            || owner.timer_recorder.is_some()
        {
            return Err(ParentCaptureError::Invalid("parent.retained_work"));
        }
        let fence = owner
            .processing
            .as_ref()
            .ok_or(ParentCaptureError::Invalid("parent.clock_missing"))?
            .current_fence()?;
        let admitted_at_us = crate::now_us();
        let settings = &owner.settings;
        // Start the existing deadline before fixed copies and initial prefix.
        let mut rpi = RpiShellCapture::try_from((&owner.rpi_trade, settings, admitted_at_us))?;
        let reference =
            ReferenceShellState::try_from((&owner.reference, settings, admitted_at_us))?;
        let open_interest =
            OpenInterestShellState::try_from((&owner.open_interest, settings, admitted_at_us))?;
        let families = FamilyContinuationState::try_from((
            owner.families.as_slice(),
            settings,
            admitted_at_us,
        ))?;
        let header = ParentCaptureHeader {
            settings: settings.clone(),
            fence,
            admitted_at_us,
            reference,
            open_interest,
            families,
            rpi: rpi.state.clone(),
        };
        // Local restore APIs allow equivalent deserialized settings. A real
        // parent capture is stronger: every role must share its actual Arc.
        if header.fence != owner.processing.as_ref().unwrap().current_fence()?
            || header.admitted_at_us != admitted_at_us
            || [
                &header.settings,
                &header.reference.settings,
                &header.open_interest.settings,
                &header.open_interest.history_ledger.settings,
                &header.families.settings,
                &header.rpi.settings,
            ]
            .into_iter()
            .any(|s| !std::sync::Arc::ptr_eq(s, settings))
        {
            return Err(ParentCaptureError::Invalid("parent.composite_scope"));
        }
        let count = header
            .rpi
            .domain
            .map_or(0, |h| h.retained_samples.min(2048));
        let mut prefix = Vec::with_capacity(count);
        for _ in 0..count {
            let row = rpi
                .next()
                .ok_or(ParentCaptureError::Invalid("parent.prefix.truncated"))?
                .map_err(ShellStateError::from)?;
            prefix.push(PrefixRow::from(row));
        }
        // Do NOT read to None: even empty/full-prefix captures retain terminal
        // control validation after return. Copied prefix tags need no rescan.
        Ok(Self {
            header,
            rpi,
            prefix: prefix.into_boxed_slice(),
            offset: 0,
            #[cfg(test)]
            tail: None,
        })
    }
}
impl Iterator for ParentCapture {
    type Item = Result<RpiContinuationRow, RpiContinuationError>;
    fn next(&mut self) -> Option<Self::Item> {
        if let Some(row) = self.prefix.get(self.offset).copied() {
            self.offset += 1;
            return Some(Ok(row.into()));
        }
        self.rpi.next()
    }
}
impl std::iter::FusedIterator for ParentCapture {}

#[cfg(test)]
mod spec {
    use super::*;
    #[test]
    fn compact_prefix_preserves_both_zero_bits_optional_presence_and_missing_flag() {
        for total in [0.0f64, -0.0, 1.5] {
            for rpi in [None, Some(0.0f64), Some(-0.0), Some(1.5)] {
                for missing in [false, true] {
                    let row = RpiContinuationRow {
                        receive_time_us: u64::MAX,
                        total_quantity: total,
                        rpi_quantity: rpi,
                        missing_provider_quantity: missing,
                    };
                    let round = RpiContinuationRow::from(PrefixRow::from(row));
                    assert_eq!(round.receive_time_us, row.receive_time_us);
                    assert_eq!(round.total_quantity.to_bits(), total.to_bits());
                    assert_eq!(round.rpi_quantity.map(f64::to_bits), rpi.map(f64::to_bits));
                    assert_eq!(round.missing_provider_quantity, missing);
                }
            }
        }
    }
    #[test]
    fn fixed_capture_and_actual_compact_prefix_have_explicit_structural_bounds() {
        assert_eq!(std::mem::size_of::<PrefixRow>(), 32);
        assert_eq!(2048 * std::mem::size_of::<PrefixRow>(), 65_536);
        assert!(std::mem::size_of::<ParentCapture>() + 65_536 < 256 * 1024);
        // Excludes shared Settings heaps, existing weak-directory/control heaps,
        // actual child buffers/queues/stacks/allocator and total RSS.
    }
}
