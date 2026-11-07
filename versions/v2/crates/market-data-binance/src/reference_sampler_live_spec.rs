use std::{
    thread,
    time::{Duration, Instant},
};

use crate::{
    FundingPolicyDisposition, FundingPolicyRequest, FundingPolicySampler,
    FundingPolicySamplerConfig, ProviderBasisRequest, ProviderBasisSampler,
    ProviderBasisSamplerConfig, SampledWorkerState, SampledWorkerStatus,
};

const REVISION: u64 = 501;
const FINGERPRINT: u64 = 9_001;
const FUNDING_ENDPOINT: &str = "https://fapi.binance.com/fapi/v1/fundingInfo";
const BASIS_ENDPOINT: &str = "https://fapi.binance.com/futures/data/basis?pair=BTCUSDT&contractType=PERPETUAL&period=5m&limit=1";

#[test]
#[ignore = "requires credential-free Binance public network access"]
fn credential_free_live_reference_samplers_report_bounded_evidence() {
    let mut funding = FundingPolicySampler::start(FundingPolicySamplerConfig {
        endpoint: FUNDING_ENDPOINT.to_owned(),
        request: FundingPolicyRequest {
            symbol: "BTCUSDT".to_owned(),
            source_revision: REVISION,
            source_fingerprint: FINGERPRINT,
            sampler_generation: 0,
            request_sequence: 0,
        },
        poll_interval: Duration::from_millis(500),
        recovery_backoff: Duration::from_millis(100),
    })
    .expect("start live funding-policy sampler");
    let mut basis = ProviderBasisSampler::start(ProviderBasisSamplerConfig {
        endpoint: BASIS_ENDPOINT.to_owned(),
        request: ProviderBasisRequest {
            pair: "BTCUSDT".to_owned(),
            source_revision: REVISION,
            source_fingerprint: FINGERPRINT,
            sampler_generation: 0,
            request_sequence: 0,
        },
        poll_interval: Duration::from_millis(500),
        recovery_backoff: Duration::from_millis(100),
    })
    .expect("start live provider-basis sampler");

    let mut funding_proof = LiveProof::default();
    let mut basis_proof = LiveProof::default();
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if let Some(sample) = funding.poll().expect("poll funding sampler") {
            let (symbol, started, received) = funding_times(&sample);
            assert_eq!(symbol, "BTCUSDT");
            funding_proof.observe(started, received);
        }
        if let Some(sample) = basis.poll().expect("poll basis sampler") {
            assert_eq!(sample.pair, "BTCUSDT");
            assert_eq!(sample.contract_type, "PERPETUAL");
            assert_eq!(sample.period, "5m");
            assert_eq!(sample.source_revision, REVISION);
            assert_eq!(sample.source_fingerprint, FINGERPRINT);
            basis_proof.observe(sample.request_started_us, sample.received_at_us);
        }
        let funding_status = funding.status();
        let basis_status = basis.status();
        if complete(&funding_proof, &funding_status) && complete(&basis_proof, &basis_status) {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }

    let funding_status = funding.status();
    let basis_status = basis.status();
    assert_explicit("funding-policy", &funding_proof, &funding_status);
    assert_explicit("provider-basis", &basis_proof, &basis_status);

    let shutdown_started = Instant::now();
    funding.shutdown().expect("bounded funding shutdown");
    let funding_shutdown_us = micros(shutdown_started.elapsed());
    let shutdown_started = Instant::now();
    basis.shutdown().expect("bounded basis shutdown");
    let basis_shutdown_us = micros(shutdown_started.elapsed());

    println!(
        "SLICE_C_LIVE=endpoint={FUNDING_ENDPOINT};{};shutdown_us={funding_shutdown_us}",
        funding_proof.report(&funding_status)
    );
    println!(
        "SLICE_C_LIVE=endpoint={BASIS_ENDPOINT};{};shutdown_us={basis_shutdown_us}",
        basis_proof.report(&basis_status)
    );
}

#[derive(Default)]
struct LiveProof {
    accepted: u64,
    received: Vec<u64>,
    latencies: Vec<u64>,
}

impl LiveProof {
    fn observe(&mut self, started: u64, received: u64) {
        assert!(started > 0 && received >= started);
        self.accepted += 1;
        self.received.push(received);
        self.latencies.push(received - started);
    }

    fn report(&self, status: &SampledWorkerStatus) -> String {
        format!(
            "requests={};accepted={};first_received_us={};last_received_us={};cadence_us={};latency_min_us={};latency_max_us={};state={:?};rate_limits={};queue_high_water={};drops={};reason={}",
            status.requests,
            self.accepted,
            self.received.first().copied().unwrap_or_default(),
            self.received.last().copied().unwrap_or_default(),
            cadence(&self.received),
            self.latencies.iter().min().copied().unwrap_or_default(),
            self.latencies.iter().max().copied().unwrap_or_default(),
            status.state,
            status.rate_limits,
            status.queue_high_water,
            status.dropped_outputs,
            status.unavailable_reason.as_deref().unwrap_or("none"),
        )
    }
}

fn funding_times(value: &FundingPolicyDisposition) -> (&str, u64, u64) {
    match value {
        FundingPolicyDisposition::Reported(sample) => {
            assert_eq!(sample.source_revision, REVISION);
            assert_eq!(sample.source_fingerprint, FINGERPRINT);
            (
                &sample.symbol,
                sample.request_started_us,
                sample.received_at_us,
            )
        }
        FundingPolicyDisposition::NotReported {
            symbol,
            request_started_us,
            received_at_us,
            source_revision,
            source_fingerprint,
            ..
        } => {
            assert_eq!(
                (*source_revision, *source_fingerprint),
                (REVISION, FINGERPRINT)
            );
            (symbol, *request_started_us, *received_at_us)
        }
    }
}

fn complete(proof: &LiveProof, status: &SampledWorkerStatus) -> bool {
    proof.accepted >= 2 || explicit_failure(status)
}

fn assert_explicit(family: &str, proof: &LiveProof, status: &SampledWorkerStatus) {
    assert_eq!(
        (status.source_revision, status.source_fingerprint),
        (REVISION, FINGERPRINT)
    );
    assert!(
        proof.accepted >= 2 || explicit_failure(status),
        "{family} produced neither two samples nor explicit bounded unavailability: {}",
        proof.report(status)
    );
}

fn explicit_failure(status: &SampledWorkerStatus) -> bool {
    status.requests > 0
        && matches!(
            status.state,
            SampledWorkerState::Unavailable | SampledWorkerState::RateLimited
        )
        && status.unavailable_reason.is_some()
}

fn cadence(received: &[u64]) -> u64 {
    received
        .windows(2)
        .next()
        .map_or(0, |pair| pair[1].saturating_sub(pair[0]))
}

fn micros(value: Duration) -> u64 {
    u64::try_from(value.as_micros()).unwrap_or(u64::MAX)
}
