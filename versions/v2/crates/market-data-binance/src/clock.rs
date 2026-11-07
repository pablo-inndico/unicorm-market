use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) fn now_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros() as u64
}

#[cfg(test)]
mod tests {
    use super::now_us;

    #[test]
    fn local_receive_clock_is_available() {
        assert!(now_us() > 0);
    }
}
