//! One measurement per decision instant: the pieces, the zone map and the
//! fusion run over one frozen input. A pure function; the record it returns
//! is immutable and is read by the direction scoreboard only.
use v2_entry_signals::pieces::ChannelAt;
use v2_entry_signals::{
    Abstention, Agreement, Direction, Evidence, FusedOutcome, HorizonRole, MoveReading, MoveState,
    NoTrade, ZoneMap, context_rung, evaluate, fuse, move_state, zone_map,
};
use v2_operation_settings::{DirectionMode, OperationSnapshot};
use v2_runtime_core::BookValidity;

use crate::DecisionInput;
use crate::live::{Picture, move_reading};

/// Why a measurement names no side.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NoCall {
    /// The book was not valid at the decision; nothing was evaluated.
    Book(BookValidity),
    /// The fusion found no side; the reason is its own.
    Fusion(NoTrade),
    /// The thesis window traded less than `volume.min_ratio` of the
    /// day's running level.
    VolumeTooLow,
    /// The short readings say the move is reverting and
    /// `move_state.veto` is on.
    MoveReverts,
    /// The fusion had no thesis or no context because every piece of
    /// that role is still filling its window: the host is warming up.
    WarmingUp(HorizonRole),
    /// The side pushes into a band that puts back all it loses and
    /// `zones.absorb_brake` is on (`direction-host::brake`).
    ZoneAbsorbs,
    /// The side follows a stretched move driven by forced flow with
    /// nothing holding ahead, and `exhaustion.brake` is on
    /// (`direction-host::exhaustion`).
    MoveSpent,
    /// A long at the top edge or a short at the bottom edge of the recent
    /// range, with no breakout, and `location.brake` is on
    /// (`direction-host::location`).
    ChasesEdge,
    /// A zone on the side's way just swallowed a large push that way, and
    /// `rejection.brake` is on (`direction-host::rejection`).
    ZoneRejected,
}

/// What the direction layer measured: a side with its strength, or none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Call {
    Side {
        direction: Direction,
        /// A fraction in `[0, 1]`.
        strength: f64,
    },
    NoTrade(NoCall),
}

impl Call {
    /// The call as one fixed word, for a monitor: the side, which role is
    /// still warming up, or why there is no side.
    #[must_use]
    pub const fn word(&self) -> &'static str {
        match self {
            Self::Side {
                direction: Direction::Up,
                ..
            } => "long",
            Self::Side {
                direction: Direction::Down,
                ..
            } => "short",
            Self::NoTrade(NoCall::WarmingUp(HorizonRole::Thesis)) => "warming_up_thesis",
            Self::NoTrade(NoCall::WarmingUp(_)) => "warming_up_context",
            Self::NoTrade(NoCall::Book(_)) => "book_invalid",
            Self::NoTrade(NoCall::MoveReverts) => "move_reverts",
            Self::NoTrade(NoCall::VolumeTooLow) => "volume_too_low",
            Self::NoTrade(NoCall::ZoneAbsorbs) => "zone_absorbs",
            Self::NoTrade(NoCall::MoveSpent) => "move_spent",
            Self::NoTrade(NoCall::ChasesEdge) => "chases_edge",
            Self::NoTrade(NoCall::ZoneRejected) => "zone_rejected",
            Self::NoTrade(NoCall::Fusion(_)) => "no_trade",
        }
    }
}

/// The immutable record of one decision instant. MEASUREMENT ONLY.
#[derive(Clone, Debug, PartialEq)]
pub struct Measurement {
    scope: Option<std::sync::Arc<str>>,
    pub(crate) call: Call,
    pub(crate) evidence: Vec<Evidence>,
    pub(crate) skipped: Vec<&'static str>,
    pub(crate) zones: Option<ZoneMap>,
    /// The local channel at the decision, when it is on and covered.
    pub(crate) channel: Option<ChannelAt>,
    pub(crate) agreement: Agreement,
    pub(crate) move_state: MoveState,
    pub(crate) picture: Picture,
    pub(crate) reference_price: Option<f64>,
    pub(crate) instant_us: u64,
    pub(crate) settings_fingerprint: u64,
    pub(crate) pressure: Option<crate::plain::PressureRow>,
}

impl Measurement {
    /// Persisted identity of the applied instrument and both Settings revisions.
    pub fn scope(&self) -> Option<&str> {
        self.scope.as_deref()
    }

    /// Attach the identity once at the post-accept boundary.
    pub fn bind_scope(&mut self, scope: std::sync::Arc<str>) {
        self.scope = Some(scope);
    }

    /// The pressure on the band the price was visiting.
    #[must_use]
    pub const fn pressure(&self) -> Option<crate::plain::PressureRow> {
        self.pressure
    }

    #[must_use]
    pub const fn call(&self) -> Call {
        self.call
    }
    /// The evidence of every piece that was evaluated, votes and
    /// abstentions alike.
    #[must_use]
    pub fn evidence(&self) -> &[Evidence] {
        &self.evidence
    }
    /// Pieces that could not be evaluated under the piece contract.
    #[must_use]
    pub fn skipped(&self) -> &[&'static str] {
        &self.skipped
    }
    /// Distances to the nearest ceiling and floor, when a map was built.
    #[must_use]
    pub const fn zones(&self) -> Option<ZoneMap> {
        self.zones
    }
    /// The local channel at the decision, when it is on and covered.
    #[must_use]
    pub const fn channel(&self) -> Option<ChannelAt> {
        self.channel
    }
    /// Midpoint at the decision, quote per base.
    #[must_use]
    pub const fn reference_price(&self) -> Option<f64> {
        self.reference_price
    }
    /// Exchange event time of the decision, in microseconds.
    #[must_use]
    pub const fn instant_us(&self) -> u64 {
        self.instant_us
    }
    #[must_use]
    pub const fn settings_fingerprint(&self) -> u64 {
        self.settings_fingerprint
    }
}

/// The measurement of `input` under `settings`; `None` unless
/// `direction.mode` is `measure`.
#[must_use]
pub fn measure(input: &DecisionInput, settings: &OperationSnapshot) -> Option<Measurement> {
    if settings.direction.host.mode != DirectionMode::Measure {
        return None;
    }
    // The context rungs are read over the windows the input was frozen
    // with (`direction-host::context_scale`).
    let scaled = settings.with_context_scale(input.context_scale());
    let settings = &scaled;
    let instant = input.instant();
    if input.book() != BookValidity::Valid {
        return Some(Measurement {
            scope: None,
            call: Call::NoTrade(NoCall::Book(input.book())),
            evidence: Vec::new(),
            skipped: Vec::new(),
            zones: None,
            channel: None,
            agreement: Agreement::default(),
            move_state: move_state(MoveReading::default(), settings),
            picture: Picture::default(),
            reference_price: None,
            instant_us: instant.exchange_time_us(),
            settings_fingerprint: instant.settings_fingerprint(),
            pressure: None,
        });
    }
    let built = crate::pieces::build(input, settings);
    let (mut evidence, mut skipped) = (Vec::new(), Vec::new());
    for (name, piece) in built {
        match piece.ok().and_then(|piece| evaluate(&piece, instant).ok()) {
            Some(read) => evidence.push(read),
            None => skipped.push(name),
        }
    }
    let zones = input
        .midpoint()
        .and_then(|mid| zone_map(input.bands(), mid, instant.exchange_time_us(), settings).ok());
    let fused = fuse(&evidence, instant, settings);
    let agreement = fused.reading();
    let reading = move_reading(&evidence, &agreement, instant.exchange_time_us());
    let call = match fused.outcome() {
        FusedOutcome::Trade {
            direction,
            strength,
        } => Call::Side {
            direction,
            strength: strength.fraction(),
        },
        FusedOutcome::NoTrade(reason) => Call::NoTrade(no_call(reason, &evidence, settings)),
    };
    let state = move_state(reading, settings);
    Some(Measurement {
        scope: None,
        call: crate::rejection::rejected(
            crate::location::chased(
                crate::exhaustion::spent(
                    crate::brake::absorbed(
                        crate::volume::quiet(
                            crate::live::vetoed(call, &state, settings),
                            input.volume_ratio,
                            settings,
                        ),
                        input.pressure,
                        settings,
                    ),
                    crate::exhaustion::Spent {
                        stretch: input.stretch,
                        forced: Picture::of(input).liquidation_imbalance,
                    },
                    zones.as_ref(),
                    input.pressure,
                    settings,
                ),
                input.place,
                input.volume_ratio,
                input.pressure,
                settings,
            ),
            input.rejected,
            settings,
        ),
        evidence,
        skipped,
        zones,
        channel: input.readings().channel.ready().copied(),
        agreement,
        move_state: state,
        picture: Picture::of(input).with_levels(input, settings),
        reference_price: input.midpoint(),
        instant_us: instant.exchange_time_us(),
        settings_fingerprint: instant.settings_fingerprint(),
        pressure: input.pressure,
    })
}

/// The host's reason for a fusion that found no side: the warm-up, while
/// no thesis piece has covered the thesis window or fewer context rungs
/// than the fusion asks for have a piece past its warm-up.
fn no_call(reason: NoTrade, evidence: &[Evidence], settings: &OperationSnapshot) -> NoCall {
    let ladder = &settings.direction.ladder;
    let ready = |read: &&Evidence| read.abstention() != Some(Abstention::WarmingUp);
    let of = |role: HorizonRole| evidence.iter().filter(move |read| read.role() == role);
    let warming = match reason {
        NoTrade::NoThesis => {
            let covered = |read: &&Evidence| read.window_us() >= ladder.thesis_us;
            let any = of(HorizonRole::Thesis)
                .filter(covered)
                .any(|read| ready(&read));
            (!any).then_some(HorizonRole::Thesis)
        }
        NoTrade::NoContext => {
            let mut rungs = [false; 3];
            for read in of(HorizonRole::Context).filter(ready) {
                if let Some(rung) = context_rung(read.window_us(), ladder) {
                    rungs[rung] = true;
                }
            }
            let covered = rungs.into_iter().filter(|rung| *rung).count();
            (covered < settings.direction.fusion.min_context_rungs).then_some(HorizonRole::Context)
        }
        _ => None,
    };
    warming.map_or(NoCall::Fusion(reason), NoCall::WarmingUp)
}
