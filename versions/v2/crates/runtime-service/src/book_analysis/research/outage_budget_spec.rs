use super::*;

const S: u64 = 1_000_000;
const T0: u64 = 1_000 * S;

#[test]
fn a_gap_within_the_watchdog_is_healthy() {
    let mut budget = OutageBudget::default();
    assert_eq!(budget.assess(T0 + 30 * S, T0), OutageVerdict::Healthy);
    assert_eq!(budget.to_json()["episodes"], 0);
}

#[test]
fn a_gap_beyond_the_watchdog_is_censored_and_the_study_continues() {
    let mut budget = OutageBudget::default();
    assert_eq!(budget.assess(T0 + 31 * S, T0), OutageVerdict::Opened);
    assert_eq!(budget.assess(T0 + 300 * S, T0), OutageVerdict::Censored);
    // Inputs return: the episode closes with its full length since last good.
    assert_eq!(
        budget.assess(T0 + 301 * S, T0 + 300 * S),
        OutageVerdict::Healthy
    );
    let summary = budget.to_json();
    assert_eq!(summary["episodes"], 1);
    assert_eq!(summary["censored_us"], 300 * S);
    assert_eq!(summary["longest_us"], 300 * S);
    assert_eq!(summary["open_us"], 0);
}

#[test]
fn one_episode_longer_than_fifteen_minutes_ends_the_study() {
    let mut budget = OutageBudget::default();
    assert_eq!(budget.assess(T0 + 900 * S, T0), OutageVerdict::Opened);
    assert_eq!(
        budget.assess(T0 + 900 * S + 1, T0),
        OutageVerdict::Terminal("SOURCE_OUTAGE_15M")
    );
}

#[test]
fn censored_time_over_two_hours_ends_the_study() {
    let mut budget = OutageBudget::default();
    let mut at = T0;
    // Nine closed 14 min episodes: 126 min > 120 min is reached in the ninth.
    for episode in 0..9 {
        let verdict = budget.assess(at + 840 * S, at);
        if episode < 8 {
            assert_eq!(verdict, OutageVerdict::Opened, "episode {episode}");
        } else {
            assert_eq!(verdict, OutageVerdict::Terminal("CUMULATIVE_OUTAGE_2H"));
            return;
        }
        at += 840 * S;
        assert_eq!(budget.assess(at + S, at), OutageVerdict::Healthy);
        at += 3_600 * S;
    }
    panic!("the cumulative bound never ended the study");
}

#[test]
fn a_fresh_source_without_new_references_keeps_the_episode_open() {
    let mut budget = OutageBudget::default();
    assert_eq!(budget.assess(T0 + 40 * S, T0), OutageVerdict::Opened);
    // last_good is the older clock, so it stays at T0 while references lag.
    assert_eq!(budget.assess(T0 + 50 * S, T0), OutageVerdict::Censored);
    assert_eq!(budget.to_json()["open_us"], 50 * S);
}
