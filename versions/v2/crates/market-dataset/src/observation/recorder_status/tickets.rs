use std::{
    collections::VecDeque,
    sync::{MutexGuard, atomic::Ordering},
};

use v2_market_observation::TypedObservation;

use super::RecorderStatus;
use crate::observation::ObservationLossCause;

#[derive(Clone)]
pub(super) struct HistoricalTicket {
    pub(super) id: u64,
    pub(super) observation: TypedObservation,
}

pub(crate) struct HistoricalTicketReservation<'a> {
    tickets: MutexGuard<'a, VecDeque<HistoricalTicket>>,
    id: u64,
    armed: bool,
}

impl HistoricalTicketReservation<'_> {
    pub(crate) const fn id(&self) -> u64 {
        self.id
    }

    pub(crate) fn commit(mut self) {
        self.armed = false;
    }
}

impl Drop for HistoricalTicketReservation<'_> {
    fn drop(&mut self) {
        if self.armed
            && let Some(index) = self.tickets.iter().position(|ticket| ticket.id == self.id)
        {
            self.tickets.remove(index);
        }
    }
}

impl RecorderStatus {
    pub(crate) fn reserve_historical_ticket(
        &self,
        observation: TypedObservation,
    ) -> Option<HistoricalTicketReservation<'_>> {
        let Ok(mut tickets) = self.historical_tickets.try_lock() else {
            return None;
        };
        if tickets.len() == self.capacity {
            return None;
        }
        let id = self
            .historical_ticket_sequence
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                (value != u64::MAX).then_some(value + 1)
            })
            .ok()?
            + 1;
        tickets.push_back(HistoricalTicket { id, observation });
        Some(HistoricalTicketReservation {
            tickets,
            id,
            armed: true,
        })
    }

    pub(crate) fn cancel_historical_ticket(&self, id: u64) -> Result<(), String> {
        let mut tickets = self
            .historical_tickets
            .lock()
            .map_err(|_| "historical ticket lock")?;
        let Some(index) = tickets.iter().position(|ticket| ticket.id == id) else {
            return Err("historical ticket missing at cancellation".to_owned());
        };
        tickets.remove(index);
        Ok(())
    }

    pub(crate) fn commit_historical_tickets(&self, ids: &[u64]) -> Result<(), String> {
        let mut tickets = self
            .historical_tickets
            .lock()
            .map_err(|_| "historical ticket lock")?;
        for id in ids {
            let Some(index) = tickets.iter().position(|ticket| ticket.id == *id) else {
                return Err("historical ticket missing at durable commit".to_owned());
            };
            tickets.remove(index);
        }
        Ok(())
    }

    pub(crate) fn fail_historical_tickets(&self) {
        let tickets = self
            .historical_tickets
            .lock()
            .map(|mut tickets| tickets.drain(..).collect::<Vec<_>>())
            .unwrap_or_default();
        for ticket in tickets {
            self.lose(
                ticket.observation,
                ObservationLossCause::RecorderUnavailable,
            );
        }
    }
}
