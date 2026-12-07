use live_validation_pilot::transport::*;
use std::{cell::Cell, io::Read};
struct Trickle;
impl Read for Trickle {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        b[0] = b'x';
        Ok(1)
    }
}
#[test]
fn repeated_partial_reads_share_one_total_transport_deadline() {
    let now = Cell::new(0);
    let result = read_frame_at(Trickle, || {
        let n = now.get();
        now.set(n + 25_001);
        n
    });
    assert_eq!(result, Err("TRANSPORT_DEADLINE"));
    assert!(now.get() < 200_000);
}
