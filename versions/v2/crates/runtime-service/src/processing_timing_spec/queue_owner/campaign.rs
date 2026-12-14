//! Explicit test-only sustained capture; pure correlation remains cold and bounded.
use super::{recorder::Recorder, *};
use std::sync::{Mutex, MutexGuard, TryLockError, mpsc};
pub(super) const SHARDS: usize = 8;
pub(super) const CAPACITY: usize = 8192;
pub(super) struct Campaign {
    pub(super) others: [Box<State>; SHARDS - 1],
    first_fault: Option<FlowFault>,
}
fn key_of(event: Event) -> Key {
    match event {
        Event::Send { key, .. } | Event::Pop { key, .. } | Event::Age { key, .. } => key,
    }
}
fn inspect(state: &State, key: Key) -> (bool, bool) {
    let mut free = false;
    for slot in &state.flows {
        match slot {
            Some(flow) if flow.key == key => return (true, free),
            None => free = true,
            _ => {}
        }
    }
    (false, free)
}
impl Campaign {
    pub(super) fn new(settings: &SharedSettingsSnapshot) -> Self {
        Self {
            others: std::array::from_fn(|_| Box::new(State::new(settings.clone()))),
            first_fault: None,
        }
    }
    pub(super) fn record(
        &mut self,
        primary: &mut State,
        settings: &SharedSettingsSnapshot,
        event: Event,
    ) -> Result<(), FlowFault> {
        let key = key_of(event);
        let (mut existing, mut available) = (None, None);
        for (index, state) in std::iter::once(&*primary)
            .chain(self.others.iter().map(|s| &**s))
            .enumerate()
        {
            let (found, free) = inspect(state, key);
            if found {
                existing = Some(index);
                break;
            }
            if free && available.is_none() {
                available = Some(index);
            }
        }
        // A full primary records Capacity itself when every shard is full.
        let result = match existing.or(available).unwrap_or(0) {
            0 => primary.record(settings, event),
            index => self.others[index - 1].record(settings, event),
        };
        if let Err(fault) = result {
            self.first_fault.get_or_insert(fault);
        }
        result
    }
    pub(super) fn summary(&self, primary: &State) -> Option<Summary> {
        let mut total = Summary {
            full_attempts: Some(0),
            first_fault: self.first_fault,
            ..Summary::default()
        };
        for next in std::iter::once(primary)
            .chain(self.others.iter().map(|s| &**s))
            .map(State::view)
        {
            total.events = total.events.checked_add(next.events)?;
            total.occupied = total.occupied.checked_add(next.occupied)?;
            total.matched = total.matched.checked_add(next.matched)?;
            total.cpu_complete = total.cpu_complete.checked_add(next.cpu_complete)?;
            total.pending = total.pending.checked_add(next.pending)?;
            total.rejected = total.rejected.checked_add(next.rejected)?;
            total.faulted = total.faulted.checked_add(next.faulted)?;
            total.full_attempts = total
                .full_attempts
                .zip(next.full_attempts)
                .and_then(|(a, b)| a.checked_add(b));
            total.first_fault = total.first_fault.or(next.first_fault);
            if total.full_attempts.is_none() {
                total.first_fault.get_or_insert(FlowFault::Overflow);
            }
            if let Some(max) = next.observed_age_max {
                if total
                    .observed_age_max
                    .is_none_or(|(_, old)| max.1.literal_us > old.literal_us)
                {
                    total.observed_age_max = Some(max);
                }
            }
            for kind in 0..2 {
                total.by_kind[kind] = total.by_kind[kind].checked_add(next.by_kind[kind])?;
                for rank in 0..4 {
                    if let Some(record) = next.worst[kind][rank] {
                        if total.worst[kind][rank]
                            .is_none_or(|old| score(record, rank) > score(old, rank))
                        {
                            total.worst[kind][rank] = Some(record);
                        }
                    }
                }
            }
        }
        Some(total)
    }
    pub(super) fn matched(&self, primary: &State, key: Key) -> Option<Record> {
        primary
            .matched(key)
            .or_else(|| self.others.iter().find_map(|s| s.matched(key)))
    }
}
fn score(r: Record, rank: usize) -> u64 {
    match rank {
        0 => r.age.literal_us,
        1 => r.bounds.producer_held.upper_us,
        2 => r.bounds.receiver_wait.upper_us,
        _ => r.bounds.post_pop.upper_us,
    }
}
pub(super) fn drain(r: &Recorder, campaign: &Mutex<Campaign>) -> Option<usize> {
    r.with(|primary| {
        let receiver = match r.capture_rx.try_lock() {
            Ok(receiver) => receiver,
            Err(error) => {
                if matches!(error, TryLockError::Poisoned(_)) {
                    r.poisoned.store(true, Ordering::Relaxed);
                }
                r.inc(&r.busy);
                return None;
            }
        };
        let mut campaign = r.campaign_lock(campaign)?;
        let mut count = 0;
        for _ in 0..CAPACITY {
            match receiver.try_recv() {
                Ok(event) => {
                    let _ = campaign.record(primary, &r.settings, event);
                    count += 1;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    r.capture_disconnected.store(true, Ordering::Relaxed);
                    break;
                }
            }
        }
        Some(count)
    })
    .flatten()
}
impl Recorder {
    pub(super) fn new_campaign(settings: SharedSettingsSnapshot) -> Self {
        let mut r = Self::new(settings.clone(), Mode::Off);
        let (tx, rx) = mpsc::sync_channel(CAPACITY);
        r.capture_tx = tx;
        r.capture_rx = Mutex::new(rx);
        r.campaign = Some(Mutex::new(Campaign::new(&settings)));
        r
    }
    fn campaign_lock<'a>(&self, campaign: &'a Mutex<Campaign>) -> Option<MutexGuard<'a, Campaign>> {
        match campaign.try_lock() {
            Ok(c) => Some(c),
            Err(error) => {
                if matches!(error, TryLockError::Poisoned(_)) {
                    self.poisoned.store(true, Ordering::Relaxed);
                }
                self.inc(&self.busy);
                None
            }
        }
    }
    pub(super) fn summary(&self) -> Option<Summary> {
        self.with(|s| match &self.campaign {
            Some(c) => self.campaign_lock(c).and_then(|c| c.summary(s)),
            None => Some(s.view()),
        })
        .flatten()
    }
    pub(super) fn matched_record(&self, key: Key) -> Option<Record> {
        self.with(|s| match &self.campaign {
            Some(c) => self.campaign_lock(c).and_then(|c| c.matched(s, key)),
            None => s.matched(key),
        })
        .flatten()
    }
}

#[test]
fn first_fault_follows_callback_order_across_shards() {
    use super::spec_fixture::{events, key, ordinary, settings};
    let s = settings();
    let mut p = Box::new(State::new(s.clone()));
    let mut c = Campaign::new(&s);
    for i in 1..=256 {
        for e in events(key(&s, i), ordinary()) {
            p.record(&s, e).unwrap();
        }
    }
    for e in events(key(&s, 257), ordinary()) {
        c.others[0].record(&s, e).unwrap();
    }
    assert_eq!(
        c.record(&mut p, &s, events(key(&s, 257), ordinary())[1]),
        Err(FlowFault::Duplicate)
    );
    let other = settings();
    assert_eq!(
        c.record(&mut p, &other, events(key(&s, 1), ordinary())[0]),
        Err(FlowFault::Settings)
    );
    assert_eq!(
        c.summary(&p).unwrap().first_fault,
        Some(FlowFault::Duplicate)
    );
}
