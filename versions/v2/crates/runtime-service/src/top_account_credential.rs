//! Opt-in bounded process-only credential input; no ambient environment lookup.
use std::io::BufRead;
use v2_market_data_binance::positioning::MarketDataCredential;
pub(crate) fn load() -> Result<Option<MarketDataCredential>, &'static str> {
    let enabled = std::env::args_os().any(|a| a == "--top-account-credential-stdin");
    read_from(&mut std::io::stdin().lock(), enabled)
}
fn read_from(
    reader: &mut impl BufRead,
    enabled: bool,
) -> Result<Option<MarketDataCredential>, &'static str> {
    if !enabled {
        return Ok(None);
    }
    // One bounded newline-or-EOF record; never consume following material.
    struct Material(Vec<u8>);
    impl Drop for Material {
        fn drop(&mut self) {
            self.0.fill(0);
        }
    }
    let mut bytes = Material(Vec::with_capacity(128));
    let mut bounded = std::io::Read::take(reader, 4097);
    std::io::BufRead::read_until(&mut bounded, b'\n', &mut bytes.0)
        .map_err(|_| "top-account credential input unavailable")?;
    if bytes.0.last() == Some(&b'\n') {
        bytes.0.pop();
        if bytes.0.last() == Some(&b'\r') {
            bytes.0.pop();
        }
    }
    if bytes.0.is_empty() || bytes.0.len() > 4096 {
        return Err("invalid top-account credential input");
    }
    let value =
        std::str::from_utf8(&bytes.0).map_err(|_| "invalid top-account credential input")?;
    let credential =
        MarketDataCredential::new(value, 1).map_err(|_| "invalid top-account credential input")?;
    Ok(Some(credential))
}
#[cfg(test)]
pub(crate) fn read_for_position_fixture(
    reader: &mut impl std::io::BufRead,
) -> Result<Option<v2_market_data_binance::positioning::MarketDataCredential>, &'static str> {
    read_from(reader, true)
}

#[cfg(test)]
mod spec {
    use super::*;
    #[test]
    fn no_opt_in_does_not_read_even_one_byte() {
        struct Refuse;
        impl std::io::Read for Refuse {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                panic!("unexpected secret read")
            }
        }
        impl BufRead for Refuse {
            fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
                panic!("unexpected read")
            }
            fn consume(&mut self, _: usize) {}
        }
        assert!(read_from(&mut Refuse, false).unwrap().is_none());
    }
    #[test]
    fn bounded_single_record_capability_is_process_only_and_redacted() {
        let key = ["synthetic", "f2", "stdin", "canary"].join("-");
        let data = format!("{key}\nignored-second-record");
        let mut input = std::io::Cursor::new(data.as_bytes());
        let c = read_from(&mut input, true)
            .unwrap()
            .expect("missing explicit credential");
        assert_eq!(c.rotation_generation(), 1);
        assert!(!format!("{c:?}").contains(&key));
        assert_eq!(input.position() as usize, key.len() + 1);
    }
    #[test]
    fn invalid_overflow_or_empty_material_has_only_static_errors() {
        for x in [String::new(), "x".repeat(4097), "invalid key\n".into()] {
            assert!(read_from(&mut std::io::Cursor::new(x), true).is_err());
        }
    }
}
