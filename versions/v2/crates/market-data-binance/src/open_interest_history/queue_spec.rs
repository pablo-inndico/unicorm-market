use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use super::{
    HistoricalOpenInterestRequest, HistoricalOpenInterestSampler,
    HistoricalOpenInterestSamplerConfig,
};

pub(super) struct Fixture {
    pub(super) sampler: HistoricalOpenInterestSampler,
    stop: Arc<AtomicBool>,
    server: Option<JoinHandle<()>>,
}

impl Fixture {
    pub(super) fn new(rows: usize, responses: usize) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let server = thread::spawn(move || {
            let body = format!("[{}]", (0..rows).map(|i| format!(
                r#"{{"symbol":"BTCUSDT","sumOpenInterest":"1","sumOpenInterestValue":"2","timestamp":{}}}"#,
                1_000 + i)).collect::<Vec<_>>().join(","));
            let mut served = 0;
            while !stopped.load(Ordering::Acquire) {
                if served == responses {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                }
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        if !headers(&mut stream) {
                            continue;
                        }
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        if stream.write_all(response.as_bytes()).is_ok() {
                            served += 1;
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(1))
                    }
                    Err(error) => panic!("fixture accept: {error}"),
                }
            }
        });
        let sampler = HistoricalOpenInterestSampler::start(HistoricalOpenInterestSamplerConfig {
            endpoint: format!("http://{address}/history"),
            request: HistoricalOpenInterestRequest {
                symbol: "BTCUSDT".into(),
                period: "5m".into(),
                limit: 30,
                future_tolerance_us: 1_000_000,
                source_revision: 7,
                source_fingerprint: 11,
                sampler_generation: 3,
                request_sequence: 0,
            },
            poll_interval: Duration::from_millis(5),
            recovery_backoff: Duration::from_millis(20),
        })
        .unwrap();
        Self {
            sampler,
            stop,
            server: Some(server),
        }
    }

    pub(super) fn wait_for(
        &self,
        predicate: impl Fn(&super::HistoricalOpenInterestStatus) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let status = self.sampler.status();
            if predicate(&status) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "historical queue condition: {status:?}"
            );
            thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.sampler.finish();
        self.stop.store(true, Ordering::Release);
        if let Some(server) = self.server.take() {
            server.join().unwrap();
        }
    }
}

fn headers(stream: &mut TcpStream) -> bool {
    stream
        .set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    let mut header = Vec::new();
    let mut byte = [0];
    while !header.ends_with(b"\r\n\r\n") && header.len() < 16_384 {
        if stream.read(&mut byte).ok() != Some(1) {
            return false;
        }
        header.push(byte[0]);
    }
    header.ends_with(b"\r\n\r\n")
}

#[test]
fn actual_historical_queue_counts_partial_saturated_batches_once() {
    for rows in [1, 7, 30] {
        let mut fixture = Fixture::new(rows, 33);
        fixture.wait_for(|status| {
            status.worker.dropped_outputs == 1 && status.dropped_rows == rows as u64
        });
        let saturated = fixture.sampler.status();
        assert_eq!(saturated.worker.queue_depth, 32);
        assert_eq!(saturated.worker.queue_high_water, 32);
        let mut delivered = 0;
        for _ in 0..32 {
            let batch = fixture.sampler.poll().unwrap().expect("retained batch");
            assert_eq!(batch.rows.len(), rows);
            delivered += batch.rows.len();
        }
        let (terminal, result) = fixture.sampler.finish();
        result.unwrap();
        assert_eq!(terminal.worker.dropped_outputs, 1);
        assert_eq!(terminal.dropped_rows, rows as u64);
        assert_eq!(delivered, 32 * rows);
        assert_eq!(terminal.worker.queue_depth, 0);
    }
}

#[test]
fn finish_counts_queued_rows_and_repeated_finish_is_identical() {
    for rows in [1, 7, 30] {
        let mut fixture = Fixture::new(rows, 1);
        fixture.wait_for(|status| status.worker.queue_depth == 1);
        let first = fixture.sampler.finish();
        let second = fixture.sampler.finish();
        assert_eq!(
            first, second,
            "first terminal outcome must survive repetition"
        );
        assert_eq!(
            first.0.dropped_rows, rows as u64,
            "undelivered rows must not disappear"
        );
        assert_eq!(first.0.worker.queue_depth, 0);
        assert!(first.1.is_ok());
    }
}
