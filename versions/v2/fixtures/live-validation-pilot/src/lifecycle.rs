//! Preserve existing service-owned CLOSED boundaries; this client grants no new authority.
pub fn activate(
    mut send: impl FnMut(&'static str) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    for command in ["APPLY", "MARKET_TOGGLE", "OPEN"] {
        send(command)?;
    }
    Ok(())
}
pub fn retire(
    mut send: impl FnMut(&'static str) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    for command in ["CLOSE", "MARKET_TOGGLE"] {
        send(command)?;
    }
    Ok(())
}
