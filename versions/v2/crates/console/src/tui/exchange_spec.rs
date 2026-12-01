use super::*;
use std::{cell::Cell, collections::VecDeque, rc::Rc};
enum Input {
    Bytes(Vec<u8>),
    Block,
    Interrupt,
    Eof,
}
struct Script {
    clock: Rc<Cell<Instant>>,
    input: VecDeque<Input>,
    written: Vec<u8>,
    chunk: usize,
    step: Duration,
    waits: usize,
    zero_write: bool,
}
impl Script {
    fn new(input: Vec<Input>, step_us: u64) -> Self {
        Self {
            clock: Rc::new(Cell::new(Instant::now())),
            input: input.into(),
            written: vec![],
            chunk: usize::MAX,
            step: Duration::from_micros(step_us),
            waits: 0,
            zero_write: false,
        }
    }
    fn advance(&self) {
        self.clock.set(self.clock.get() + self.step);
    }
    fn run(&mut self, limit: usize, budget_us: u64) -> Result<String, String> {
        let clock = self.clock.clone();
        let deadline = clock.get() + Duration::from_micros(budget_us);
        drive(self, b"APPLY\n", limit, deadline, move || clock.get())
    }
}
impl NonblockingIo for Script {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.advance();
        let n = if self.zero_write {
            0
        } else {
            bytes.len().min(self.chunk)
        };
        self.written.extend_from_slice(&bytes[..n]);
        Ok(n)
    }
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.advance();
        match self.input.pop_front().unwrap_or(Input::Eof) {
            Input::Bytes(mut v) => {
                let n = bytes.len().min(v.len());
                bytes[..n].copy_from_slice(&v[..n]);
                if n < v.len() {
                    self.input.push_front(Input::Bytes(v.split_off(n)));
                }
                Ok(n)
            }
            Input::Block => Err(io::ErrorKind::WouldBlock.into()),
            Input::Interrupt => Err(io::ErrorKind::Interrupted.into()),
            Input::Eof => Ok(0),
        }
    }
    fn wait(&mut self, _: Ready, _: Duration) -> io::Result<()> {
        self.waits += 1;
        self.advance();
        Ok(())
    }
}
fn bytes(v: &[u8]) -> Input {
    Input::Bytes(v.into())
}
#[test]
fn required_absolute_deadline_refuses_late_progress() {
    let mut s = Script::new(vec![bytes(b"o"), bytes(b"k"), bytes(b"\n")], 40);
    assert!(s.run(8, 100).unwrap_err().contains("deadline"));
}
#[test]
fn required_frame_limit_refuses_oversized_complete_line() {
    let mut s = Script::new(vec![bytes(b"123456789\n")], 1);
    assert!(s.run(8, 100).unwrap_err().contains("oversized"));
}
#[test]
fn partial_writes_interruption_and_readiness_never_repeat_command() {
    let mut s = Script::new(
        vec![Input::Interrupt, Input::Block, bytes(b"ok\nignored")],
        1,
    );
    s.chunk = 1;
    assert_eq!(s.run(8, 100), Ok("ok".into()));
    assert_eq!(s.written, b"APPLY\n");
    assert_eq!(s.waits, 1);
}
#[test]
fn interrupted_reads_consume_same_absolute_budget() {
    let mut s = Script::new(
        (0..10)
            .map(|_| Input::Interrupt)
            .chain([bytes(b"ok\n")])
            .collect(),
        20,
    );
    assert!(s.run(8, 100).unwrap_err().contains("deadline"));
}
#[test]
fn exact_limit_accepts_lf_and_crlf_without_decoding_following_frames() {
    for reply in [b"12345678\nnext".as_slice(), b"12345678\r\nnext"] {
        let mut s = Script::new(vec![bytes(reply)], 1);
        assert_eq!(s.run(8, 100), Ok("12345678".into()));
    }
}
#[test]
fn oversized_unterminated_frame_is_not_retained_to_eof() {
    let mut s = Script::new(vec![bytes(b"12345678901")], 1);
    assert!(s.run(8, 100).unwrap_err().contains("oversized"));
}
#[test]
fn incomplete_reply_and_zero_write_are_terminal() {
    let mut s = Script::new(vec![bytes(b"partial"), Input::Eof], 1);
    assert!(s.run(32, 100).unwrap_err().contains("incomplete"));
    let mut s = Script::new(vec![bytes(b"ok\n")], 1);
    s.zero_write = true;
    assert!(s.run(32, 100).unwrap_err().contains("incomplete"));
    assert!(s.written.is_empty());
}
#[test]
fn invalid_utf8_cannot_become_a_response() {
    let mut s = Script::new(vec![bytes(&[255, b'\n'])], 1);
    assert!(s.run(8, 100).unwrap_err().contains("UTF-8"));
}
