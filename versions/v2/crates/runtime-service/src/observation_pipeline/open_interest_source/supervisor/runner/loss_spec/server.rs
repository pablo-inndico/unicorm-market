use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use v2_market_data_binance::{
    HistoricalOpenInterestRequest, HistoricalOpenInterestSampler,
    HistoricalOpenInterestSamplerConfig,
};
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) struct Server {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl Server {
    pub(super) fn source(
        settings: &SharedSettingsSnapshot,
        rows: usize,
    ) -> (Self, HistoricalOpenInterestSampler) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let join = thread::spawn(move || {
            let body = format!("[{}]", (0..rows).map(|i| format!(
                r#"{{"symbol":"BTCUSDT","sumOpenInterest":"1","sumOpenInterestValue":"2","timestamp":{}}}"#,
                1_000 + i)).collect::<Vec<_>>().join(","));
            let mut served = false;
            while !stopped.load(Ordering::Acquire) {
                if served {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                }
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream
                            .set_read_timeout(Some(Duration::from_millis(300)))
                            .unwrap();
                        stream
                            .set_write_timeout(Some(Duration::from_millis(300)))
                            .unwrap();
                        let mut bytes = Vec::new();
                        let mut byte = [0];
                        while !bytes.ends_with(b"\r\n\r\n") && bytes.len() < 16_384 {
                            if stream.read(&mut byte).ok() != Some(1) {
                                break;
                            }
                            bytes.push(byte[0]);
                        }
                        if !bytes.ends_with(b"\r\n\r\n") {
                            continue;
                        }
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        served = stream.write_all(response.as_bytes()).is_ok();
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
                symbol: settings.pair().as_str().into(),
                period: "5m".into(),
                limit: 30,
                future_tolerance_us: 1_000_000,
                source_revision: settings.revision(),
                source_fingerprint: settings.fingerprint(),
                sampler_generation: 9,
                request_sequence: 0,
            },
            poll_interval: Duration::from_secs(300),
            recovery_backoff: Duration::from_millis(20),
        })
        .unwrap();
        let fixture = Self {
            stop,
            join: Some(join),
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        while sampler.status().worker.queue_depth != 1 {
            assert!(
                Instant::now() < deadline,
                "fixture batch not queued: {:?}",
                sampler.status()
            );
            thread::sleep(Duration::from_millis(1));
        }
        (fixture, sampler)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            join.join().unwrap();
        }
    }
}
