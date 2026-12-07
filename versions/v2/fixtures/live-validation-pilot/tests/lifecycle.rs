use live_validation_pilot::lifecycle::*;
#[test]
fn capture_controls_are_sent_only_at_the_existing_closed_session_boundary() {
    let mut open = false;
    let mut seen = Vec::new();
    activate(|command| {
        if command == "MARKET_TOGGLE" && open {
            return Err("SESSION_OPEN");
        }
        if command == "OPEN" {
            open = true;
        }
        seen.push(command);
        Ok(())
    })
    .unwrap();
    assert_eq!(seen, vec!["APPLY", "MARKET_TOGGLE", "OPEN"]);
    assert!(open);
    retire(|command| {
        if command == "MARKET_TOGGLE" && open {
            return Err("SESSION_OPEN");
        }
        if command == "CLOSE" {
            open = false;
        }
        seen.push(command);
        Ok(())
    })
    .unwrap();
    assert!(!open);
    assert_eq!(&seen[3..], ["CLOSE", "MARKET_TOGGLE"]);
}
