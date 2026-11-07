use super::{exact_sum::ExactAmount, *};
use crate::{
    LimitationCode as L, LimitationSet, ObservationAvailability, ObservationHeader, SourceIdentity,
};
use std::collections::VecDeque;
use v2_runtime_core::{DurationMicros, QuoteAmount, UnixMicros, quote_amount_per_second};

#[derive(Clone, Copy)]
struct Contribution {
    receive_time_us: UnixMicros,
    amount: QuoteAmount,
    limitations: LimitationSet,
    side: LiquidationOrderSide,
}

/// Pure active-window arithmetic. Runtime separately owns the full applied Settings Arc.
pub struct LiquidationReducer {
    window_us: DurationMicros,
    capacity: usize,
    values: VecDeque<Contribution>,
    sums: [ExactAmount; 2],
    counts: [usize; 2],
    limitation_counts: [usize; 64],
    source: Option<SourceIdentity>,
    assessed_us: UnixMicros,
    input_watermark_us: UnixMicros,
    // Newest affected times: invalid, product overflow, admission, capacity. Zero=absent.
    gaps: [UnixMicros; 4],
}

impl LiquidationReducer {
    /// Preallocate bounded rows once; reject invalid policy or allocation failure.
    pub fn new(window_us: DurationMicros, capacity: usize) -> Option<Self> {
        if window_us == 0 || !(1..=MAX_LIQUIDATION_SAMPLES).contains(&capacity) {
            return None;
        }
        let mut values = VecDeque::new();
        values.try_reserve_exact(capacity).ok()?;
        Some(Self {
            window_us,
            capacity,
            values,
            sums: [ExactAmount::default(); 2],
            counts: [0; 2],
            limitation_counts: [0; 64],
            source: None,
            assessed_us: 0,
            input_watermark_us: 0,
            gaps: [0; 4],
        })
    }

    /// Accept receive-ordered snapshots, retaining equal-time arrivals distinctly.
    pub fn apply(
        &mut self,
        fact: LiquidationDetails,
        h: ObservationHeader,
    ) -> LiquidationApplyOutcome {
        use LiquidationApplyOutcome::*;
        if self
            .source
            .is_some_and(|s| !same_origin(s, h.sample.source))
        {
            return RejectedIdentity;
        }
        let received = h.sample.receive_time_us;
        if received == 0 || received < self.input_watermark_us {
            return RejectedOrder;
        }
        let now = self.assessed_us.max(received);
        if now - received >= self.window_us {
            return RejectedExpired;
        }
        let amount = observed_snapshot_notional(&fact, &h);
        if matches!(
            amount,
            Err(LiquidationFormulaError::InvalidFact | LiquidationFormulaError::UnsupportedQuantity)
        ) {
            if self.source.is_some() {
                self.advance(now);
                self.gaps[0] = self.gaps[0].max(received);
                self.input_watermark_us = received;
            }
            return RejectedInvalid;
        }
        self.advance(now);
        self.source = Some(h.sample.source);
        self.input_watermark_us = received;
        let Ok(amount) = amount else {
            self.gaps[1] = self.gaps[1].max(received);
            return RejectedArithmetic;
        };
        let evicted = if self.values.len() == self.capacity {
            let old = self.values.pop_front().expect("full ring has a front");
            self.remove(old);
            self.gaps[3] = self.gaps[3].max(old.receive_time_us);
            true
        } else {
            false
        };
        let index = side_index(fact.side);
        assert!(
            self.sums[index].checked_add(amount),
            "bounded finite products fit fixed sum"
        );
        self.counts[index] += 1;
        for code in h.limitations.iter() {
            self.limitation_counts[usize::from(code.code() - 1)] += 1;
        }
        self.values.push_back(Contribution {
            receive_time_us: received,
            amount,
            limitations: h.limitations,
            side: fact.side,
        });
        if evicted {
            AppliedCapacityLoss
        } else {
            Applied
        }
    }

    /// Move assessment forward without changing input order or inventing samples.
    pub fn advance(&mut self, now_us: UnixMicros) -> bool {
        if now_us < self.assessed_us {
            return false;
        }
        self.assessed_us = now_us;
        let cutoff = now_us.saturating_sub(self.window_us);
        while self
            .values
            .front()
            .is_some_and(|v| v.receive_time_us <= cutoff)
        {
            let value = self.values.pop_front().expect("front was present");
            self.remove(value);
        }
        for affected in &mut self.gaps {
            if *affected != 0 && now_us >= *affected && now_us - *affected >= self.window_us {
                *affected = 0;
            }
        }
        true
    }

    /// Delayed same-origin in-window loss changes neither sample counts nor endpoints.
    pub fn record_loss(&mut self, source: SourceIdentity, received_us: UnixMicros) -> bool {
        if received_us == 0
            || received_us > self.assessed_us
            || !self.source.is_some_and(|s| same_origin(s, source))
        {
            return false;
        }
        if self.assessed_us - received_us >= self.window_us {
            return false;
        }
        self.gaps[2] = self.gaps[2].max(received_us);
        true
    }

    /// Reset bindings and quality while reusing preallocated row storage.
    pub fn reset(&mut self) {
        self.values.clear();
        self.sums = [ExactAmount::default(); 2];
        self.counts = [0; 2];
        self.limitation_counts = [0; 64];
        self.source = None;
        self.assessed_us = 0;
        self.input_watermark_us = 0;
        self.gaps = [0; 4];
    }

    /// Requested owned row allocation; fixed shell/allocator overhead is separate.
    pub fn retained_allocation_bytes(&self) -> usize {
        self.values.capacity() * std::mem::size_of::<Contribution>()
    }

    /// Fixed-size result; source freshness must additionally be intersected by runtime.
    pub fn view(&self) -> LiquidationWindowView {
        let first = self.values.front().map(|v| v.receive_time_us);
        let last = self.values.back().map(|v| v.receive_time_us);
        let span = first.zip(last).map_or(0, |(a, b)| b - a);
        let mut limitations = LimitationSet::from_codes([L::PartialProviderCoverage]);
        for code in L::ALL {
            if self.limitation_counts[usize::from(code.code() - 1)] > 0 {
                limitations.insert(code);
            }
        }
        for (affected, code) in self.gaps.iter().zip([
            L::InvalidProviderValue,
            L::ArithmeticOverflow,
            L::AdmissionLoss,
            L::ReducerCapacityLoss,
        ]) {
            if *affected != 0 {
                limitations.insert(code);
            }
        }
        let blocked = limitations
            .iter()
            .any(|code| !matches!(code, L::PartialProviderCoverage | L::PayloadIdentityMissing));
        let sides = [LiquidationOrderSide::Buy, LiquidationOrderSide::Sell].map(|side| {
            let i = side_index(side);
            let mut quality = limitations;
            let notional = if blocked || self.counts[i] == 0 {
                None
            } else {
                self.sums[i].rounded()
            };
            if !blocked && self.counts[i] > 0 && notional.is_none() {
                quality.insert(L::ArithmeticOverflow);
            }
            let intensity = if let Some(amount) = notional {
                if span == 0 {
                    quality.insert(L::ZeroDenominator);
                    None
                } else {
                    match quote_amount_per_second(amount, span) {
                        Ok(value) => Some(value),
                        Err(_) => {
                            quality.insert(L::ArithmeticOverflow);
                            None
                        }
                    }
                }
            } else {
                None
            };
            LiquidationSideView {
                side,
                samples: self.counts[i],
                notional,
                intensity,
                limitations: quality,
            }
        });
        let availability = if blocked {
            ObservationAvailability::Unavailable
        } else if !self.values.is_empty() {
            ObservationAvailability::Partial
        } else if self.source.is_some() {
            ObservationAvailability::Stale
        } else {
            ObservationAvailability::Warming
        };
        LiquidationWindowView {
            formula_version: LIQUIDATION_FORMULA_VERSION,
            rate_basis: LiquidationRateBasis::ReceivedSnapshotSpan,
            window_us: self.window_us,
            assessed_at_us: self.assessed_us,
            source: self.source,
            first_receive_time_us: first,
            last_receive_time_us: last,
            last_input_receive_time_us: (self.input_watermark_us != 0)
                .then_some(self.input_watermark_us),
            covered_span_us: span,
            retained_samples: self.values.len(),
            sides,
            limitations,
            availability,
        }
    }

    fn remove(&mut self, row: Contribution) {
        let i = side_index(row.side);
        assert!(
            self.sums[i].checked_remove(row.amount),
            "retained product belongs to exact sum"
        );
        self.counts[i] -= 1;
        for code in row.limitations.iter() {
            self.limitation_counts[usize::from(code.code() - 1)] -= 1;
        }
    }
}

fn side_index(side: LiquidationOrderSide) -> usize {
    usize::from(side.code() - 1)
}

fn same_origin(a: SourceIdentity, b: SourceIdentity) -> bool {
    a.venue == b.venue
        && a.market_family == b.market_family
        && a.pair == b.pair
        && a.route == b.route
        && a.source_generation == b.source_generation
        && a.settings_revision == b.settings_revision
        && a.settings_fingerprint == b.settings_fingerprint
}

#[cfg(test)]
#[path = "reducer_spec.rs"]
mod spec;
