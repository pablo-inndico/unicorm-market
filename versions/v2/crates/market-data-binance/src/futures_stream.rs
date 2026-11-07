use std::{
    io::{Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, sync_channel},
    },
    thread,
};

use tungstenite::{Message, WebSocket};

use crate::futures_worker::Failure;

/// Starts the WebSocket reader before the REST snapshot is requested. The
/// bounded channel is the explicit bootstrap buffer required by local-book
/// reconciliation; once full, only this network reader waits.
pub(crate) fn start_socket_reader<S>(
    mut socket: WebSocket<S>,
    capacity: usize,
    stop: Arc<AtomicBool>,
) -> Receiver<Result<Message, Failure>>
where
    S: Read + Write + Send + 'static,
{
    start_message_reader(
        move || {
            socket
                .read()
                .map_err(|error| Failure::transport(error.to_string()))
        },
        capacity,
        stop,
    )
}

fn start_message_reader<F>(
    mut read: F,
    capacity: usize,
    stop: Arc<AtomicBool>,
) -> Receiver<Result<Message, Failure>>
where
    F: FnMut() -> Result<Message, Failure> + Send + 'static,
{
    let (sender, receiver) = sync_channel(capacity.max(1));
    thread::Builder::new()
        .name("v2-binance-futures-reader".to_owned())
        .spawn(move || {
            while !stop.load(Ordering::Acquire) {
                match read() {
                    Ok(message) => {
                        if sender.send(Ok(message)).is_err() {
                            break;
                        }
                    }
                    Err(error) => {
                        let _ = sender.send(Err(error));
                        break;
                    }
                }
            }
        })
        .expect("futures socket reader must start");
    receiver
}

#[cfg(test)]
mod tests {
    use std::{collections::VecDeque, sync::atomic::AtomicBool, time::Duration};

    use tungstenite::Message;

    use super::*;

    #[test]
    fn websocket_reader_buffers_deltas_before_snapshot_work_consumes_them() {
        let mut messages = VecDeque::from([
            Message::Text("delta-1".into()),
            Message::Text("delta-2".into()),
        ]);
        let receiver = start_message_reader(
            move || messages.pop_front().ok_or_else(Failure::disconnected),
            2,
            Arc::new(AtomicBool::new(false)),
        );

        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(
            receiver
                .recv_timeout(Duration::from_secs(1))
                .unwrap()
                .unwrap(),
            Message::Text("delta-1".into())
        );
        assert_eq!(
            receiver
                .recv_timeout(Duration::from_secs(1))
                .unwrap()
                .unwrap(),
            Message::Text("delta-2".into())
        );
    }
}
