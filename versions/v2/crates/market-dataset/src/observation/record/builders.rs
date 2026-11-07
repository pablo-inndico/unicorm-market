//! Existing stateless constructors, mechanically retained beside the new context builder.
use super::*;
impl ObservationRecord {
    #[must_use]
    pub fn with_metrics(
        observation: TypedObservation,
        metrics: impl Into<Box<[v2_market_observation::MetricSnapshot]>>,
    ) -> Self {
        Self {
            observation,
            metrics: metrics.into(),
            reference: None,
            open_interest: None,
            liquidation: None,
            global_account_change: None,
        }
    }

    #[must_use]
    pub fn with_reference(
        observation: TypedObservation,
        reference: ReferenceRecordContext,
    ) -> Self {
        Self {
            observation,
            metrics: Box::new([]),
            reference: Some(Box::new(reference)),
            open_interest: None,
            liquidation: None,
            global_account_change: None,
        }
    }

    #[must_use]
    pub fn with_metrics_and_reference(
        observation: TypedObservation,
        metrics: impl Into<Box<[v2_market_observation::MetricSnapshot]>>,
        reference: Option<ReferenceRecordContext>,
    ) -> Self {
        Self {
            observation,
            metrics: metrics.into(),
            reference: reference.map(Box::new),
            open_interest: None,
            liquidation: None,
            global_account_change: None,
        }
    }

    #[must_use]
    pub fn with_open_interest(
        observation: TypedObservation,
        metrics: impl Into<Box<[v2_market_observation::MetricSnapshot]>>,
        context: OpenInterestRecordContext,
    ) -> Self {
        Self {
            observation,
            metrics: metrics.into(),
            reference: None,
            open_interest: Some(Box::new(context)),
            liquidation: None,
            global_account_change: None,
        }
    }
    /// Attach one F1-derived metric and its original application-order context.
    pub fn with_global_account(
        observation: TypedObservation,
        metric: v2_market_observation::MetricSnapshot,
        context: super::super::GlobalAccountRecordContext,
    ) -> Self {
        let mut row = Self::with_metrics(observation, Box::new([metric]) as Box<[_]>);
        row.global_account_change = Some(Box::new(context));
        row
    }
    /// Attach optional source-owned liquidation evidence; values remain subject to replay.
    pub fn with_liquidation(
        observation: TypedObservation,
        context: super::super::LiquidationRecordContext,
    ) -> Self {
        let mut row = Self::from(observation);
        row.liquidation = Some(Box::new(context));
        row
    }
}
