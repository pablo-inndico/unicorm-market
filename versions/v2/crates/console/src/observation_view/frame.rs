pub(super) fn decode(value: &str) -> Result<Vec<u8>, String> {
    let mut parts = value.split(':');
    if parts.next() != Some("obs1") {
        return Err("unknown frame version".to_owned());
    }
    let length = parts
        .next()
        .ok_or("missing frame length")?
        .parse::<usize>()
        .map_err(|_| "invalid frame length")?;
    let hexadecimal = parts.next().ok_or("missing frame payload")?;
    if parts.next().is_some()
        || hexadecimal.len() != length.saturating_mul(2)
        || hexadecimal.len() % 2 != 0
    {
        return Err("frame length mismatch".to_owned());
    }
    hexadecimal
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let text = std::str::from_utf8(pair).map_err(|_| "invalid frame hexadecimal")?;
            if !pair
                .iter()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))
            {
                return Err("invalid frame hexadecimal".to_owned());
            }
            u8::from_str_radix(text, 16).map_err(|_| "invalid frame hexadecimal".to_owned())
        })
        .collect()
}
