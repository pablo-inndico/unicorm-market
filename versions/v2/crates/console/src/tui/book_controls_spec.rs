use super::*;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
#[test]
fn book_attachment_keys_never_capture_ctrl_p_apply_or_non_settings_controls() {
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
    assert_eq!(
        classify(2, key(KeyCode::F(10)), false),
        Some(BookAction::Toggle)
    );
    assert_eq!(
        classify(2, key(KeyCode::Char('e')), true),
        Some(BookAction::Edit(BookEdit::Toggle))
    );
    assert_eq!(classify(1, key(KeyCode::Char('e')), true), None);
    assert_eq!(classify(2, key(KeyCode::Char('a')), true), None);
    assert_eq!(
        classify(
            2,
            KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL),
            true
        ),
        None
    );
}
#[test]
fn book_attachment_native_request_uses_one_existing_socket_and_reports_old_services() {
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixListener,
    };
    let path = std::env::temp_dir().join(format!("unicorm-book-ui-{}.sock", std::process::id()));
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _cleanup = Cleanup(path.clone());
    let listener = UnixListener::bind(&path).unwrap();
    let worker = std::thread::spawn(move || {
        for (n, command) in ["ANALYSIS", "ANALYSIS"].into_iter().enumerate() {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(1)))
                .unwrap();
            let mut line = String::new();
            BufReader::new(socket.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            assert_eq!(line.trim(), command);
            let response = if n == 0 {
                encode_book_view(&BookView::empty("DISABLED", "not enabled")).unwrap()
            } else {
                "ERROR|unknown command".into()
            };
            writeln!(socket, "{response}").unwrap();
        }
    });
    let client = UnixOperatorClient { socket: path };
    assert_eq!(request(&client, "ANALYSIS").unwrap().status, "DISABLED");
    assert_eq!(request(&client, "ANALYSIS").unwrap_err(), "unknown command");
    worker.join().unwrap();
}
