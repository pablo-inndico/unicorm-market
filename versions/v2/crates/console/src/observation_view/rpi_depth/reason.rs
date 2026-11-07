pub(super) fn parse_failure_reason(value: &str) -> Result<Option<String>, String> {
    if value == "0" {
        return Ok(None);
    }
    let hexadecimal = value
        .strip_prefix('h')
        .ok_or("invalid RPI transport failure reason")?;
    if hexadecimal.is_empty()
        || hexadecimal.len() % 2 != 0
        || !hexadecimal
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err("invalid RPI transport failure reason".to_owned());
    }
    let mut bytes = Vec::with_capacity(hexadecimal.len() / 2);
    for index in (0..hexadecimal.len()).step_by(2) {
        bytes.push(
            u8::from_str_radix(&hexadecimal[index..index + 2], 16)
                .map_err(|_| "invalid RPI transport failure reason")?,
        );
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| "RPI transport failure reason is not UTF-8".to_owned())
}
