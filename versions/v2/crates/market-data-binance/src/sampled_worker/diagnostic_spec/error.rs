//! Fixed UTF-8 causal detail; never preformat an unbounded error String.
use std::{
    error::Error,
    fmt::{self, Write},
};

#[derive(Clone, Debug)]
pub(super) struct ErrorDetail {
    bytes: [u8; 1024],
    pub len: usize,
    pub levels: usize,
    pub truncated: bool,
    pub format_error: bool,
}
impl Default for ErrorDetail {
    fn default() -> Self {
        Self {
            bytes: [0; 1024],
            len: 0,
            levels: 0,
            truncated: false,
            format_error: false,
        }
    }
}
struct Fixed<'a>(&'a mut ErrorDetail);
impl Write for Fixed<'_> {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        let room = self.0.bytes.len() - self.0.len;
        let mut cut = room.min(value.len());
        while !value.is_char_boundary(cut) {
            cut -= 1;
        }
        self.0.bytes[self.0.len..self.0.len + cut].copy_from_slice(&value.as_bytes()[..cut]);
        self.0.len += cut;
        if cut != value.len() {
            self.0.truncated = true;
            return Err(fmt::Error);
        }
        Ok(())
    }
}
impl ErrorDetail {
    pub(super) fn capture(error: &(dyn Error + 'static)) -> Self {
        let mut detail = Self::default();
        let mut next = Some(error);
        for level in 0..4 {
            let Some(error) = next else {
                break;
            };
            detail.levels += 1;
            if writeln!(Fixed(&mut detail), "[{level}] {error}").is_err() {
                detail.format_error = !detail.truncated;
                return detail;
            }
            next = error.source();
        }
        detail.truncated = next.is_some();
        detail
    }
    pub(super) fn text(&self) -> Result<&str, std::str::Utf8Error> {
        std::str::from_utf8(&self.bytes[..self.len])
    }
}

#[test]
fn causal_levels_are_bounded_without_hiding_the_remaining_chain() {
    #[derive(Debug)]
    struct Chain(&'static str, Option<&'static Chain>);
    impl fmt::Display for Chain {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.0)
        }
    }
    impl Error for Chain {
        fn source(&self) -> Option<&(dyn Error + 'static)> {
            self.1.map(|v| v as &dyn Error)
        }
    }
    static LAST: Chain = Chain("level4", None);
    static THREE: Chain = Chain("level3", Some(&LAST));
    static TWO: Chain = Chain("level2", Some(&THREE));
    static ONE: Chain = Chain("level1", Some(&TWO));
    let detail = ErrorDetail::capture(&Chain("level0", Some(&ONE)));
    assert_eq!(detail.levels, 4);
    assert!(detail.truncated);
    assert!(detail.text().unwrap().contains("level3"));
    assert!(!detail.text().unwrap().contains("level4"));
}

#[test]
fn streamed_unicode_stays_valid_inside_the_fixed_byte_bound() {
    let error = std::io::Error::other("é".repeat(2048));
    let detail = ErrorDetail::capture(&error);
    assert!(detail.len <= 1024 && detail.truncated && !detail.format_error);
    assert!(detail.text().is_ok());
    let short = ErrorDetail::capture(&std::io::Error::other("short"));
    assert_eq!(short.levels, 1);
    assert!(!short.truncated && !short.format_error);
    assert!(short.text().unwrap().contains("short"));
}

#[test]
fn formatter_failure_is_distinct_from_byte_truncation() {
    #[derive(Debug)]
    struct Broken;
    impl fmt::Display for Broken {
        fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
            Err(fmt::Error)
        }
    }
    impl Error for Broken {}
    let detail = ErrorDetail::capture(&Broken);
    assert!(detail.format_error && !detail.truncated);
}

#[test]
fn recorder_keeps_absent_complete_duplicate_and_interrupted_error_states() {
    use super::recorder::{Phase, Recorder};
    let r = Recorder::new(std::time::Instant::now(), &super::request()).unwrap();
    assert_eq!(r.snapshot().error_state, 0);
    assert!(r.snapshot().detail.is_none());
    r.note_error(&std::io::Error::other("first"));
    assert_eq!(r.snapshot().error_state, 2);
    assert!(
        r.snapshot()
            .detail
            .unwrap()
            .text()
            .unwrap()
            .contains("first")
    );
    r.note_error(&std::io::Error::other("second"));
    assert_ne!(r.snapshot().flags, 0);
    assert!(
        !r.snapshot()
            .detail
            .unwrap()
            .text()
            .unwrap()
            .contains("second")
    );
    let r = Recorder::new(std::time::Instant::now(), &super::request()).unwrap();
    for phase in Phase::ALL {
        r.note_us(phase, 0);
    }
    let mut incomplete = r.snapshot();
    incomplete.error_state = 1;
    assert!(
        !incomplete.complete(),
        "unfinished error publication is never complete"
    );
}

#[test]
fn error_storage_contention_and_poison_are_unavailable_without_waiting() {
    use super::recorder::Recorder;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let r = Recorder::new(std::time::Instant::now(), &super::request()).unwrap();
    r.with_error_lock(|| r.note_error(&std::io::Error::other("busy")));
    assert_eq!(r.snapshot().error_state, 3);
    assert_ne!(r.snapshot().flags, 0);
    let r = Recorder::new(std::time::Instant::now(), &super::request()).unwrap();
    let _ = catch_unwind(AssertUnwindSafe(|| {
        r.with_error_lock(|| panic!("controlled detail poison"))
    }));
    r.note_error(&std::io::Error::other("poisoned"));
    assert_eq!(r.snapshot().error_state, 3);
    assert_ne!(r.snapshot().flags, 0);
}

#[test]
fn formatter_unwind_is_visible_and_does_not_escape_the_note() {
    #[derive(Debug)]
    struct Panics;
    impl fmt::Display for Panics {
        fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
            panic!("controlled foreign formatter unwind")
        }
    }
    impl Error for Panics {}
    let r = super::recorder::Recorder::new(std::time::Instant::now(), &super::request()).unwrap();
    r.note_error(&Panics);
    let snapshot = r.snapshot();
    assert_eq!(snapshot.error_state, 1);
    assert!(snapshot.detail.is_none() && snapshot.flags != 0 && !snapshot.complete());
}
