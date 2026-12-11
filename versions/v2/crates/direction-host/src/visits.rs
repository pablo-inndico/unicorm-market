//! Visits of the traded price to a band: did the band hold or break?
//!
//! Definition: the price visits a band from the moment a trade prints in
//! it until a trade prints in another band. A visit that came from one
//! side and leaves by the other BROKE the band: the price traded through
//! it. A visit that leaves by the side it came from HELD it, provided the
//! aggressor notional that pushed into it during the visit (buys on a
//! visit from below, sells on one from above) reached
//! `zones.min_hold_quote`; with less the band was not tested and nothing
//! is counted. Bands jumped over between two prints broke. The rule is
//! the same above and below. The threshold is a hypothesis.
use v2_entry_signals::units::QuoteAmount;

/// What a visit left at a band.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Outcome {
    Held { band: i64, absorbed: QuoteAmount },
    Broken { band: i64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Visit {
    band: i64,
    /// +1 when the price came from below, -1 from above, 0 unknown.
    from: i64,
    absorbed: QuoteAmount,
}

/// The visit in course.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Visits {
    min_hold_quote: QuoteAmount,
    /// Most bands counted as jumped over by one print.
    reach: i64,
    visit: Option<Visit>,
}

impl Visits {
    pub(crate) fn new(min_hold_quote: QuoteAmount, reach: usize) -> Self {
        Self {
            min_hold_quote,
            reach: i64::try_from(reach).unwrap_or(i64::MAX),
            visit: None,
        }
    }

    /// One trade of `quote` in `band`, with a buyer or a seller as the
    /// aggressor. Gives what the visits it ends left behind.
    pub(crate) fn trade(&mut self, band: i64, buyer: bool, quote: QuoteAmount) -> Vec<Outcome> {
        let push = if buyer { 1 } else { -1 };
        let pushed = |from: i64| {
            if from == push && quote.is_finite() {
                quote.max(0.0)
            } else {
                0.0
            }
        };
        let mut outcomes = Vec::new();
        match &mut self.visit {
            Some(visit) if visit.band == band => visit.absorbed += pushed(visit.from),
            Some(visit) => {
                let way = (band - visit.band).signum();
                if visit.from == way {
                    outcomes.push(Outcome::Broken { band: visit.band });
                } else if visit.from == -way && visit.absorbed >= self.min_hold_quote {
                    outcomes.push(Outcome::Held {
                        band: visit.band,
                        absorbed: visit.absorbed,
                    });
                }
                let jumped = (band - visit.band).abs().saturating_sub(1).min(self.reach);
                let over = (1..=jumped).map(|step| Outcome::Broken {
                    band: visit.band + way * step,
                });
                outcomes.extend(over);
                *visit = Visit {
                    band,
                    from: way,
                    absorbed: pushed(way),
                };
            }
            None => {
                self.visit = Some(Visit {
                    band,
                    from: 0,
                    absorbed: 0.0,
                });
            }
        }
        outcomes
    }
}

#[cfg(test)]
#[path = "visits_spec.rs"]
mod spec;
