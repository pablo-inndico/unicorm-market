use super::{LiquidationReplay, LiquidationReplayError, error};
use crate::observation::{
    LiquidationQualityInputs, LiquidationQualityRead as Read, LiquidationRecordContext,
};
use v2_market_observation::{LimitationCode as L, LimitationSet, liquidation::*};

#[cfg(test)]
mod spec {
    use super::super::{
        replay_liquidation_records,
        spec::{fixture, healthy, timer},
    };
    use v2_market_observation::{
        LimitationCode as L, LimitationSet, liquidation::qualify_liquidation_view,
    };
    #[test]
    fn external_invalid_notice_can_replace_time_on_clock_regression_but_cannot_clear_it() {
        let (s, mut rows) = fixture();
        let mut base = rows[1].liquidation.as_ref().unwrap().result;
        base.assessed_at_us += 10;
        let mut q = healthy();
        q.invalid_input_at_us = base.assessed_at_us;
        let bad = qualify_liquidation_view(
            base,
            &s,
            LimitationSet::from_codes([L::InvalidProviderValue]),
        );
        rows.push(timer(&rows[1], 3, base.assessed_at_us, q, bad));
        assert_eq!(replay_liquidation_records(&rows, &s).unwrap(), Some(bad));
        q.invalid_input_at_us -= 5;
        rows.push(timer(&rows[2], 4, q.invalid_input_at_us, q, bad));
        assert_eq!(replay_liquidation_records(&rows, &s).unwrap(), Some(bad));
        base.assessed_at_us += 1;
        rows.push(timer(&rows[3], 5, base.assessed_at_us, healthy(), base));
        assert!(
            replay_liquidation_records(&rows, &s).is_err(),
            "a replacement notice cannot erase the gap"
        );
    }
}

#[derive(Default)]
pub(super) struct TrackerHistory {
    generation: u64,
    receive_time_us: u64,
    opaque_generation: u64,
    poisoned: bool,
}
impl TrackerHistory {
    fn observe(
        &mut self,
        q: LiquidationQualityInputs,
        ordinal: u64,
    ) -> Result<(), LiquidationReplayError> {
        if q.read == Read::Poisoned {
            self.poisoned = true;
        }
        if q.read != Read::Healthy {
            return Ok(());
        }
        if self.poisoned
            || q.loss_generation < self.generation
            || (q.loss_generation == self.generation
                && q.loss_receive_time_us < self.receive_time_us)
            || q.opaque_generation < self.opaque_generation
        {
            return Err(error(
                ordinal,
                "quality.tracker",
                "healthy tracker contradicts retained loss/poison history",
            ));
        }
        self.generation = q.loss_generation;
        self.receive_time_us = q.loss_receive_time_us;
        self.opaque_generation = q.opaque_generation;
        Ok(())
    }
}

pub(super) fn refresh(
    owner: &mut LiquidationReplay,
    ctx: LiquidationRecordContext,
) -> Result<LiquidationWindowView, LiquidationReplayError> {
    let q = ctx.quality;
    owner.history.observe(q, ctx.ordinal)?;
    if q.read == Read::Healthy {
        let announced = q.loss_generation.max(q.opaque_generation);
        if announced > owner.generation {
            owner.reset(announced);
        }
    }
    let before = owner.reducer.view();
    let now = ctx.refresh_at_us.max(before.assessed_at_us);
    owner.reducer.advance(now);
    let mut flags = LimitationSet::default();
    match q.read {
        Read::Absent | Read::Poisoned => flags.insert(L::SourceUnavailable),
        Read::Contended => flags.insert(L::SourceSaturated),
        Read::Healthy => {
            if q.opaque_generation != 0 && q.opaque_generation == owner.generation {
                flags.insert(L::AdmissionLoss);
                flags.insert(L::SourceSaturated);
            }
            if q.loss_generation == owner.generation && q.loss_receive_time_us != 0 {
                if q.loss_receive_time_us > now {
                    flags.insert(L::InvalidProviderValue);
                } else if now - q.loss_receive_time_us < before.window_us {
                    if let Some(source) = before.source {
                        owner.reducer.record_loss(source, q.loss_receive_time_us);
                    } else {
                        flags.insert(L::AdmissionLoss);
                    }
                }
            }
        }
    }
    for (actual, recorded, code) in [
        (
            &mut owner.missing_at_us,
            q.missing_input_at_us,
            L::UnsupportedRoute,
        ),
        (
            &mut owner.invalid_at_us,
            q.invalid_input_at_us,
            L::InvalidProviderValue,
        ),
    ] {
        if *actual != 0 && now.saturating_sub(*actual) >= before.window_us {
            *actual = 0;
        }
        let replacement_notice =
            code == L::InvalidProviderValue && recorded != 0 && recorded == ctx.refresh_at_us;
        if recorded < *actual && !replacement_notice {
            return Err(error(
                ctx.ordinal,
                "quality.input",
                "computed input failure cleared before expiry/reset",
            ));
        }
        // External affected-time notices are quality facts, never market contributions.
        *actual = recorded;
        if recorded != 0 {
            flags.insert(code);
        }
    }
    Ok(qualify_liquidation_view(
        owner.reducer.view(),
        &owner.settings,
        flags,
    ))
}
