//! Exact nearest-rank microsecond distributions, bounded before any measured work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Bound {
    pub low: u64,
    pub high: u64,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Summary {
    pub count: usize,
    pub max: u64,
    pub ranks: [Option<Bound>; 3],
    pub tail: usize,
}
impl Summary {
    pub fn below(&self, p50: u64, p95: u64, p99: u64, max: Option<u64>) -> bool {
        self.count > 0
            && self
                .ranks
                .iter()
                .zip([p50, p95, p99])
                .all(|(v, limit)| v.is_some_and(|v| v.high < limit))
            && max.is_none_or(|v| self.max < v)
    }
    pub fn json(self) -> serde_json::Value {
        serde_json::json!({"count":self.count,"p50_us":self.ranks[0].map(|v|[v.low,v.high]),
            "p95_us":self.ranks[1].map(|v|[v.low,v.high]),"p99_us":self.ranks[2].map(|v|[v.low,v.high]),
            "max_us":self.max,"overflow_range_count":self.tail,
            "state":if self.count == 0 {"NO_SAMPLES"}else{"OBSERVED"}})
    }
}
enum Storage {
    Samples(Vec<u32>),
    Dense(Vec<u32>),
}
pub(super) struct Distribution {
    storage: Storage,
    capacity: usize,
    count: usize,
    max: u64,
    tail: usize,
    tail_min: u64,
    sorted: bool,
}
impl Distribution {
    pub fn new(capacity: usize, dense_limit: usize) -> Self {
        let storage = if capacity > dense_limit + 1 {
            Storage::Dense(vec![0; dense_limit + 1])
        } else {
            Storage::Samples(Vec::with_capacity(capacity))
        };
        Self {
            storage,
            capacity,
            count: 0,
            max: 0,
            tail: 0,
            tail_min: u64::MAX,
            sorted: false,
        }
    }
    pub fn record(&mut self, value: u64) -> bool {
        if self.sorted || self.count == self.capacity {
            return false;
        }
        let Ok(short) = u32::try_from(value) else {
            return false;
        };
        match &mut self.storage {
            Storage::Samples(values) => values.push(short),
            Storage::Dense(bins) => {
                if let Some(bin) = bins.get_mut(short as usize) {
                    let Some(next) = bin.checked_add(1) else {
                        return false;
                    };
                    *bin = next;
                } else {
                    self.tail += 1;
                    self.tail_min = self.tail_min.min(value);
                }
            }
        }
        self.count += 1;
        self.max = self.max.max(value);
        true
    }
    pub fn count(&self) -> usize {
        self.count
    }
    pub fn finish(&mut self) -> Summary {
        if let Storage::Samples(values) = &mut self.storage {
            values.sort_unstable();
        }
        self.sorted = true;
        let ranks = [50, 95, 99].map(|p| self.rank(p));
        Summary {
            count: self.count,
            max: self.max,
            ranks,
            tail: self.tail,
        }
    }
    fn rank(&self, p: usize) -> Option<Bound> {
        if self.count == 0 {
            return None;
        }
        let rank = (self.count * p).div_ceil(100).max(1);
        match &self.storage {
            Storage::Samples(values) => {
                let v = u64::from(values[rank - 1]);
                Some(Bound { low: v, high: v })
            }
            Storage::Dense(bins) => {
                let mut seen = 0usize;
                for (value, count) in bins.iter().enumerate() {
                    seen += *count as usize;
                    if seen >= rank {
                        return Some(Bound {
                            low: value as u64,
                            high: value as u64,
                        });
                    }
                }
                Some(Bound {
                    low: self.tail_min,
                    high: self.max,
                })
            }
        }
    }
}
