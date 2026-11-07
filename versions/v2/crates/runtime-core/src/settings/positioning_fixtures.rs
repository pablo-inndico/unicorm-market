use super::super::*;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
pub(super) const V5: &str = "V2|5|41|16229632165246703923|1700000000|original-author|original-reason|BTCUSDT|10000|1|10000|600|0.01|0.25|5|5|10|0|1|0|0|5|3000|1|0|0|8|250|0,1|0,1,2,3|0,1|5000|3000|3000|15000|5000|1000|institutional-public-v1|1|4096|10000|64";
pub(super) const V6: &str = "V2|6|41|2219898347096579939|1700000000123456|original-author|original-reason|BTCUSDT|10000|1|10000|600000000|0.01|0.25|5|5|10|0|1|0|0|5|3000000|1|0|0|8|250000|0,1|0,1,2,3|0,1|5000000|3000000|3000000|15000000|5000000|1000000|institutional-public-v1|1|4096|10000|64";
pub(super) const V7: &str = "V2|7|41|16820635074682633096|1700000000123456|original-author|original-reason|BTCUSDT|10000|1|10000|600000000|0.01|0.25|5|5|10|0|1|0|0|5|3000000|1|0|0|8|250000|0,1|0,1,2,3|0,1|5000000|3000000|3000000|15000000|5000000|1000000|institutional-public-v1|1|4096|10000|64|fnv1a64-v1|1|0|0|0|0|0|1|1|1|0|1|8192|512|128|128|32|64|65536";
pub(super) const V8: &str = "V2|8|41|15153840973191529071|1700000000123456|original-author|original-reason|BTCUSDT|10000|1|10000|600000000|0.01|0.25|5|5|10|0|1|0|0|5|3000000|1|0|0|8|250000|0,1|0,1,2,3|0,1|5000000|3000000|3000000|15000000|5000000|1000000|institutional-public-v1|1|4096|10000|64|fnv1a64-v1|1|0|0|0|0|0|1|1|1|0|1|8192|512|128|128|32|64|65536|0|1|300000000|900000000|30000000|600000000";
pub(super) const V9: &str = "V2|9|41|5834864973800902247|1700000000123456|original-author|original-reason|BTCUSDT|10000|1|10000|600000000|0.01|0.25|5|5|10|0|1|0|0|5|3000000|1|0|0|8|250000|0,1|0,1,2,3|0,1|5000000|3000000|3000000|15000000|5000000|1000000|institutional-public-v1|1|4096|10000|64|fnv1a64-v1|1|0|0|0|0|0|1|1|1|0|1|8192|512|128|128|32|64|65536|0|1|300000000|900000000|30000000|600000000|300000000|600000000|300000000|600000000|300000000|600000000";

pub(super) struct Repository {
    pub(super) record: Mutex<String>,
    pub(super) saves: AtomicUsize,
    pub(super) fail: AtomicBool,
}
impl Repository {
    pub(super) fn new(record: &str) -> Self {
        Self {
            record: Mutex::new(record.to_owned()),
            saves: AtomicUsize::new(0),
            fail: AtomicBool::new(false),
        }
    }
}
impl SettingsRepository for Repository {
    fn load_latest(&self) -> Result<Option<SettingsSnapshot>, FailureCode> {
        SettingsSnapshot::deserialize(&self.record.lock().unwrap())
            .map(Some)
            .map_err(|e| e.failure_code())
    }
    fn save(&self, snapshot: &SettingsSnapshot) -> Result<(), FailureCode> {
        if self.fail.load(Ordering::Acquire) {
            return Err(FailureCode::PersistenceDegraded);
        }
        self.saves.fetch_add(1, Ordering::AcqRel);
        *self.record.lock().unwrap() = snapshot.serialize();
        Ok(())
    }
}
pub(super) fn values(p: &ObservationPolicy) -> [u64; 6] {
    [
        p.global_account_ratio_poll_us,
        p.global_account_ratio_stale_after_us,
        p.top_trader_account_ratio_poll_us,
        p.top_trader_account_ratio_stale_after_us,
        p.top_trader_position_ratio_poll_us,
        p.top_trader_position_ratio_stale_after_us,
    ]
}
pub(super) fn set(p: &mut ObservationPolicy, index: usize, value: u64) {
    match index {
        0 => p.global_account_ratio_poll_us = value,
        1 => p.global_account_ratio_stale_after_us = value,
        2 => p.top_trader_account_ratio_poll_us = value,
        3 => p.top_trader_account_ratio_stale_after_us = value,
        4 => p.top_trader_position_ratio_poll_us = value,
        5 => p.top_trader_position_ratio_stale_after_us = value,
        _ => panic!("invalid test field"),
    }
}
