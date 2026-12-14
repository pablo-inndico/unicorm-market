#![allow(dead_code)]
#[path = "../../../../fixtures/baseline-input.rs"]
mod inputs;
pub use inputs::NOW;
use std::sync::Arc;
use v2_analysis_contracts::*;
pub type Fixture = (Arc<AnalysisInputView>, AnalysisReadContext);
pub fn fixture() -> Fixture {
    inputs::fixture()
}
pub fn sample(f: &Fixture, at: u64, mid: f64, seq: u64, x5: f64) -> Fixture {
    let mut input = (*f.0).clone();
    input.assessed_at_us = at;
    input.book = None;
    let p = input.context.as_mut().unwrap();
    let n = Arc::make_mut(&mut p.snapshot);
    n.last_tick_us = at;
    n.last_sample_index = Some(at / n.cadence_us);
    for window in [&mut n.fast, &mut n.slow] {
        window.mid_price = Some(mid);
        window.depth_imbalance = Some(0.);
    }
    fn stamp(s: &mut Arc<SourceStamp>, at: u64, seq: u64) {
        let s = Arc::make_mut(s);
        s.event_at_us = at;
        s.received_at_us = at;
        s.calculated_at_us = at;
        s.published_at_us = at;
        s.current.sequence = seq;
        s.publication_revision = seq;
    }
    stamp(p.source.as_mut().unwrap(), at, seq);
    let e = input.evidence.as_mut().unwrap();
    let n = Arc::make_mut(&mut e.snapshot);
    n.generated_at_us = at;
    n.revision = seq;
    for family in [&mut n.executed_flow, &mut n.liquidity] {
        family.event_time_us = at;
        family.receive_time_us = at;
    }
    n.executed_flow.metrics[0].value = Some(x5);
    for lineage in [e.executed.as_mut().unwrap(), e.liquidity.as_mut().unwrap()] {
        stamp(&mut lineage.current, at, seq);
        if let Some(prev) = &mut lineage.previous {
            stamp(prev, at - 1, seq - 1);
        }
    }
    let mut c = f.1.clone();
    c.as_of_us = at;
    c.sources = vec![
        input
            .context
            .as_ref()
            .unwrap()
            .source
            .as_ref()
            .unwrap()
            .current
            .clone(),
        e.executed.as_ref().unwrap().current.current.clone(),
        e.liquidity.as_ref().unwrap().current.current.clone(),
    ];
    (Arc::new(input), c)
}
pub fn emit(
    s: &mut v2_market_analysis::StatisticalStudy,
    f: &Fixture,
    at: u64,
    index: usize,
    signal: bool,
) {
    let x = (index % 20) as f64 / 10. - 0.95;
    let noise = (index / 20 % 5) as f64 - 2.;
    let y = if signal { 30. * x + noise } else { noise };
    let seq = 20 + index as u64 * 2;
    let (input, c) = sample(f, at, 10000., seq, x);
    s.capture_origin(input, &c).unwrap();
    let (input, c) = sample(
        f,
        at + c.settings.candidate().operation_horizon_us,
        10000. + y,
        seq + 1,
        x,
    );
    s.observe(input, &c).unwrap();
}
pub fn study(signal: bool, test_count: usize) -> v2_market_analysis::StudyReport {
    let f = fixture();
    let p = FrozenStudyProtocol::v1(f.1.settings.clone(), NOW, 16 * 1024 * 1024).unwrap();
    let stride = p.origin_stride_us();
    let mut s = v2_market_analysis::StatisticalStudy::new(p.clone()).unwrap();
    for i in 0..128 {
        emit(
            &mut s,
            &f,
            p.timeline().fit.start_us + i as u64 * stride,
            i,
            signal,
        );
    }
    for i in 0..128 {
        emit(
            &mut s,
            &f,
            p.timeline().calibration.start_us + i as u64 * stride,
            128 + i,
            signal,
        );
    }
    s.seal_models(p.timeline().test.start_us).unwrap();
    let mut index = 256;
    for (block, &count) in p.test_blocks().iter().zip(&[166, 167, 167]) {
        for j in 0..count {
            if index - 256 >= test_count {
                break;
            }
            emit(
                &mut s,
                &f,
                block.start_us + j as u64 * stride,
                index,
                signal,
            );
            index += 1;
        }
    }
    s.finish(p.timeline().test.end_us).unwrap()
}

pub fn prefix(
    f: &Fixture,
    zero: bool,
) -> (
    Arc<FrozenStudyProtocol>,
    v2_market_analysis::StatisticalStudy,
) {
    let p = FrozenStudyProtocol::v1(f.1.settings.clone(), NOW, 16 * 1024 * 1024).unwrap();
    let mut s = v2_market_analysis::StatisticalStudy::new(p.clone()).unwrap();
    for phase in 0..2 {
        let start = if phase == 0 {
            p.timeline().fit.start_us
        } else {
            p.timeline().calibration.start_us
        };
        for i in 0..128 {
            let at = start + i as u64 * p.origin_stride_us();
            let x = (i % 20) as f64 / 10. - 0.95;
            let seq = 20 + (phase * 128 + i) as u64 * 2;
            let (input, c) = sample(f, at, 10000., seq, x);
            s.capture_origin(input, &c).unwrap();
            let y = if zero { 0. } else { 30. * x };
            let (input, c) = sample(
                f,
                at + c.settings.candidate().operation_horizon_us,
                10000. + y,
                seq + 1,
                x,
            );
            s.observe(input, &c).unwrap();
        }
    }
    s.seal_models(p.timeline().test.start_us).unwrap();
    (p, s)
}
