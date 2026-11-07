use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Wrap},
};
use v2_runtime_core::{BookValidity, OperatorSnapshot};

use crate::evidence_view::draw_market_evidence;
use crate::market_view_format::{
    decimal, depth_line, duration, label, percent, price, signed, state_span, value,
};

const WIDE_MARKET_WIDTH: u16 = 90;

pub(crate) fn draw_market_workspace(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    if area.width < WIDE_MARKET_WIDTH || area.height < 24 {
        draw_compact(frame, area, snapshot);
        return;
    }
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(6), Constraint::Min(16)])
        .split(area);
    draw_price_header(frame, rows[0], snapshot);
    let center = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(rows[1]);
    draw_order_book(frame, center[0], snapshot);
    let right = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(10), Constraint::Min(8)])
        .split(center[1]);
    draw_context(frame, right[0], snapshot);
    draw_market_evidence(frame, right[1], snapshot);
}

fn draw_price_header(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    let visual = &snapshot.market_visual;
    let authoritative = visual.book_validity == BookValidity::Valid;
    let authority = if authoritative {
        "AUTHORITATIVE"
    } else {
        "LAST KNOWN · NON-AUTHORITATIVE"
    };
    let change = visual.price_change_bps.map_or_else(
        || "unavailable".to_owned(),
        |value| format!("{value:+.2} bps"),
    );
    let change_color = visual.price_change_bps.map_or(Color::Gray, |value| {
        if value > 0.0 {
            Color::Green
        } else if value < 0.0 {
            Color::Red
        } else {
            Color::Yellow
        }
    });
    let lines = vec![
        Line::from(vec![
            label("Last trade"),
            value(price(visual.last_trade_price)),
            label("  Mark"),
            value(price(visual.mark_price)),
            label("  Change"),
            Span::styled(
                format!(" {change} / {}", duration(visual.reference_window_us)),
                Style::default()
                    .fg(change_color)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            label("Source"),
            value(format!("{}  ", visual.source)),
            label("Book"),
            state_span(visual.book_validity),
            value(format!(
                "  age={}  gen={}  U/u/pu={}/{}/{}",
                duration(visual.source_age_us),
                snapshot.market_source_generation,
                snapshot.market_first_update_id,
                visual.last_sequence,
                snapshot
                    .market_previous_final_update_id
                    .map_or_else(|| "—".to_owned(), |value| value.to_string())
            )),
        ]),
        Line::from(Span::styled(
            format!(" {authority}"),
            Style::default().fg(if authoritative {
                Color::Green
            } else {
                Color::Red
            }),
        )),
        Line::from(format!(" Reason  {}", visual.reason)),
    ];
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .title(format!(
                    " {} · real public market evidence ",
                    snapshot.applied_pair
                ))
                .borders(Borders::ALL),
        ),
        area,
    );
}

fn draw_order_book(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    let visual = &snapshot.market_visual;
    let visible_per_side = usize::from(area.height.saturating_sub(4) / 2).max(1);
    let visible_bids = visual.bids.len().min(visible_per_side);
    let visible_asks = visual.asks.len().min(visible_per_side);
    let max_depth = visual
        .bids
        .iter()
        .chain(&visual.asks)
        .map(|level| level.cumulative_quote)
        .fold(0.0_f64, f64::max);
    let compact = area.width < 58;
    let heading = if compact {
        "    PRICE      QTY      CUM  DEPTH"
    } else {
        "      PRICE        QTY      CUM QUOTE  DEPTH"
    };
    let mut lines = vec![Line::from(Span::styled(
        heading,
        Style::default().fg(Color::DarkGray),
    ))];
    for level in visual.asks.iter().take(visible_asks).rev() {
        lines.push(depth_line(
            "ASK",
            level,
            max_depth,
            area.width.saturating_sub(2),
            Color::Red,
        ));
    }
    lines.push(Line::from(Span::styled(
        format!(" ── MID {} ──", price(visual.mid_price)),
        Style::default().fg(Color::Yellow),
    )));
    for level in visual.bids.iter().take(visible_bids) {
        lines.push(depth_line(
            "BID",
            level,
            max_depth,
            area.width.saturating_sub(2),
            Color::Green,
        ));
    }
    if visual.bids.is_empty() && visual.asks.is_empty() {
        lines.push(Line::from(" No runtime book levels available"));
    }
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .title(format!(
                    " Canonical L{} B{}/A{} · view {} {}/{} bps · shown {}/{}{} ",
                    snapshot.canonical_depth_limit,
                    snapshot.retained_bid_levels,
                    snapshot.retained_ask_levels,
                    snapshot.applied_book_depth,
                    snapshot.bid_view_coverage_bps,
                    snapshot.ask_view_coverage_bps,
                    visible_bids,
                    visible_asks,
                    if snapshot.deep_refresh_required {
                        " · DEEP REFRESH"
                    } else {
                        ""
                    }
                ))
                .borders(Borders::ALL),
        ),
        area,
    );
}

fn draw_context(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    let visual = &snapshot.market_visual;
    let lines = vec![
        Line::from(format!(
            "  {:<14} {:>14}   {:<14} {:>14}",
            "Mid",
            price(visual.mid_price),
            "Microprice",
            price(visual.microprice)
        )),
        Line::from(format!(
            "  {:<14} {:>11} bps   {:<14} {:>13}",
            "Spread",
            decimal(visual.spread_bps),
            "Depth imbalance",
            percent(visual.depth_imbalance)
        )),
        Line::from(format!(
            "  {:<14} {:>11} bps   {:<14} {:>6} / {:>6} bps",
            "Realized vol",
            decimal(visual.realized_volatility_bps),
            "Fast/slow cover",
            snapshot.fast_coverage_bps,
            snapshot.slow_coverage_bps
        )),
        Line::from(format!(
            "  {:<14} {:>11}   {:<14} {:>13}",
            "Operation",
            duration(snapshot.operation_horizon_us),
            "Fast/slow",
            format!(
                "{} / {}",
                duration(snapshot.fast_context_window_us),
                duration(snapshot.slow_context_window_us)
            )
        )),
        Line::from(format!("  Context       {}", snapshot.context_readiness)),
        Line::from(format!(
            "  {:<14} {:>11}   {:<14} {:>4}/{:<4} miss {}",
            "Cadence",
            duration(snapshot.context_cadence_us),
            "Samples",
            snapshot.context_observed_samples,
            snapshot.context_expected_samples,
            snapshot.context_missing_samples
        )),
        Line::from(format!("  Reason  {}", visual.reason)),
    ];
    frame.render_widget(
        Paragraph::new(lines).wrap(Wrap { trim: true }).block(
            Block::default()
                .title(" Context & freshness · runtime calculated ")
                .borders(Borders::ALL),
        ),
        area,
    );
}

fn draw_compact(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    let visual = &snapshot.market_visual;
    let authority = if visual.book_validity == BookValidity::Valid {
        "AUTHORITATIVE"
    } else {
        "LAST KNOWN · NON-AUTHORITATIVE"
    };
    let lines = vec![
        Line::from(vec![label("State"), state_span(visual.book_validity)]),
        Line::from(format!("Source  {}", visual.source)),
        Line::from(format!("Last    {}", price(visual.last_trade_price))),
        Line::from(format!("Mark    {}", price(visual.mark_price))),
        Line::from(format!(
            "Change  {} / {}",
            signed(visual.price_change_bps),
            duration(visual.reference_window_us)
        )),
        Line::from(format!(
            "Age     {} · seq {}",
            duration(visual.source_age_us),
            visual.last_sequence
        )),
        Line::from(format!(
            "Book    canonical L{} {}/{} · view {} shown {}/{}",
            snapshot.canonical_depth_limit,
            snapshot.retained_bid_levels,
            snapshot.retained_ask_levels,
            snapshot.applied_book_depth,
            visual.bids.len(),
            visual.asks.len()
        )),
        Line::from(format!(
            "Seq     gen {} · U/u/pu {}/{}/{}",
            snapshot.market_source_generation,
            snapshot.market_first_update_id,
            snapshot.market_last_sequence,
            snapshot
                .market_previous_final_update_id
                .map_or_else(|| "—".to_owned(), |value| value.to_string())
        )),
        Line::from(authority),
        Line::from(format!("Spread  {} bps", decimal(visual.spread_bps))),
        Line::from(format!("Imbal.  {}", percent(visual.depth_imbalance))),
        Line::from(format!("Reason  {}", visual.reason)),
    ];
    frame.render_widget(
        Paragraph::new(lines).wrap(Wrap { trim: true }).block(
            Block::default()
                .title(format!(" Market · compact · {} ", snapshot.applied_pair))
                .borders(Borders::ALL),
        ),
        area,
    );
}
