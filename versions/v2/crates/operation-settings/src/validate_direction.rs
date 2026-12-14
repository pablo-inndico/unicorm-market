//! Cross-checks of the direction settings: rules that tie one key to
//! another, so a file cannot describe a ladder that cannot work.
use crate::DirectionSettings;

impl DirectionSettings {
    /// The first key that contradicts another one.
    ///
    /// The slow rungs are ordered, thesis first; risk and timing are
    /// shorter than the thesis, so a short window can never be read as a
    /// slow one; a window cannot ask for more persistent parts than it is
    /// cut in; and the grid of the rolling state must hold the longest
    /// rung, with two steps to spare for the boundary it ends on.
    /// Otherwise that rung would warm up for ever.
    pub(crate) fn invalid_cross_key(&self) -> Option<&'static str> {
        let (ladder, host) = (&self.ladder, &self.host);
        let [short, mid, long] = ladder.context_us();
        let [_, risk_slow] = ladder.risk_us();
        let [_, timing_slow] = ladder.timing_us();
        let held_us = (host.grid_capacity as u64).saturating_mul(host.grid_step_us);
        let outer_us = (self.channel.outer_windows as u64).saturating_mul(ladder.thesis_us);
        let needed_us = long.saturating_add(host.grid_step_us.saturating_mul(2));
        let checks = [
            ("ladder.context_short_us", ladder.thesis_us <= short),
            ("ladder.context_mid_us", short < mid),
            ("ladder.context_long_us", mid < long),
            ("ladder.risk_slow_us", risk_slow < ladder.thesis_us),
            ("ladder.timing_slow_us", timing_slow < ladder.thesis_us),
            (
                "ladder.persistence_min_parts",
                ladder.persistence_min_parts <= ladder.persistence_parts,
            ),
            ("direction.grid_capacity", held_us >= needed_us),
            (
                "channel.outer_windows",
                outer_us.saturating_add(host.grid_step_us.saturating_mul(2)) <= held_us,
            ),
            (
                "volume.min_level_us",
                self.volume.min_level_us <= self.volume.level_window_us,
            ),
            (
                "move_state.revert_min",
                self.move_state.revert_min >= self.move_state.deteriorate_min,
            ),
            (
                "channel.hot_open_end_min",
                self.channel.hot_open_start_min <= self.channel.hot_open_end_min,
            ),
            (
                "channel.hot_close_end_min",
                self.channel.hot_close_start_min <= self.channel.hot_close_end_min,
            ),
        ];
        checks.iter().find(|(_, valid)| !valid).map(|(key, _)| *key)
    }
}
