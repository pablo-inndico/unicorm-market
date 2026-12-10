//! One explicit loopback cohort; never retries a failed request or contacts Binance.
use super::transport::{SampledHttpRequest, execute};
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
use v2_runtime_core::LatencyWindow;

struct Server {
    url: String,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<Result<usize, String>>>,
}
fn remaining(deadline: Instant, stop: &AtomicBool) -> Result<Duration, String> {
    if stop.load(Ordering::Acquire) {
        return Err("local server stopped".into());
    }
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .map(|d| d.min(Duration::from_millis(100)))
        .ok_or_else(|| "bounded local server deadline".into())
}
impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .expect("ENVIRONMENT_LOOPBACK_UNAVAILABLE: stop, no unchanged retry");
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let join = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut count = 0;
            while count < 32 && !flag.load(Ordering::Acquire) {
                if Instant::now() >= deadline {
                    return Err("bounded local server deadline".into());
                }
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let mut data = Vec::with_capacity(4096);
                        let mut chunk = [0; 256];
                        while !data.windows(4).any(|w| w == b"\r\n\r\n") {
                            stream
                                .set_read_timeout(Some(remaining(deadline, &flag)?))
                                .map_err(|e| e.to_string())?;
                            let n = stream.read(&mut chunk).map_err(|e| e.to_string())?;
                            if n == 0 || data.len() + n > 4096 {
                                return Err("invalid bounded local request".into());
                            }
                            data.extend_from_slice(&chunk[..n]);
                        }
                        let reply =
                            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
                        let mut written = 0;
                        while written < reply.len() {
                            stream
                                .set_write_timeout(Some(remaining(deadline, &flag)?))
                                .map_err(|e| e.to_string())?;
                            let n = stream.write(&reply[written..]).map_err(|e| e.to_string())?;
                            if n == 0 {
                                return Err("incomplete local response".into());
                            }
                            written += n;
                        }
                        count += 1;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(1))
                    }
                    Err(e) => return Err(e.to_string()),
                }
            }
            Ok(count)
        });
        Self {
            url: format!("http://{address}/sample"),
            stop,
            join: Some(join),
        }
    }
    fn finish(&mut self) -> Result<usize, String> {
        self.stop.store(true, Ordering::Release);
        self.join
            .take()
            .unwrap()
            .join()
            .map_err(|_| "local server panicked".to_owned())?
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}
#[test]
#[ignore = "scope350 explicit32-request loopback cohort; requires local socket capability"]
fn record_single_attempt_sampled_http_request_distribution() {
    let mut server = Server::start();
    let mut times = LatencyWindow::new(32);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (_cancel, mut receiver) = tokio::sync::watch::channel(false);
    for seq in 1..=32 {
        let request = SampledHttpRequest {
            url: server.url.clone(),
            source_revision: 17,
            source_fingerprint: 19,
            sampler_generation: 1,
            request_sequence: seq,
            provider_weight: 0,
        };
        let response = runtime
            .block_on(execute(request, &mut receiver))
            .expect("single-attempt local request failed; no retry");
        assert_eq!(response.body, b"{}");
        assert_eq!(response.request_sequence, seq);
        assert_eq!(
            (
                response.source_revision,
                response.source_fingerprint,
                response.sampler_generation
            ),
            (17, 19, 1)
        );
        if let Some(age) = response
            .received_at_us
            .checked_sub(response.request_started_us)
        {
            times.observe(age);
        } else {
            times.observe_clock_skew();
        }
    }
    assert_eq!(server.finish().unwrap(), 32);
    let v = times.distribution();
    assert_eq!(v.count, 32);
    assert_eq!(v.rejected_samples, 0);
    println!(
        "TIMING_CATEGORY {}",
        serde_json::json!({"category":"sampled_request","unit":"us",
        "bookends":"actual sampled transport request_started_us -> fully received body received_at_us",
        "clock":"checked local Unix timestamps","input_origin":"32unique single-attempt loopbackHTTP requests",
        "source_quality":"common public transport fixture; provider DNS/TLS/Binance/credentials NOT measured",
        "revision":17,"fingerprint":19,"sampler_generation":1,
        "count":v.count,"capacity":v.capacity,"p50_us":v.p50_us,"p95_us":v.p95_us,
        "p99_us":v.p99_us,"max_us":v.max_us,"readiness":v.readiness.as_str(),
        "rejected_samples":v.rejected_samples,"quantile":"existing LatencyWindow ceil((n-1)*p/100) index",
        "resolution":"microsecond floor","attempts":32,"server_joined":true})
    );
}
