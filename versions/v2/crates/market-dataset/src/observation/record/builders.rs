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
            input_context: None,
            metrics: metrics.into(),
            reference: None,
            open_interest: None,
            liquidation: None,
            global_account_change: None,
            top_account_change: None,
            top_position_change: None,
        }
    }

    #[must_use]
    pub fn with_reference(
        observation: TypedObservation,
        reference: ReferenceRecordContext,
    ) -> Self {
        Self {
            observation,
            input_context: None,
            metrics: Box::new([]),
            reference: Some(Box::new(reference)),
            open_interest: None,
            liquidation: None,
            global_account_change: None,
            top_account_change: None,
            top_position_change: None,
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
            input_context: None,
            metrics: metrics.into(),
            reference: reference.map(Box::new),
            open_interest: None,
            liquidation: None,
            global_account_change: None,
            top_account_change: None,
            top_position_change: None,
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
            input_context: None,
            metrics: metrics.into(),
            reference: None,
            open_interest: Some(Box::new(context)),
            liquidation: None,
            global_account_change: None,
            top_account_change: None,
            top_position_change: None,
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
    /// Attach one F2-derived metric and its original causal application context.
    pub fn with_top_account(
        observation: TypedObservation,
        metric: v2_market_observation::MetricSnapshot,
        context: super::super::TopTraderAccountRecordContext,
    ) -> Self {
        let mut row = Self::with_metrics(observation, Box::new([metric]) as Box<[_]>);
        row.top_account_change = Some(Box::new(context));
        row
    }
    /// Attach one F3-derived metric and its original causal application context.
    pub fn with_top_position(
        observation: TypedObservation,
        metric: v2_market_observation::MetricSnapshot,
        context: super::super::TopTraderPositionRecordContext,
    ) -> Self {
        let mut row = Self::with_metrics(observation, Box::new([metric]) as Box<[_]>);
        row.top_position_change = Some(Box::new(context));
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

impl ObservationRecord {
    /// Attach portable metadata; encoding/replay still validates its exact role.
    #[must_use]
    pub fn with_input_context(mut self, input: super::super::RecordedInputContext) -> Self {
        self.input_context = Some(Box::new(input));
        self
    }
}
