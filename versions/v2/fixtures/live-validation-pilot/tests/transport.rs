use live_validation_pilot::transport::*;
#[test]
fn input_frames_are_bounded_and_truncation_is_not_an_empty_snapshot() {
    assert_eq!(read_frame(&b"SNAPSHOT\nignored"[..]), Ok("SNAPSHOT".into()));
    assert_eq!(read_frame(&b"unfinished"[..]), Err("INCOMPLETE_FRAME"));
    assert_eq!(read_frame(&b"ERROR|busy\n"[..]), Err("OPERATOR_REJECTED"));
    let mut bytes = vec![b'x'; MAX_FRAME + 1];
    bytes.push(b'\n');
    assert_eq!(read_frame(&bytes[..]), Err("FRAME_BUDGET"));
}
