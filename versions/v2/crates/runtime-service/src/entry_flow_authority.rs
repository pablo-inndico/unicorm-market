//! Scoped durability: one in-flight write and one follow-up close for its position.
use super::*;
use std::sync::mpsc::{TryRecvError, TrySendError};
use v2_execution_store::Recovery;

pub(super) enum Binding {
    Local,
    Required(Arc<OperationSnapshot>, u64),
    Waiting(Arc<OperationSnapshot>, u64, Receiver<Recovery>),
    Leased,
}

pub(super) struct PendingTransition {
    buffered: Option<FlowMessage>,
    committed: Receiver<bool>,
    at: u64,
    open_id: Option<u64>,
}

impl PendingTransition {
    fn new(
        scope: Arc<str>,
        at: u64,
        record: Option<FlowRecord>,
        position: Option<OpenState>,
    ) -> Self {
        let (ack, committed) = sync_channel(1);
        Self {
            open_id: position.as_ref().map(|s| s.opened_at_us),
            buffered: Some(FlowMessage::Transition {
                scope,
                record,
                position,
                ack,
            }),
            committed,
            at,
        }
    }

    // A full best-effort channel retains this exact message for the next poll.
    fn offer(
        &mut self,
        publish: &SyncSender<FlowMessage>,
        counts: &FlowCounters,
    ) -> Result<bool, ()> {
        let Some(message) = self.buffered.take() else {
            return Ok(true);
        };
        match publish.try_send(message) {
            Ok(()) => {
                counts.published.fetch_add(1, Ordering::Relaxed);
                Ok(true)
            }
            Err(TrySendError::Full(message)) => {
                self.buffered = Some(message);
                Ok(false)
            }
            Err(TrySendError::Disconnected(_)) => Err(()),
        }
    }
}

impl FlowHost {
    /// The host leaving its counts for the status file.
    pub(crate) fn with_tally(mut self, tally: Arc<StatusTally>) -> Self {
        if self.failed {
            tally.authority(4);
        }
        tally.position(self.has_open_position());
        self.tally = Some(tally);
        if !matches!(self.binding, Binding::Waiting(..)) {
            self.publish_shadow_scope();
        }
        self
    }

    fn publish_shadow_scope(&self) {
        if let (Some(tally), Some(scope)) = (&self.tally, &self.scope) {
            tally.set_shadow_scope(scope);
        }
    }

    pub(crate) fn require_scope(
        &mut self,
        expected: Option<String>,
        trusted: bool,
        recovery: (Arc<OperationSnapshot>, u64),
    ) {
        self.binding = Binding::Required(recovery.0, recovery.1);
        self.scope = expected.map(Into::into);
        self.publish_shadow_scope();
        if !trusted {
            self.fence(4);
        }
    }

    pub(crate) fn bind_scope(&mut self, key: Arc<str>) {
        if self.failed {
            return;
        }
        if self.scope.as_ref().is_some_and(|expected| expected != &key) {
            self.finish();
            self.fence(3);
            return;
        }
        self.scope = Some(Arc::clone(&key));
        let Binding::Required(settings, now) = &self.binding else {
            if matches!(self.binding, Binding::Local) {
                self.publish_shadow_scope();
            }
            return;
        };
        let (send, reply) = sync_channel(1);
        if self
            .publish
            .try_send(FlowMessage::Bind(key, *now, send))
            .is_err()
        {
            self.fence(4);
            return;
        }
        self.binding = Binding::Waiting(Arc::clone(settings), *now, reply);
        self.status_authority(1);
    }

    fn recover(&mut self) -> bool {
        let Binding::Waiting(settings, now, reply) = &self.binding else {
            return !matches!(self.binding, Binding::Required(..));
        };
        match reply.try_recv() {
            Ok(Ok((state, ledger @ LedgerStart::Restored(_)))) => {
                if let Ok(Some(flow)) = start(Arc::clone(settings), *now, state.as_ref(), &ledger) {
                    self.flow = flow;
                    self.flow.seed_mids(self.seed.iter().copied());
                    self.saved_us = state.map_or(*now, |s| s.last_seen_us);
                    self.binding = Binding::Leased;
                    self.publish_shadow_scope();
                    self.status_authority(2);
                    if let Some(tally) = &self.tally {
                        tally.position(state.is_some());
                    }
                    return true;
                }
            }
            Err(TryRecvError::Empty) => return false,
            _ => {}
        }
        self.fence(4);
        false
    }

    pub(crate) fn ready(&mut self) -> bool {
        if self.failed || !self.recover() {
            return false;
        }
        if self.pending.is_none() {
            return true;
        }
        match self.poll_writes() {
            Ok(true) => {
                self.status_authority(2);
                true
            }
            Ok(false) => false,
            Err(()) => {
                self.fence(6);
                false
            }
        }
    }

    fn poll_writes(&mut self) -> Result<bool, ()> {
        // The same writer processes these in FIFO order and refuses all later
        // transitions if a preceding commit fails. Never wait for an ack to
        // put an already-observed close in an available queue slot.
        for write in [self.pending.as_mut(), self.closing.as_mut()]
            .into_iter()
            .flatten()
        {
            if !write.offer(&self.publish, &self.counters)? {
                break;
            }
        }
        while let Some(write) = &self.pending {
            match write.committed.try_recv() {
                Ok(true) => {
                    self.saved_us = write.at;
                    self.pending = self.closing.take();
                }
                Err(TryRecvError::Empty) => return Ok(false),
                _ => return Err(()),
            }
        }
        Ok(true)
    }

    pub(super) fn transition(
        &mut self,
        at: u64,
        record: Option<FlowRecord>,
        position: Option<OpenState>,
    ) {
        let Some(scope) = self.scope.clone() else {
            self.fence(4);
            return;
        };
        if let Some(write) = &self.pending {
            let follows_open = matches!(&record, Some(FlowRecord::Trade(t)) if write.open_id == Some(t.opened_at_us));
            if !follows_open || position.is_some() || self.closing.is_some() {
                self.fence(6);
                return;
            }
            self.closing = Some(PendingTransition::new(scope, at, record, position));
        } else {
            self.pending = Some(PendingTransition::new(scope, at, record, position));
        }
        self.status_authority(5);
        self.ready();
    }

    pub(super) fn fence(&mut self, reason: usize) {
        self.failed = true;
        self.counters.failures.fetch_add(1, Ordering::Relaxed);
        self.status_authority(reason);
    }

    fn status_authority(&self, value: usize) {
        if let Some(tally) = &self.tally {
            tally.authority(value);
        }
    }

    fn finish(&self) {
        // FIFO makes Finish safe behind an enqueued transition: the writer checks its
        // commit result before releasing. An unsent transition must leave the lease dirty.
        if matches!(self.binding, Binding::Waiting(..) | Binding::Leased)
            && !std::thread::panicking()
            && !self.failed
            && [&self.pending, &self.closing]
                .into_iter()
                .flatten()
                .all(|p| p.buffered.is_none())
        {
            if let Err(TrySendError::Full(_)) = self.publish.try_send(FlowMessage::Finish) {
                self.clean_shutdown.store(true, Ordering::Release);
            }
        }
    }
}

impl Drop for FlowHost {
    fn drop(&mut self) {
        self.finish();
    }
}
