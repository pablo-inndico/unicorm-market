//! Settings of the pieces that wrap what V2 already measures.
//! Each threshold is in the unit of its piece's measurement.

piece_section! {
    /// Order-flow imbalance (`entry-signals::pieces::ofi`): z-score units.
    OfiPieceSettings, "piece_ofi", ceiling 100.0, {
        threshold = 2.5, saturation = 5.0, valid_for_us = 5_000_000
    }
}

piece_settings! {
    ofi: OfiPieceSettings,
}
