//! Passive decoding and presentation of the runtime's fixed liquidation state.
use v2_market_observation::liquidation::LiquidationObservationSnapshot;
mod parse;
#[cfg(test)]
mod render_spec;
mod rows;
#[cfg(test)]
mod spec;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct LiquidationView {
    snapshot: LiquidationObservationSnapshot,
    published_at_us: u64,
    latest_age_us: Option<u64>,
    input_age_us: Option<u64>,
    assessment_age_us: Option<u64>,
}

pub(super) fn parse(
    section: &str,
    revision: u64,
    fingerprint: u64,
    published_at_us: u64,
) -> Result<LiquidationView, String> {
    parse::parse(section, revision, fingerprint, published_at_us)
}

pub(super) fn lines(width: u16, view: &LiquidationView) -> Vec<ratatui::text::Line<'static>> {
    rows::lines(width, view)
}
