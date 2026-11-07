//! Bounded original-request Settings custody, separate from source activation.
pub(super) mod control;
mod controller;
#[cfg(test)]
mod controller_fixture;
mod custody;
pub(super) mod factory;
mod mapping;
mod pending;
mod pipeline;
#[cfg(test)]
mod public_receipt_spec;
mod retirement;
pub(super) mod supervisor;
#[cfg(test)]
mod supervisor_spec;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use v2_market_data_binance::positioning::{
    GLOBAL_ACCOUNT_PERIOD_US, GlobalAccountCustodyError as Error, GlobalAccountOutputRefusal,
    GlobalAccountRatioRequest as Request, GlobalAccountRatioResponse as Response,
    GlobalAccountRequestCustody, GlobalAccountRequestFailure, global_response_request,
};
use v2_market_data_binance::{AdapterPairIdentity, FuturesMarketFamily, SourceProvenance};
use v2_runtime_core::SharedSettingsSnapshot;

const MAX_SLOTS: usize = 98;
const SETTINGS_BYTES: usize = 4 * 1024 * 1024;
const ARC_OVERHEAD: usize = 32;

pub(super) struct PositioningCustody {
    state: Mutex<State>,
    failed: AtomicBool,
    retired: AtomicBool,
    overflow: AtomicU64,
}
struct State {
    current: SharedSettingsSnapshot,
    generation: u64,
    last_sequence: u64,
    slots: Box<[Option<Binding>]>,
}
struct Binding {
    request: Request,
    settings: SharedSettingsSnapshot,
    outcome: Option<CustodyOutcome>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum CustodyOutcome {
    Refused(Response, GlobalAccountOutputRefusal),
    Failed(Request, GlobalAccountRequestFailure),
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
impl PositioningCustody {
    /// Off-path construction; rejects unsupported policy before allocating slots.
    pub(super) fn new(settings: SharedSettingsSnapshot, generation: u64) -> Result<Self, Error> {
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
            state: Mutex::new(State {
                current: settings,
                generation,
                last_sequence: 0,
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
    /// Transfers the original full allocation; never substitutes current authority.
    #[cfg(test)]
    pub(super) fn take_response(
        &self,
        response: &Response,
    ) -> Result<SharedSettingsSnapshot, Error> {
        let request = global_response_request(response);
        let mut state = self.state.try_lock().map_err(|_| Error::Unavailable)?;
        let index = state
            .slots
            .iter()
            .position(|slot| {
                slot.as_ref()
                    .is_some_and(|b| b.request == request && b.outcome.is_none())
            })
            .ok_or(Error::InvalidIdentity)?;
        Ok(state.slots[index].take().expect("matched binding").settings)
    }
    /// Takes the lowest-ordinal exact terminal notice, including after retirement.
    #[cfg(test)]
    pub(super) fn take_notice(&self) -> Result<Option<CustodiedNotice>, Error> {
        let mut state = self.state.try_lock().map_err(|_| Error::Unavailable)?;
        let index = state
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                s.as_ref()
                    .filter(|b| b.outcome.is_some())
                    .map(|b| (i, b.request.request_sequence))
            })
            .min_by_key(|(_, seq)| *seq)
            .map(|(i, _)| i);
        Ok(index.map(|i| {
            let binding = state.slots[i].take().expect("matched notice");
            CustodiedNotice {
                settings: binding.settings,
                request: binding.request,
                outcome: binding.outcome.expect("terminal outcome"),
            }
        }))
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
        || !c.observation_policy.global_account_ratio_sampler
        || AdapterPairIdentity::new(c.pair().as_str()).is_err()
    {
        return Err(Error::UnsupportedPolicy);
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
        && a.observation_policy.global_account_ratio_sampler
            == b.observation_policy.global_account_ratio_sampler
        && a.observation_policy.global_account_ratio_poll_us
            == b.observation_policy.global_account_ratio_poll_us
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
        .and_then(|n| n.checked_add(std::mem::size_of::<PositioningCustody>() + ARC_OVERHEAD))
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
#[path = "positioning_source/fixture.rs"]
mod fixture;
#[cfg(test)]
#[path = "positioning_source/custody_spec.rs"]
mod spec;

#[cfg(test)]
mod legacy_spec;

#[cfg(test)]
mod recording_spec;

#[cfg(test)]
mod change_recording_spec;

#[cfg(test)]
mod async_fixture;
