//! Settings of the direction layer.
//! PROPOSED values, not yet approved by the operator; every one is a
//! hypothesis parameter.

use crate::{
    ChannelSettings, ContextScaleSettings, ConvictionSettings, DirectionHostSettings,
    ExposureSettings, LevelMapSettings, PullbackSettings, SupervisorSettings, WallSettings,
};

bounded_section! {
    /// Horizon ladder: the window each role looks at, in microseconds.
    LadderSettings, "ladder", {
        /// Thesis: 10 minutes (proposed).
        thesis_us: u64 = 600_000_000 => 60_000_000..=86_400_000_000,
        /// Context: 20, 40 and 80 minutes (proposed).
        context_short_us: u64 = 1_200_000_000 => 60_000_000..=86_400_000_000,
        context_mid_us: u64 = 2_400_000_000 => 60_000_000..=86_400_000_000,
        context_long_us: u64 = 4_800_000_000 => 60_000_000..=86_400_000_000,
        /// Risk: 30 and 60 seconds (proposed).
        risk_fast_us: u64 = 30_000_000 => 1_000_000..=3_600_000_000,
        risk_slow_us: u64 = 60_000_000 => 1_000_000..=3_600_000_000,
        /// Timing: 1 and 5 seconds (proposed).
        timing_fast_us: u64 = 1_000_000 => 100_000..=60_000_000,
        timing_slow_us: u64 = 5_000_000 => 100_000..=60_000_000,
        /// Equal parts a slow window is cut in to confirm that its move is
        /// spread over it (`direction-host::persistence`). PROPOSED.
        persistence_parts: usize = 4 => 2..=16,
        /// Parts that must move with the window. PROPOSED.
        persistence_min_parts: usize = 3 => 1..=16,
        /// Share of an even part of the move a part must carry. PROPOSED.
        persistence_min_share: f64 = 0.25 => 0.0..=1.0
    }
}

impl LadderSettings {
    /// The context windows, shortest first.
    pub const fn context_us(&self) -> [u64; 3] {
        [
            self.context_short_us,
            self.context_mid_us,
            self.context_long_us,
        ]
    }
    /// The risk windows, shortest first.
    pub const fn risk_us(&self) -> [u64; 2] {
        [self.risk_fast_us, self.risk_slow_us]
    }
    /// The timing windows, shortest first.
    pub const fn timing_us(&self) -> [u64; 2] {
        [self.timing_fast_us, self.timing_slow_us]
    }
}

bounded_section! {
    /// Fusion rule (`entry-signals::fusion`). PROPOSED hypothesis values.
    FusionSettings, "fusion", {
        /// Smallest mean signed strength at which a family takes a side.
        family_min_net: f64 = 0.1 => 0.0..=1.0,
        /// Smallest mean of family nets at which a role takes a side.
        role_min_net: f64 = 0.1 => 0.0..=1.0,
        /// Families that must side with the decision; never fewer than two.
        min_families: usize = 2 => 2..=8,
        /// Context rungs that must take the side of the thesis. PROPOSED
        /// hypothesis value; there are three rungs.
        min_context_rungs: usize = 2 => 1..=3,
        /// Share of the slow voting strength the winning side must hold
        /// (`entry-signals::agreement`). PROPOSED hypothesis value; a share
        /// of agreement, not a probability.
        min_side_share: f64 = 0.6 => 0.5..=1.0,
        /// On: a slow piece that voted keeps its side while its reading
        /// keeps its sign, and lets go only when the reading crosses zero
        /// (`entry-signals::pieces::engine`, a Schmitt trigger whose exit
        /// is zero). Off: every vote is read anew at each instant.
        hold_slow_votes: bool = false => false..=true
    }
}

bounded_section! {
    /// Zone map (`entry-signals::zones`). PROPOSED hypothesis values.
    ZoneSettings, "zones", {
        /// Share of the hottest band's heat at which a band is a zone.
        min_strength: f64 = 0.5 => 0.01..=1.0,
        /// Bands farther than this from the price are not looked at.
        max_distance_bps: f64 = 200.0 => 1.0..=10_000.0,
        /// How long one map stays usable.
        valid_for_us: u64 = 30_000_000 => 100_000..=86_400_000_000,
        /// How long a band remembers what traded, what was liquidated and
        /// the times it held, rolling on exchange time: one day at most.
        memory_us: u64 = 86_400_000_000 => 600_000_000..=86_400_000_000,
        /// Aggressor notional a band must absorb in one visit for the
        /// visit to count as a hold.
        min_hold_quote: f64 = 50_000.0 => 0.0..=1_000_000_000_000.0,
        /// On: a band's heat is weighed by the share of the hits it
        /// replaced on its tested visits (`direction-host::pressure`)
        /// instead of the share of its visits that held. Off by default
        /// until the touch report validates it.
        refill_strength: bool = false => false..=true,
        /// On: a side is refused while the price pushes that way into a
        /// band that puts back all it loses (refill ratio at least one,
        /// `direction-host::brake`). Off by default.
        absorb_brake: bool = false => false..=true
    }
}

bounded_section! {
    /// Rejection memory brake (`direction-host::rejection`). PROPOSED
    /// values, read from one night of shadow data (2026-12-13/14).
    RejectionSettings, "rejection", {
        /// On: no side into a zone that just swallowed a large push the
        /// same way.
        brake: bool = false => false..=true,
        /// Push rate, quote per second, at or above which a push counts
        /// (about five times that night's median of 15 000).
        min_push_rate: f64 = 75_000.0 => 1_000.0..=100_000_000.0,
        /// Refill ratio at or above which the zone held.
        min_refill: f64 = 1.0 => 0.0..=100.0,
        /// How long a rejection is remembered.
        memory_us: u64 = 180_000_000 => 10_000_000..=3_600_000_000,
        /// How far past the band, in bps, the price may sit and still be
        /// blocked.
        tolerance_bps: f64 = 3.0 => 0.0..=100.0
    }
}

bounded_section! {
    /// Range location brake (`direction-host::location`). PROPOSED values,
    /// set from one night of shadow data (2026-12-13/14) before any run
    /// measured them.
    LocationSettings, "location", {
        /// On: no long in the top edge of the recent range and no short in
        /// its bottom edge, unless the move breaks out.
        brake: bool = false => false..=true,
        /// Window the range is read from.
        window_us: u64 = 1_800_000_000 => 300_000_000..=14_400_000_000,
        /// Share of the range that counts as an edge.
        edge_share: f64 = 0.2 => 0.05..=0.5,
        /// Ranges narrower than this many usual moves of the window are
        /// not read.
        min_range_sigmas: f64 = 1.0 => 0.0..=20.0,
        /// A side is refused once the window ran this many usual moves its
        /// way.
        max_run_sigmas: f64 = 1.5 => 0.25..=20.0,
        /// Window of one-minute closes the usual move is read from.
        baseline_us: u64 = 14_400_000_000 => 1_800_000_000..=86_400_000_000,
        /// Volume ratio at or above which, with the band ahead pulled,
        /// the move counts as a breakout.
        breakout_volume: f64 = 1.5 => 1.0..=10.0
    }
}

bounded_section! {
    /// Exhaustion brake (`direction-host::exhaustion`). PROPOSED values,
    /// set before any run measured them.
    ExhaustionSettings, "exhaustion", {
        /// On: a side is refused while the move it follows is stretched,
        /// driven by forced flow and has no holding zone ahead.
        brake: bool = false => false..=true,
        /// Return of the last `ladder.risk_slow_us` over the standard
        /// deviation of such returns in the baseline window.
        min_stretch: f64 = 4.0 => 1.0..=100.0,
        /// Window the usual size of a move is read from.
        baseline_us: u64 = 1_800_000_000 => 300_000_000..=86_400_000_000,
        /// Share of the liquidated notional on the side of the move.
        min_forced_share: f64 = 0.5 => 0.0..=1.0
    }
}

bounded_section! {
    /// Spot-perpetual basis vote (`direction-host::basis`). PROPOSED.
    BasisSettings, "basis", {
        /// Time constant of the basis's own running level. Zero: the
        /// piece reads the raw basis. Above zero: it reads the basis minus
        /// that level, and abstains until one constant has been observed.
        baseline_us: u64 = 0 => 0..=86_400_000_000
    }
}

bounded_section! {
    /// Direction scoreboard (`entry-signals::scoreboard`): the horizons a
    /// decision is scored at and the period of the clock control.
    ScoreboardSettings, "scoreboard", {
        short_horizon_us: u64 = 300_000_000 => 1_000_000..=86_400_000_000,
        mid_horizon_us: u64 = 600_000_000 => 1_000_000..=86_400_000_000,
        long_horizon_us: u64 = 1_200_000_000 => 1_000_000..=86_400_000_000,
        /// The control alternates side every period.
        control_period_us: u64 = 60_000_000 => 1_000_000..=3_600_000_000
    }
}

impl ScoreboardSettings {
    /// The scoring horizons, shortest first as configured.
    pub const fn horizons_us(&self) -> [u64; 3] {
        [
            self.short_horizon_us,
            self.mid_horizon_us,
            self.long_horizon_us,
        ]
    }
}

bounded_section! {
    /// State of the move (`entry-signals::move_state`): a live label that
    /// is only measured unless `veto` is on. PROPOSED hypothesis values.
    MoveStateSettings, "move_state", {
        /// Mean strength of the short readings with the move at which it
        /// continues.
        continue_min: f64 = 0.2 => 0.0..=1.0,
        /// Mean strength against the move at which it deteriorates.
        deteriorate_min: f64 = 0.2 => 0.0..=1.0,
        /// Mean strength against the move at which, with the flow turned,
        /// it reverts.
        revert_min: f64 = 0.4 => 0.0..=1.0,
        /// Whether a reverting move refuses the side. Off: measured only.
        veto: bool = false => false..=true
    }
}

bounded_section! {
    /// Volume filter (`direction-host::volume`): traded volume of the
    /// thesis window against the running level of the day. It refuses a
    /// side and never names one. PROPOSED hypothesis values.
    VolumeSettings, "volume", {
        /// How far back the running level looks: one day at most.
        level_window_us: u64 = 86_400_000_000 => 3_600_000_000..=86_400_000_000,
        /// History the level needs before a ratio is stated.
        min_level_us: u64 = 1_200_000_000 => 60_000_000..=86_400_000_000,
        /// Smallest ratio of the thesis window to the level at which a
        /// side is named; zero switches the filter off.
        min_ratio: f64 = 0.5 => 0.0..=10.0
    }
}

bounded_section! {
    /// Stop and target from structure (`entry-flow::structure`).
    /// PROPOSED hypothesis values.
    StructureSettings, "structure", {
        /// Distance the stop is placed beyond the supporting zone.
        zone_buffer_bps: f64 = 5.0 => 0.0..=100.0,
        /// Least `(target - cost) / (stop + cost)` at which a simulated
        /// position is opened. Every candidate is recorded and followed
        /// whatever its ratio; a ratio `r` needs a hit rate of
        /// `1 / (1 + r)` not to lose, 40 per cent at the default.
        min_reward_risk_to_open: f64 = 1.5 => 1.0..=10.0,
        /// On: the zone ahead is no wall while the push toward it pulls
        /// its orders or has already traded more than it holds
        /// (`entry-flow::walls`).
        pass_spent_walls: bool = false => false..=true,
        /// Pushed quote over the resting depth of the band from which the
        /// push counts as stronger than the wall.
        pass_energy: f64 = 1.0 => 0.1..=100.0,
        /// Seconds the push would need, at its rate, to trade the band's
        /// depth, at or under which a wall ahead of a move that goes on
        /// counts as easy to pass.
        pass_seconds: f64 = 10.0 => 0.0..=600.0
    }
}

bounded_section! {
    /// The resting entry measured next to the taker entry
    /// (`entry-flow::passive`). PROPOSED hypothesis values.
    PassiveSettings, "passive", {
        /// Time a resting entry waits to be traded through.
        timeout_us: u64 = 30_000_000 => 1_000_000..=600_000_000,
        /// One price tick of the instrument, in quote units.
        tick_quote: f64 = 0.1 => 0.000_000_01..=1_000.0
    }
}

bounded_section! {
    /// The resolved candidates the chain may count (`entry-flow::history`).
    HistorySettings, "history", {
        /// Only outcomes that ended within this stretch of exchange time
        /// are counted: what happened today, never older.
        memory_us: u64 = 86_400_000_000 => 600_000_000..=86_400_000_000,
        /// On: the outcomes of the day set the expected utility Entry Risk
        /// gates on (`NetUtility`). Off: they are still followed and
        /// recorded, but no candidate is refused by them.
        gate: bool = true => false..=true
    }
}

settings_group! {
    /// Settings of the direction layer.
    DirectionSettings {
        ladder: LadderSettings,
        fusion: FusionSettings,
        zones: ZoneSettings,
        basis: BasisSettings,
        exhaustion: ExhaustionSettings,
        location: LocationSettings,
        rejection: RejectionSettings,
        scoreboard: ScoreboardSettings,
        move_state: MoveStateSettings,
        volume: VolumeSettings,
        structure: StructureSettings,
        passive: PassiveSettings,
        history: HistorySettings,
        channel: ChannelSettings,
        wall: WallSettings,
        supervisor: SupervisorSettings,
        pullback: PullbackSettings,
        level_map: LevelMapSettings,
        conviction: ConvictionSettings,
        exposure: ExposureSettings,
        context_scale: ContextScaleSettings,
        host: DirectionHostSettings,
    }
}
