use std::time::{SystemTime, UNIX_EPOCH};

use crate::FailureCode;

pub(crate) fn current_time_us() -> Result<u64, FailureCode> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| FailureCode::InvalidConfiguration)?;
    u64::try_from(elapsed.as_micros()).map_err(|_| FailureCode::InvalidConfiguration)
}
