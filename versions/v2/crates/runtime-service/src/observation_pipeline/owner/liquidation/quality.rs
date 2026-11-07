//! Map volatile source metadata into the shared pure qualification boundary.
use super::LiquidationOwner;
use crate::observation_pipeline::ingress::LiquidationLossReadError;
use v2_market_dataset::{
    LiquidationQualityInputs, LiquidationQualityRead as Read, LiquidationRecordContext,
};
use v2_market_observation::{
    LimitationCode as L, LimitationSet, liquidation::qualify_liquidation_view,
};

pub(super) fn refresh(owner: &mut LiquidationOwner, now_us: u64, pre_input_assessed_at_us: u64) {
    let Some(reducer) = owner.reducer.as_mut() else {
        return;
    };
    let loss = owner.losses.as_ref().map(|value| value.snapshot());
    if let Some(Ok(loss)) = loss {
        let announced = loss.generation.max(loss.opaque_generation);
        if announced > owner.generation {
            reducer.reset();
            owner.generation = announced;
            owner.missing_at_us = 0;
            owner.invalid_at_us = 0;
        }
    }
    let before = reducer.view();
    let now = now_us.max(before.assessed_at_us);
    reducer.advance(now);
    let mut flags = LimitationSet::default();
    match loss {
        None | Some(Err(LiquidationLossReadError::Poisoned)) => flags.insert(L::SourceUnavailable),
        Some(Err(LiquidationLossReadError::Contended)) => flags.insert(L::SourceSaturated),
        Some(Ok(loss)) => {
            if loss.opaque_generation != 0 && loss.opaque_generation == owner.generation {
                flags.insert(L::AdmissionLoss);
                flags.insert(L::SourceSaturated);
            }
            if loss.generation == owner.generation && loss.receive_time_us != 0 {
                if loss.receive_time_us > now {
                    flags.insert(L::InvalidProviderValue);
                } else if now - loss.receive_time_us < before.window_us {
                    if let Some(source) = before.source {
                        reducer.record_loss(source, loss.receive_time_us);
                    } else {
                        flags.insert(L::AdmissionLoss);
                    }
                }
            }
        }
    }
    for (affected, code) in [
        (&mut owner.missing_at_us, L::UnsupportedRoute),
        (&mut owner.invalid_at_us, L::InvalidProviderValue),
    ] {
        if *affected != 0 {
            if now.saturating_sub(*affected) < before.window_us {
                flags.insert(code);
            } else {
                *affected = 0;
            }
        }
    }
    let result = qualify_liquidation_view(reducer.view(), &owner.settings, flags);
    owner.latest = Some(result);
    let (read, loss_generation, loss_receive_time_us, opaque_generation) = match loss {
        Some(Ok(value)) => (
            Read::Healthy,
            value.generation,
            value.receive_time_us,
            value.opaque_generation,
        ),
        Some(Err(LiquidationLossReadError::Contended)) => (Read::Contended, 0, 0, 0),
        Some(Err(LiquidationLossReadError::Poisoned)) => (Read::Poisoned, 0, 0, 0),
        None => (Read::Absent, 0, 0, 0),
    };
    owner.emission.observe(LiquidationRecordContext {
        ordinal: 0,
        pre_input_assessed_at_us,
        refresh_at_us: now_us,
        owner_generation: owner.generation,
        quality: LiquidationQualityInputs {
            read,
            loss_generation,
            loss_receive_time_us,
            opaque_generation,
            missing_input_at_us: owner.missing_at_us,
            invalid_input_at_us: owner.invalid_at_us,
        },
        result,
    });
}
