//! One instant of the replay, from a stored record or from a line of the
//! run's `evidence.log`.
use v2_direction_host::LogRecord;

/// One instant of the replay: its mid, its readings and the risk role.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub at_us: u64,
    pub mid: f64,
    pub readings: Vec<(String, f64)>,
    pub risk: Option<f64>,
}

impl Step {
    /// The step of a stored direction record, if it has a mid.
    #[must_use]
    pub fn of_record(record: &LogRecord) -> Option<Self> {
        let mid = record.reference_price.filter(|m| *m > 0.0)?;
        Some(Self {
            at_us: record.instant_us,
            mid,
            readings: crate::readings::readings(record),
            risk: record.live.risk_net,
        })
    }

    /// The step of one `evidence.log` line (`runtime-service::evidence_log`):
    /// every live reading, the risk role among them.
    #[must_use]
    pub fn of_line(line: &str) -> Option<Self> {
        let mut parts = line.splitn(3, ' ');
        let at_us = parts.next()?.parse().ok()?;
        let mid: f64 = parts.next()?.parse().ok()?;
        let readings: Vec<(String, f64)> = parts
            .next()
            .unwrap_or("")
            .split(';')
            .filter_map(|pair| {
                let (name, value) = pair.split_once('=')?;
                Some((
                    name.to_owned(),
                    value.parse::<f64>().ok().filter(|v| v.is_finite())?,
                ))
            })
            .collect();
        let risk = readings.iter().find(|(n, _)| n == "risk").map(|(_, v)| *v);
        (mid > 0.0).then_some(Self {
            at_us,
            mid,
            readings,
            risk,
        })
    }
}

#[cfg(test)]
mod spec {
    use super::Step;

    #[test]
    fn a_log_line_is_a_step_with_its_risk() {
        let step = Step::of_line("7 100.5 floor=0.5;risk=-1;bad=x").unwrap();
        assert_eq!((step.at_us, step.mid, step.risk), (7, 100.5, Some(-1.0)));
        assert_eq!(step.readings.len(), 2);
        assert!(Step::of_line("7 - a=1").is_none());
    }
}
