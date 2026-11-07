#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RpiDepthLossCause {
    InvalidSnapshot,
    DuplicateOrdinal,
    ApplyOrdinalGap,
    SequenceGap,
    GridChanged,
    InvalidLevel,
    AdmissionItemLimit,
    AdmissionByteLimit,
    IngressDisconnected,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RpiDepthLossLineage {
    pub cause: RpiDepthLossCause,
    pub expected_previous_u: Option<u64>,
    pub observed_pu: Option<u64>,
    pub observed_first_u: Option<u64>,
    pub observed_final_u: Option<u64>,
    pub snapshot_update_id: Option<u64>,
    pub source_generation: u64,
    pub apply_ordinal: u64,
    pub transport_receive_time_us: u64,
    pub admission_time_us: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RpiDepthApplyOutcome {
    AppliedSnapshot,
    AppliedDelta,
    StaleGeneration,
    Rejected(RpiDepthLossLineage),
}

impl RpiDepthLossLineage {
    pub(crate) const fn snapshot(
        cause: RpiDepthLossCause,
        source_generation: u64,
        snapshot_update_id: u64,
        apply_ordinal: u64,
        transport_receive_time_us: u64,
        admission_time_us: u64,
    ) -> Self {
        Self {
            cause,
            expected_previous_u: None,
            observed_pu: None,
            observed_first_u: None,
            observed_final_u: None,
            snapshot_update_id: Some(snapshot_update_id),
            source_generation,
            apply_ordinal,
            transport_receive_time_us,
            admission_time_us,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) const fn delta(
        cause: RpiDepthLossCause,
        expected_previous_u: u64,
        snapshot_update_id: u64,
        source_generation: u64,
        apply_ordinal: u64,
        observed_pu: u64,
        observed_first_u: u64,
        observed_final_u: u64,
        transport_receive_time_us: u64,
        admission_time_us: u64,
    ) -> Self {
        Self {
            cause,
            expected_previous_u: Some(expected_previous_u),
            observed_pu: Some(observed_pu),
            observed_first_u: Some(observed_first_u),
            observed_final_u: Some(observed_final_u),
            snapshot_update_id: Some(snapshot_update_id),
            source_generation,
            apply_ordinal,
            transport_receive_time_us,
            admission_time_us,
        }
    }
}
