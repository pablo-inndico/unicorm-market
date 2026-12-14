//! Real clocks stay truthful; scheduled identities only describe intended slots.
use super::*;
pub const LIVE_STUDY_RESOURCES: v2_runtime_core::EvidenceResourcePolicy =
    v2_runtime_core::EvidenceResourcePolicy::ActiveWindowV1;
pub const LIVE_STUDY_VERSION: &str = "adaptive-live-clock-study-v1";
pub const LIVE_TEST_SLOTS_PER_BLOCK: usize = 214;
const HOUR: u64 = 3_600_000_000;
impl FrozenStudyProtocol {
    /// One fixed112h attempt, with overlapping earlier training and a finite seal gap.
    pub fn live_clock(
        settings: SharedSettingsSnapshot,
        start: UnixMicros,
        available_bytes: usize,
    ) -> Result<Arc<Self>, InputReason> {
        let s = settings.candidate();
        let cadence = settings.operation_profile().policy.decision_cadence_us;
        if s.operation_horizon_us != 600_000_000
            || cadence != 5_000_000
            || settings.pair().as_str() != "BTCUSDT"
            || !s.adaptive_model.enabled
            || !s.book_analysis.enabled
            || s.dataset_policy.enabled
            || s.observation_policy.companion_recording_enabled
            || s.adaptive_model.update_interval_us != 1_800_000_000
            || s.adaptive_model.retention_us != 7_200_000_000
            || s.adaptive_model.minimum_pairs != 10
        {
            return Err(InputReason::WrongScope);
        }
        let at = |offset| start.checked_add(offset).ok_or(InputReason::OutOfRange);
        let fit = EvaluationWindow {
            start_us: start,
            end_us: at(2 * HOUR)?,
        };
        let calibration = EvaluationWindow {
            start_us: fit.end_us,
            end_us: at(4 * HOUR - 60_000_000)?,
        };
        let blocks = [0, 1, 2].map(|i| {
            Ok(EvaluationWindow {
                start_us: at((4 + 36 * i) * HOUR)?,
                end_us: at((4 + 36 * (i + 1)) * HOUR)?,
            })
        });
        let [a, b, c] = blocks;
        let blocks = [a?, b?, c?];
        let stride = s
            .operation_horizon_us
            .checked_add(cadence)
            .ok_or(InputReason::OutOfRange)?;
        Ok(Arc::new(Self {
            timeline: ForwardEvaluationPlan {
                schema_version: 1,
                settings,
                fit,
                calibration,
                test: EvaluationWindow {
                    start_us: blocks[0].start_us,
                    end_us: blocks[2].end_us,
                },
                max_rows: MAX_EVALUATION_ROWS,
                available_bytes: available_bytes.min(MAX_EVALUATION_BYTES),
            },
            blocks,
            stride_us: stride,
            version: LIVE_STUDY_VERSION,
        }))
    }
}
/// One intended origin plus actual capture/deadline; actual times are never rounded.
#[derive(Clone, Copy, Debug)]
pub struct ScheduledOrigin {
    pub number: usize,
    pub scheduled_us: UnixMicros,
    pub actual_us: UnixMicros,
    pub deadline_us: UnixMicros,
    pub phase: EvaluationPhase,
    pub block: Option<usize>,
    pub slot_in_block: usize,
}
#[derive(Clone, Copy)]
struct Slot {
    at: UnixMicros,
    phase: EvaluationPhase,
    block: Option<usize>,
    index: usize,
}
/// Bounded scheduler shared by the native consumer; contains no sleeps or clocks.
pub struct LiveSchedule {
    protocol: Arc<FrozenStudyProtocol>,
    slots: Vec<Slot>,
    cursor: usize,
    clock: Option<UnixMicros>,
    missed: usize,
    last_test_deadline: Option<UnixMicros>,
}
impl LiveSchedule {
    pub fn new(protocol: Arc<FrozenStudyProtocol>) -> Result<Self, InputReason> {
        if !matches!(
            protocol.policy_version(),
            LIVE_STUDY_VERSION | SAMPLED_LIVE_STUDY_VERSION | CALENDAR_LIVE_STUDY_VERSION
        ) {
            return Err(InputReason::WrongDefinition);
        }
        let cadence = protocol
            .settings()
            .operation_profile()
            .policy
            .decision_cadence_us;
        let mut slots = Vec::new();
        slots
            .try_reserve_exact(MAX_EVALUATION_ROWS)
            .map_err(|_| InputReason::Capacity)?;
        for (phase, window) in [
            (EvaluationPhase::Fit, protocol.timeline().fit),
            (
                EvaluationPhase::Calibration,
                protocol.timeline().calibration,
            ),
        ] {
            let mut at = window.start_us;
            let mut index = 0;
            while at < window.end_us {
                if slots.len() == MAX_EVALUATION_ROWS {
                    return Err(InputReason::Capacity);
                }
                slots.push(Slot {
                    at,
                    phase,
                    block: None,
                    index,
                });
                at = at.checked_add(cadence).ok_or(InputReason::OutOfRange)?;
                index += 1;
            }
        }
        for (block, window) in protocol.test_blocks().iter().enumerate() {
            for index in 0..LIVE_TEST_SLOTS_PER_BLOCK {
                let at = window
                    .start_us
                    .checked_add(index as u64 * protocol.origin_stride_us())
                    .ok_or(InputReason::OutOfRange)?;
                if slots.len() == MAX_EVALUATION_ROWS {
                    return Err(InputReason::Capacity);
                }
                slots.push(Slot {
                    at,
                    phase: EvaluationPhase::Test,
                    block: Some(block),
                    index,
                });
            }
        }
        Ok(Self {
            protocol,
            slots,
            cursor: 0,
            clock: None,
            missed: 0,
            last_test_deadline: None,
        })
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        self.protocol.settings()
    }
    pub fn missed(&self) -> usize {
        self.missed
    }
    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn len(&self) -> usize {
        self.slots.len()
    }
    pub fn planned(&self, number: usize) -> Option<(UnixMicros, EvaluationPhase, Option<usize>)> {
        self.slots.get(number).map(|s| (s.at, s.phase, s.block))
    }
    /// Cancellation records future intent, never future observations or labels.
    pub fn cancel_remaining(&mut self) {
        self.cursor = self.slots.len();
    }
    pub fn finished(&self) -> bool {
        self.cursor == self.slots.len()
    }
    pub fn requested_bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.slots.capacity() * std::mem::size_of::<Slot>()
    }
    /// Expire missed intent without consuming an operationally unavailable current slot.
    pub fn expire_only(&mut self, now: UnixMicros) -> Result<(), InputReason> {
        if self.clock.is_some_and(|t| now < t) {
            return Err(InputReason::OutOfOrder);
        }
        self.clock = Some(now);
        let late = self
            .settings()
            .operation_profile()
            .policy
            .decision_cadence_us
            / 10;
        while let Some(slot) = self.slots.get(self.cursor) {
            if now <= slot.at.saturating_add(late) {
                break;
            }
            self.cursor += 1;
            self.missed += 1;
        }
        Ok(())
    }
    /// Advance once. Late slots are counted, never repaired using later observations.
    pub fn poll(&mut self, now: UnixMicros) -> Result<Option<ScheduledOrigin>, InputReason> {
        self.expire_only(now)?;
        let Some(slot) = self.slots.get(self.cursor).copied() else {
            return Ok(None);
        };
        if now < slot.at {
            return Ok(None);
        }
        let number = self.cursor;
        self.cursor += 1;
        let deadline = now
            .checked_add(self.settings().candidate().operation_horizon_us)
            .ok_or(InputReason::OutOfRange)?;
        if slot.block.is_some() {
            if self.last_test_deadline.is_some_and(|t| now <= t) {
                self.missed += 1;
                return Ok(None);
            }
            self.last_test_deadline = Some(deadline);
        }
        Ok(Some(ScheduledOrigin {
            number,
            scheduled_us: slot.at,
            actual_us: now,
            deadline_us: deadline,
            phase: slot.phase,
            block: slot.block,
            slot_in_block: slot.index,
        }))
    }
}
