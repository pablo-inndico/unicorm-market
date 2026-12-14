//! Bounded original-request Settings custody, separate from source activation.
pub(super) mod access;
pub(super) mod control;
mod controller;

mod custody;
pub(super) mod factory;
pub(super) mod mapping;
mod pending;
mod pipeline;

mod retirement;
pub(super) mod supervisor;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use v2_market_data_binance::positioning::{
    TOP_TRADER_POSITION_PERIOD_US, TopTraderPositionCustodyError as Error,
    TopTraderPositionOutputRefusal, TopTraderPositionRatioRequest as Request,
    TopTraderPositionRatioResponse as Response, TopTraderPositionRequestCustody,
    TopTraderPositionRequestFailure, top_position_response_request,
};
use v2_market_data_binance::{AdapterPairIdentity, FuturesMarketFamily, SourceProvenance};
use v2_runtime_core::SharedSettingsSnapshot;

const MAX_SLOTS: usize = 98;
const SETTINGS_BYTES: usize = 4 * 1024 * 1024;
const ARC_OVERHEAD: usize = 32;

pub(super) struct TopPositionCustody {
    state: Mutex<State>,
    access: access::SharedAccess,
    failed: AtomicBool,
    retired: AtomicBool,
    overflow: AtomicU64,
}
struct State {
    current: SharedSettingsSnapshot,
    generation: u64,
    last_sequence: u64,
    rotation: u64,
    slots: Box<[Option<Binding>]>,
}
struct Binding {
    request: Request,
    settings: SharedSettingsSnapshot,
    outcome: Option<CustodyOutcome>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum CustodyOutcome {
    Refused(Response, TopTraderPositionOutputRefusal),
    Failed(Request, TopTraderPositionRequestFailure),
}
pub(super) struct CustodiedNotice {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) request: Request,
    pub(super) outcome: CustodyOutcome,
}
#[derive(Debug, Eq, PartialEq)]
pub(super) struct CustodyHealth {
    pub(super) fail_closed: bool,
    pub(super) retired: bool,
    pub(super) unknown_lineage_overflows: u64,
    pub(super) bindings: usize,
    pub(super) notices: usize,
    pub(super) requested_bytes: usize,
}
impl TopPositionCustody {
    /// Off-path construction; rejects unsupported policy before allocating slots.
    #[cfg(test)]
    pub(super) fn new(settings: SharedSettingsSnapshot, generation: u64) -> Result<Self, Error> {
        Self::with_access(settings, generation, Default::default())
    }
    pub(super) fn with_access(
        settings: SharedSettingsSnapshot,
        generation: u64,
        access: access::SharedAccess,
    ) -> Result<Self, Error> {
        let quota = supported(&settings)?;
        if generation == 0 {
            return Err(Error::InvalidIdentity);
        }
        let base = fixed_bytes(quota)?
            .checked_add(settings_bytes(&settings)?)
            .ok_or(Error::Budget)?;
        if base > SETTINGS_BYTES {
            return Err(Error::Budget);
        }
        let mut slots = Vec::new();
        slots.try_reserve_exact(quota).map_err(|_| Error::Budget)?;
        slots.resize_with(quota, || None);
        Ok(Self {
            access,
            state: Mutex::new(State {
                current: settings,
                generation,
                last_sequence: 0,
                rotation: 0,
                slots: slots.into_boxed_slice(),
            }),
            failed: AtomicBool::new(false),
            retired: AtomicBool::new(false),
            overflow: AtomicU64::new(0),
        })
    }
    /// Replaces only complete applied authority; transport changes need a new generation.
    pub(super) fn replace(&self, settings: SharedSettingsSnapshot) -> Result<(), Error> {
        self.available()?;
        supported(&settings)?;
        let mut state = self.state.try_lock().map_err(|_| Error::Unavailable)?;
        self.available()?;
        if Arc::ptr_eq(&settings, &state.current) {
            return Ok(());
        }
        if !same_io(&state.current, &settings) {
            return Err(Error::RestartRequired);
        }
        if settings.revision() <= state.current.revision() {
            return Err(Error::InvalidIdentity);
        }
        if requested_bytes(&state, &settings)? > SETTINGS_BYTES {
            return Err(Error::Budget);
        }
        state.current = settings;
        Ok(())
    }

    /// Quality only: this grants no numerical authority to a reported value.
    pub(super) fn health(&self) -> Result<CustodyHealth, Error> {
        let state = self.state.try_lock().map_err(|_| Error::Unavailable)?;
        Ok(CustodyHealth {
            fail_closed: self.failed.load(Ordering::Acquire),
            retired: self.retired.load(Ordering::Acquire),
            unknown_lineage_overflows: self.overflow.load(Ordering::Acquire),
            bindings: state
                .slots
                .iter()
                .flatten()
                .filter(|b| b.outcome.is_none())
                .count(),
            notices: state
                .slots
                .iter()
                .flatten()
                .filter(|b| b.outcome.is_some())
                .count(),
            requested_bytes: requested_bytes(&state, &state.current)?,
        })
    }
    fn available(&self) -> Result<(), Error> {
        if self.retired.load(Ordering::Acquire) {
            Err(Error::Retired)
        } else if self.failed.load(Ordering::Acquire) {
            Err(Error::Unavailable)
        } else {
            Ok(())
        }
    }
    fn unknown(&self) {
        self.failed.store(true, Ordering::Release);
        // Exhaustion never wraps or clears failure; count remains explicitly bounded.
        let _ = self
            .overflow
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1));
    }
}
fn supported(settings: &SharedSettingsSnapshot) -> Result<usize, Error> {
    let c = settings.candidate();
    if settings.schema_version() < 9
        || settings.revision() == 0
        || c.validate().is_err()
        || !c.observation_policy.top_trader_position_ratio_sampler
        || AdapterPairIdentity::new(c.pair().as_str()).is_err()
    {
        return Err(Error::InvalidIdentity);
    }
    let quota = c
        .observation_policy
        .loss_lineage_capacity
        .checked_add(34)
        .ok_or(Error::Capacity)?;
    if quota > MAX_SLOTS {
        return Err(Error::Capacity);
    }
    Ok(quota)
}
fn same_io(old: &SharedSettingsSnapshot, new: &SharedSettingsSnapshot) -> bool {
    let (a, b) = (old.candidate(), new.candidate());
    a.pair() == b.pair()
        && a.recovery_backoff_us == b.recovery_backoff_us
        && a.observation_policy.top_trader_position_ratio_sampler
            == b.observation_policy.top_trader_position_ratio_sampler
        && a.observation_policy.top_trader_position_ratio_poll_us
            == b.observation_policy.top_trader_position_ratio_poll_us
        && a.observation_policy.loss_lineage_capacity == b.observation_policy.loss_lineage_capacity
}
fn settings_bytes(settings: &SharedSettingsSnapshot) -> Result<usize, Error> {
    settings
        .requested_allocation_bytes()
        .and_then(|n| n.checked_add(ARC_OVERHEAD))
        .ok_or(Error::Budget)
}
fn fixed_bytes(quota: usize) -> Result<usize, Error> {
    quota
        .checked_mul(std::mem::size_of::<Option<Binding>>())
        .and_then(|n| n.checked_add(std::mem::size_of::<TopPositionCustody>() + ARC_OVERHEAD))
        .ok_or(Error::Budget)
}
fn requested_bytes(state: &State, current: &SharedSettingsSnapshot) -> Result<usize, Error> {
    let mut bytes = fixed_bytes(state.slots.len())?
        .checked_add(settings_bytes(current)?)
        .ok_or(Error::Budget)?;
    for (i, slot) in state.slots.iter().enumerate() {
        let Some(binding) = slot else {
            continue;
        };
        if Arc::ptr_eq(current, &binding.settings)
            || state.slots[..i]
                .iter()
                .flatten()
                .any(|old| Arc::ptr_eq(&old.settings, &binding.settings))
        {
            continue;
        }
        bytes = bytes
            .checked_add(settings_bytes(&binding.settings)?)
            .ok_or(Error::Budget)?;
    }
    Ok(bytes)
}

#[cfg(test)]
pub(super) mod fixture;
#[cfg(test)]
mod spec;

#[cfg(all(test, unix))]
pub(crate) mod async_fixture;
