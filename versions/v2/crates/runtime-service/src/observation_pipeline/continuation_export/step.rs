use super::session::{Completed, EMPTY, Session};
use super::*;
use crate::observation_pipeline::linked_recorder::BaseCaptureProbe;
use crate::observation_pipeline::owner::continuation::codec::StateFrameRequest;
use std::path::Path;
use v2_market_dataset::continuation::{
    CandidateFrameKind as Kind, CandidateScope, CandidateWriter,
};

impl Session {
    /// One bounded operation; no metadata guard or strong page crosses File I/O.
    pub(super) fn step(
        &mut self,
        c: &Control,
        root: &Path,
        current: Option<&BaseCaptureRunId>,
        running: &AtomicBool,
    ) -> Result<bool, &'static str> {
        if !self.valid(c, current, running)? {
            return Ok(false);
        }
        match self.phase {
            0 => {
                if self.writer.is_none() {
                    let h = self.capture.as_ref().unwrap().as_ref().as_ref();
                    let scope = CandidateScope {
                        capture: self.intent.capture.as_ref().clone(),
                        fence: h.fence,
                        admitted_at_us: h.admitted_at_us,
                        expected_rpi_rows: h.rpi.domain.map_or(0, |v| v.retained_samples as u32),
                    };
                    self.writer = Some(
                        CandidateWriter::open(root, self.intent.settings.clone(), scope)
                            .map_err(|_| "candidate File open failed")?,
                    );
                    self.path = Some(Arc::new(self.writer.as_ref().unwrap().path().to_owned()));
                }
                #[cfg(all(test, unix))]
                if !self.prepared {
                    match c.take_file_for_test() {
                        Err(()) => return Ok(false),
                        Ok(Some(file)) => match self
                            .writer
                            .as_mut()
                            .unwrap()
                            .substitute_fresh_file_for_test(file)
                        {
                            Ok(original) => self.original = Some(original),
                            Err(file) => {
                                self.original = Some(file);
                                return Err("fresh File fixture refused");
                            }
                        },
                        Ok(None) => {}
                    }
                    if !c.prepare_after_write_for_test(self.writer.as_mut().unwrap()) {
                        return Ok(false);
                    }
                    self.prepared = true;
                }
                self.phase = 1;
            }
            1..=4 => {
                let kind = match self.phase {
                    1 => Kind::OpenInterestState,
                    2 => Kind::ReferenceState,
                    3 => Kind::FamilyAdmissionState,
                    _ => Kind::ExecutedRpiState,
                };
                <()>::try_from(StateFrameRequest {
                    header: self.capture.as_ref().unwrap().as_ref().as_ref(),
                    kind,
                    writer: self.writer.as_mut().unwrap(),
                    scratch: &mut self.scratch,
                })
                .map_err(|_| "complete state encode/write failed")?;
                self.phase += 1;
                self.frames += 1;
            }
            5 => {
                let mut n = 0;
                while n < self.rows.len() {
                    match self.capture.as_mut().unwrap().next() {
                        Some(Ok(row)) => {
                            self.rows[n] = row;
                            n += 1;
                        }
                        Some(Err(_)) => {
                            return Err("original row cursor rejected");
                        }
                        None => {
                            self.terminal = true;
                            break;
                        }
                    }
                }
                if n > 0 {
                    self.writer
                        .as_mut()
                        .unwrap()
                        .append_rows(&self.rows[..n])
                        .map_err(|_| "candidate row File write failed")?;
                    self.rows_written += n as u32;
                    self.frames += 1;
                }
                if self.terminal {
                    self.phase = 6;
                }
            }
            6 => {
                self.summary = Some(
                    self.writer
                        .as_mut()
                        .unwrap()
                        .finish_candidate()
                        .map_err(|_| "candidate end File write failed")?,
                );
                self.phase = 7;
            }
            _ => return Ok(true),
        }
        // A write may have blocked. Never start another operation until the
        // ORIGINAL cursor/context are checked after its actual return.
        let valid = self.valid(c, current, running)?;
        let fence = self.capture.as_ref().unwrap().as_ref().as_ref().fence;
        c.progress(
            self.intent.serial,
            fence,
            self.rows_written,
            self.frames,
            self.path.clone(),
        );
        Ok(valid && self.phase == 7)
    }
}

impl Session {
    pub(super) fn new(q: Queued) -> Box<Self> {
        Box::new(Self {
            intent: q.intent,
            capture: q.capture,
            parent: q.parent,
            deadline: q.deadline,
            writer: None,
            phase: 0,
            scratch: [0; CandidateWriter::MAX_STATE_PAYLOAD_BYTES],
            rows: [EMPTY; CandidateWriter::MAX_ROWS_PER_FRAME],
            rows_written: 0,
            frames: 0,
            terminal: false,
            path: None,
            summary: None,
            #[cfg(all(test, unix))]
            original: None,
            #[cfg(all(test, unix))]
            prepared: false,
        })
    }
    pub(super) fn valid(
        &self,
        c: &Control,
        current: Option<&BaseCaptureRunId>,
        running: &AtomicBool,
    ) -> Result<bool, &'static str> {
        let checked_at = Instant::now();
        macro_rules! reject {
            ($guard:literal, $cancellation:expr) => {{
                #[cfg(test)]
                c.rejection.note(super::native_support::FirstRejection {
                    guard: $guard,
                    serial: self.intent.serial,
                    deadline: self.deadline,
                    checked_at,
                    cancellation: $cancellation,
                    cursor: None,
                });
                return Err("export cancelled, expired or superseded");
            }};
        }
        if checked_at >= self.deadline {
            reject!("deadline", None);
        }
        if !self.parent.load(Ordering::Acquire) {
            reject!("parent-running", None);
        }
        if !running.load(Ordering::Acquire) {
            reject!("child-running", None);
        }
        if !c.is_live() {
            reject!("control-live", None);
        }
        // Preserve Cancel::valid's exact alive-then-generation short circuit.
        let alive = c.cancel.epoch.alive.load(Ordering::SeqCst);
        let generation = alive.then(|| c.cancel.generation());
        if !alive || generation != Some(self.intent.serial) {
            reject!("cancel-authority", Some((alive, generation)));
        }
        if current != Some(self.intent.capture.as_ref()) {
            reject!("child-capture", Some((alive, generation)));
        }
        if !Arc::ptr_eq(&self.intent.settings, &c.settings) {
            reject!("settings", Some((alive, generation)));
        }
        self.capture
            .as_ref()
            .ok_or("export capture absent")?
            .validate()
            .map_err(|_error| {
                #[cfg(test)]
                c.rejection.note(super::native_support::FirstRejection {
                    guard: "cursor",
                    serial: self.intent.serial,
                    deadline: self.deadline,
                    checked_at,
                    cancellation: Some((alive, generation)),
                    cursor: Some(_error),
                });
                "original export cursor invalid"
            })?;
        Ok(match c.probe() {
            BaseCaptureProbe::Contended => false,
            BaseCaptureProbe::Ready(id) if &id == self.intent.capture.as_ref() => true,
            _ => return Err("original base capture unavailable"),
        })
    }
    pub(super) fn invalidate(&mut self) {
        if let Some(w) = self.writer.as_mut() {
            w.invalidate();
        }
        if let Some(c) = self.capture.as_ref() {
            c.cancel();
        }
    }
    pub(super) fn close_data(
        &mut self,
        c: &Control,
        current: Option<&BaseCaptureRunId>,
        running: &AtomicBool,
    ) -> Result<Option<Completed>, &'static str> {
        if self.phase != 7 || !self.terminal || self.summary.is_none() {
            self.invalidate();
            return Err("incomplete candidate cannot seal data");
        }
        drop(self.writer.take());
        #[cfg(all(test, unix))]
        drop(self.original.take());
        // The successful ORIGINAL cursor check in valid() is the historical
        // data boundary, conditional on this attempt's successful context probe.
        // Contention creates no seal: retry must revalidate the retained cursor.
        if !self.valid(c, current, running)? {
            return Ok(None);
        }
        Ok(Some(Completed {
            serial: self.intent.serial,
            summary: self.summary.take().expect("successful end"),
            path: self.path.clone().expect("opened candidate"),
            parent: self.parent.clone(),
            deadline: self.deadline,
        }))
    }
}
