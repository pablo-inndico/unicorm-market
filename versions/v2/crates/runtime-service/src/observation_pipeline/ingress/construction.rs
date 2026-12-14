use super::*;

impl ObservationIngress {
    pub(crate) fn bounded_linked(
        settings: SharedSettingsSnapshot,
        base_status: Option<RecorderCaptureLink>,
        capture_authority: CaptureBindingAuthority,
    ) -> (Self, ObservationReceiver) {
        let wake = Arc::new(wake::OwnerWake::default());
        let policy = &settings.candidate().observation_policy;
        let mut senders = Vec::with_capacity(ObservationFamily::ALL.len());
        let mut receivers = Vec::with_capacity(ObservationFamily::ALL.len());
        for family in ObservationFamily::ALL {
            let capacity = family_capacity(family, policy);
            let buffer = if buffered_family(family, &settings) {
                capacity
            } else {
                0
            };
            let (sender, receiver) = sync_channel(buffer);
            let observer = (family == ObservationFamily::ForcedLiquidation
                && policy.forced_liquidation_bridge)
                .then(|| Arc::new(LiquidationLossTracker::new(settings.clone())));
            let telemetry = Arc::new(FamilyTelemetry::new(
                capacity,
                policy.loss_lineage_capacity,
                observer,
            ));
            senders.push(FamilySender {
                family,
                sender: wake::WakeSender::new(sender, wake.clone()),
                telemetry: Arc::clone(&telemetry),
            });
            receivers.push(FamilyReceiver {
                receiver,
                telemetry,
            });
        }
        (
            Self {
                point_currency: Arc::new(point_currency::PointCurrency::new(settings.clone())),
                trade_currency: Arc::new(trade_currency::TradeCurrency::default()),
                partitions: payload::IngressPayload::new(senders),
                settings,
                base_status,
                capture_authority,
                gate: PublicationGate::with_wake(&wake),
            },
            ObservationReceiver {
                trade_family: trade_family::TradeFamilyProgress::default(),
                partitions: receivers.into_boxed_slice(),
                next_partition: 0,
                wake,
            },
        )
    }
}

#[cfg(test)]
#[path = "capture_control_spec.rs"]
mod capture_control_spec;
