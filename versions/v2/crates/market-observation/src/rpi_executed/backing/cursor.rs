use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::rpi_executed) enum ReadError {
    Cancelled,
    Expired,
    Reset,
    Exhausted,
    OwnerGone,
    Overwritten,
    OutOfRange,
    Unsupported,
}

#[derive(Clone, Debug)]
pub(in crate::rpi_executed) struct Cursor {
    pub(super) directory: Arc<Directory>,
    pub(super) reset: u64,
    pub(super) head: usize,
    pub(super) len: usize,
    pub(super) first_ordinal: u64,
    pub(super) cancelled: Arc<AtomicBool>,
    pub(super) expires: Instant,
}
impl Cursor {
    pub(in crate::rpi_executed) fn validate(&self) -> Result<(), ReadError> {
        let c = &self.directory.control;
        if self.cancelled.load(Ordering::SeqCst) {
            return Err(ReadError::Cancelled);
        }
        if Instant::now() >= self.expires {
            return Err(ReadError::Expired);
        }
        if !c.alive.load(Ordering::SeqCst) {
            return Err(ReadError::OwnerGone);
        }
        if !c.valid.load(Ordering::SeqCst) {
            return Err(ReadError::Exhausted);
        }
        if c.reset.load(Ordering::SeqCst) != self.reset {
            return Err(ReadError::Reset);
        }
        Ok(())
    }
    pub(in crate::rpi_executed) fn read(&self, offset: usize) -> Result<Words, ReadError> {
        self.validate()?;
        if offset >= self.len {
            return Err(ReadError::OutOfRange);
        }
        let physical = (self.head + offset) % self.directory.capacity;
        let ordinal = self
            .first_ordinal
            .checked_add(offset as u64)
            .filter(|v| *v <= MAX_ORDINAL)
            .ok_or(ReadError::Exhausted)?;
        let page = self.directory.pages[physical / PAGE_SLOTS]
            .upgrade()
            .ok_or(ReadError::OwnerGone)?;
        let words = page.slot(physical % PAGE_SLOTS).read(ordinal);
        drop(page);
        self.validate()?;
        words.ok_or(ReadError::Overwritten)
    }
    pub(in crate::rpi_executed) fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }
}
