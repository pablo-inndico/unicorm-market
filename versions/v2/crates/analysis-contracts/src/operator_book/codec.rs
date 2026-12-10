use super::*;
pub(crate) fn valid(v: &BookView) -> bool {
    v.provenance.as_ref().is_none_or(|p| {
        p.midpoint.is_finite()
            && p.midpoint > 0.
            && p.recovery_anchor_midpoint.is_finite()
            && p.recovery_anchor_midpoint > 0.
            && p.event_at_us <= p.calculated_at_us
            && p.received_at_us <= p.published_at_us
            && p.published_at_us <= p.calculated_at_us
            && p.calculated_at_us <= v.assessed_at_us
    }) && v.schema_version == 1
        && v.bands.len() <= 8
        && v.anchors.len() <= 16
        && v.reason.len() <= 512
        && v.route.len() <= 256
        && v.pair.len() <= 64
        && [Some(&v.staged), v.applied.as_ref()]
            .into_iter()
            .flatten()
            .all(|p| {
                p.band_edges_bps.len() <= 8
                    && p.band_edges_bps.iter().all(|x| x.is_finite())
                    && [
                        p.concentration_min_share,
                        p.depletion_trigger_fraction,
                        p.recovery_fraction,
                    ]
                    .into_iter()
                    .all(f64::is_finite)
            })
        && v.bands.iter().all(|b| {
            [
                Some(b.lower_bps),
                Some(b.upper_bps),
                b.bid_quote,
                b.ask_quote,
                b.bid_cumulative_quote,
                b.ask_cumulative_quote,
                b.imbalance,
                b.bid_top_price,
                b.ask_top_price,
                b.bid_top_share,
                b.ask_top_share,
                b.bid_gap_bps,
                b.ask_gap_bps,
                b.bid_recovery,
                b.ask_recovery,
                b.bid_addition_quote,
                b.ask_addition_quote,
                b.bid_reduction_quote,
                b.ask_reduction_quote,
            ]
            .into_iter()
            .flatten()
            .all(f64::is_finite)
        })
        && v.bands.iter().all(|b| {
            b.imbalance.is_none_or(|x| (-1.0..=1.0).contains(&x))
                && [b.bid_top_share, b.ask_top_share]
                    .into_iter()
                    .flatten()
                    .all(|x| (0.0..=1.0).contains(&x))
        })
        && v.anchors.iter().all(|a| {
            a.price.is_finite()
                && a.occupancy
                    .is_none_or(|x| x.is_finite() && (0.0..=1.0).contains(&x))
                && a.coverage_bps <= 10000
        })
}
pub fn encode_book_view(v: &BookView) -> Result<String, String> {
    use crate::analysis_channel::*;
    encode_analysis(&AnalysisEnvelope {
        schema_version: 1,
        measurement_schema_version: v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        assessed_at_us: v.assessed_at_us,
        settings_revision: v.applied_revision,
        settings_fingerprint: v.applied_fingerprint,
        sections: AnalysisSections {
            book: Some(v.clone()),
            ..Default::default()
        },
    })
}
pub fn decode_book_view(s: &str) -> Result<BookView, String> {
    crate::analysis_channel::decode_analysis(s)?
        .sections
        .book
        .ok_or("book section unavailable".into())
}
pub fn encode_book_edit(edit: BookEdit) -> Result<String, String> {
    Ok(format!(
        "ANALYSIS_EDIT|{}",
        serde_json::to_string(&crate::analysis_channel::AnalysisEdit::Book(edit))
            .map_err(|e| e.to_string())?
    ))
}
pub fn decode_book_edit(s: &str) -> Result<BookEdit, String> {
    if s.len() > 128 {
        return Err("oversized book edit".into());
    }
    let edit = serde_json::from_str(
        s.strip_prefix("ANALYSIS_EDIT|")
            .ok_or("invalid analysis command")?,
    )
    .map_err(|e| e.to_string())?;
    match edit {
        crate::analysis_channel::AnalysisEdit::Book(edit) => Ok(edit),
        _ => Err("not a book edit".into()),
    }
}
