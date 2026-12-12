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

use crate::{SourceProvenance, SourceProvenanceAuthority, futures_worker::Failure};

type Frame = Result<(Message, SourceProvenance), Failure>;

/// Starts the WebSocket reader before the REST snapshot is requested. The
/// bounded channel is the explicit bootstrap buffer required by local-book
/// reconciliation; once full, only this network reader waits.
pub(crate) fn start_socket_reader<S>(
    mut socket: WebSocket<S>,
    capacity: usize,
    stop: Arc<AtomicBool>,
    provenance: SourceProvenanceAuthority,
) -> Receiver<Frame>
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
        provenance,
    )
}

fn start_message_reader<F>(
    mut read: F,
    capacity: usize,
    stop: Arc<AtomicBool>,
    provenance: SourceProvenanceAuthority,
) -> Receiver<Frame>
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
                        if sender.send(Ok((message, provenance.load()))).is_err() {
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
            SourceProvenanceAuthority::new(1, 11),
        );

        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(
            receiver
                .recv_timeout(Duration::from_secs(1))
                .unwrap()
                .unwrap()
                .0,
            Message::Text("delta-1".into())
        );
        assert_eq!(
            receiver
                .recv_timeout(Duration::from_secs(1))
                .unwrap()
                .unwrap()
                .0,
            Message::Text("delta-2".into())
        );
    }
    #[test]
    fn raw_trade_buffer_keeps_receipt_provenance_across_live_rotation() {
        use crate::{
            AdapterConfig, SourceProvenanceAuthority, aggregate_trade::parse_buffered_event,
        };
        use v2_runtime_core::InstrumentGrid;

        let authority = SourceProvenanceAuthority::new(1, 11);
        let raw = include_str!("../../../fixtures/binance/joint-source-trade.json.template")
            .replace("@EVENT_MS@", "1")
            .replace("@SEQUENCE@", "42");
        let (input, reads) = sync_channel(1);
        let (ready, next_read) = sync_channel(1);
        let frames = start_message_reader(
            move || {
                ready.send(()).unwrap();
                reads.recv().map_err(|_| Failure::disconnected())
            },
            2,
            Arc::new(AtomicBool::new(false)),
            authority.clone(),
        );
        let ready = || next_read.recv_timeout(Duration::from_secs(2)).unwrap();
        ready();
        input.send(Message::Text(raw.clone().into())).unwrap();
        ready(); // First frame has been queued and the reader is waiting for the next one.
        authority.update(2, 22);
        input.send(Message::Text(raw.into())).unwrap();
        ready();
        for expected in [(1, 11), (2, 22)] {
            let (Message::Text(raw), receipt) = frames
                .recv_timeout(Duration::from_secs(2))
                .unwrap()
                .unwrap()
            else {
                panic!("expected text trade")
            };
            let frame = parse_buffered_event(
                &raw,
                1000,
                &AdapterConfig::btcusdt_market(),
                7,
                InstrumentGrid::decimal_atoms(),
                receipt,
            )
            .unwrap()
            .unwrap();
            let source = frame.event.source_identity().unwrap();
            assert_eq!(
                (source.source_revision, source.source_fingerprint),
                expected
            );
            let crate::AggregateTradeCompanionDisposition::Available(trade) = frame.companion
            else {
                panic!("expected trade companion")
            };
            assert_eq!((trade.source_revision, trade.source_fingerprint), expected);
            assert_eq!(trade.source_generation, 7);
        }
    }
}
