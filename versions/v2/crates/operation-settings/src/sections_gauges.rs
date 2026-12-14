//! Settings of the pieces that are new in V2. None of these values is
//! calibrated or validated.

piece_section! {
    /// Cumulative volume delta (`pieces::cvd`): ratio.
    CvdPieceSettings, "piece_cvd", ceiling 1.0, {
        threshold = 0.1, saturation = 0.5, valid_for_us = 10_000_000,
        /// Completed one-minute buckets summed.
        minutes: usize = 3 => 1..=5
    }
}
