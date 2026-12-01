//! Single-owner capture eligibility; statistics are a separate observation.
use std::{
    cell::{Cell, RefCell},
    ops::Deref,
    sync::{Arc, RwLock},
};
use v2_market_dataset::{BaseCaptureRunId, DatasetRecorderStatus};
use v2_runtime_core::SharedSettingsSnapshot;
#[path = "recorder_publication/owner.rs"]
pub(crate) mod owner;
#[path = "recorder_publication/reader.rs"]
mod reader;
pub(crate) use reader::{CaptureControlError, RecorderCaptureLink};
const SCHEMA: u16 = 1;
struct Ready {
    settings: SharedSettingsSnapshot,
    id: BaseCaptureRunId,
}
struct State {
    schema: u16,
    revision: u64,
    exhausted: bool,
    ready: Option<Ready>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            revision: 0,
            exhausted: false,
            ready: None,
        }
    }
}
pub(crate) struct RecorderPublication {
    link: RecorderCaptureLink,
    intended: RefCell<Option<SharedSettingsSnapshot>>,
    prepared: Cell<bool>,
    failed: Cell<bool>,
    closed: Cell<bool>,
}
impl Deref for RecorderPublication {
    type Target = RwLock<DatasetRecorderStatus>;
    fn deref(&self) -> &Self::Target {
        &self.link.metadata
    }
}
impl RecorderPublication {
    pub(crate) fn new(metadata: Arc<RwLock<DatasetRecorderStatus>>) -> Self {
        Self {
            link: RecorderCaptureLink {
                metadata,
                state: Arc::new(RwLock::new(State::default())),
                #[cfg(test)]
                _fixture_owner: None,
            },
            intended: RefCell::new(None),
            prepared: Cell::new(false),
            failed: Cell::new(false),
            closed: Cell::new(false),
        }
    }
    pub(crate) fn link(&self) -> RecorderCaptureLink {
        self.link.clone()
    }
    /// Test source ownership only; the publisher never retains this leased clone.
    #[cfg(test)]
    pub(crate) fn link_for_fixture(
        &self,
        owner: Arc<std::sync::Mutex<Self>>,
    ) -> RecorderCaptureLink {
        let mut link = self.link();
        link._fixture_owner = Some(owner);
        link
    }
    #[cfg(test)]
    pub(crate) fn with_control_write_for_test<T>(&self, operation: impl FnOnce() -> T) -> T {
        let _held = self.link.state.write().unwrap();
        operation()
    }
    pub(crate) fn begin_prepare(
        &self,
        settings: &SharedSettingsSnapshot,
        native: Option<&SharedSettingsSnapshot>,
    ) {
        if self.closed.get() {
            return;
        }
        let changed = self
            .intended
            .borrow()
            .as_ref()
            .is_none_or(|s| !Arc::ptr_eq(s, settings));
        let mutation = match (native, settings.candidate().dataset_policy.enabled) {
            (None, true) | (Some(_), false) => true,
            (Some(s), true) => !Arc::ptr_eq(s, settings),
            (None, false) => false,
        };
        if changed || mutation {
            self.revoke();
            self.prepared.set(false);
            let retired = self.intended.replace(Some(settings.clone()));
            drop(retired);
        }
    }
    pub(crate) fn prepared(&self, settings: &SharedSettingsSnapshot) -> bool {
        let valid = !self.closed.get()
            && self
                .intended
                .borrow()
                .as_ref()
                .is_some_and(|s| Arc::ptr_eq(s, settings));
        self.prepared.set(valid);
        if valid {
            self.failed.set(false);
        } else {
            self.revoke();
        }
        valid
    }
    pub(crate) fn preparation_failed(&self) {
        self.prepared.set(false);
        self.failed.set(true);
        self.revoke();
    }
    pub(crate) fn has_preparation_failure(&self) -> bool {
        self.failed.get()
    }
    pub(crate) fn revoke(&self) {
        let retired = {
            let mut state = match self.link.state.write() {
                Ok(s) => s,
                Err(e) => e.into_inner(),
            };
            let retired = state.ready.take();
            if retired.is_some() {
                match state.revision.checked_add(1) {
                    Some(next) => state.revision = next,
                    None => state.exhausted = true,
                }
            }
            retired
        };
        drop(retired);
    }
    pub(crate) fn close(&self) {
        self.closed.set(true);
        self.prepared.set(false);
        self.revoke();
        if let Ok(mut target) = self.intended.try_borrow_mut() {
            let retired = target.take();
            drop(target);
            drop(retired);
        }
    }
    pub(crate) fn own<T>(&self, value: T) -> owner::RevokingOwner<'_, T> {
        owner::RevokingOwner::new(self, value)
    }
    pub(crate) fn publish(
        &self,
        native: Option<SharedSettingsSnapshot>,
        snapshot: DatasetRecorderStatus,
    ) {
        if self.closed.get() || self.failed.get() || self.link.metadata.is_poisoned() {
            self.revoke();
            return;
        }
        let valid = native.as_ref().is_some_and(|s| {
            self.prepared.get()
                && self
                    .intended
                    .borrow()
                    .as_ref()
                    .is_some_and(|t| Arc::ptr_eq(t, s))
                && snapshot.source_revision == s.revision()
                && snapshot.source_fingerprint == s.fingerprint()
                && !snapshot.capture_run_id.is_empty()
                && snapshot.last_error.is_none()
        });
        let unchanged = valid
            && self.link.state.read().is_ok_and(|state| {
                !state.exhausted
                    && state.ready.as_ref().is_some_and(|r| {
                        native.as_ref().is_some_and(|s| Arc::ptr_eq(s, &r.settings))
                            && r.id.as_str() == snapshot.capture_run_id
                    })
            });
        let next = if unchanged {
            None
        } else {
            self.revoke();
            if valid {
                native.and_then(|settings| {
                    BaseCaptureRunId::new(snapshot.capture_run_id.clone())
                        .ok()
                        .map(|id| Ready { settings, id })
                })
            } else {
                None
            }
        };
        let retired = match self.link.metadata.write() {
            Ok(mut published) => std::mem::replace(&mut *published, snapshot),
            Err(error) => {
                drop(error);
                self.revoke();
                return;
            }
        };
        drop(retired);
        if let Some(next) = next {
            let mut candidate = Some(next);
            let retired = {
                match self.link.state.write() {
                    Ok(mut state) if !state.exhausted => {
                        if let Some(revision) = state.revision.checked_add(1) {
                            state.revision = revision;
                            std::mem::replace(&mut state.ready, candidate.take())
                        } else {
                            state.exhausted = true;
                            state.ready.take()
                        }
                    }
                    _ => None,
                }
            };
            drop(retired);
            drop(candidate);
        }
    }
}
impl Drop for RecorderPublication {
    fn drop(&mut self) {
        self.close();
    }
}
#[cfg(test)]
#[path = "recorder_publication/spec.rs"]
mod spec;
