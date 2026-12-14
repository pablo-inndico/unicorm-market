mod frame;
mod liquidation;
mod model;
mod open_interest;
mod parser;
mod positioning;
mod positioning_change;
mod reference;
mod rows;
mod rpi_depth;
mod top_account;
mod top_position;

#[cfg(test)]
mod rpi_depth_spec;

#[cfg(test)]
mod reference_spec;

#[cfg(test)]
mod open_interest_spec;

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Wrap},
};
use v2_runtime_core::OperatorSnapshot;

#[cfg(test)]
use parser::decode_operator_view;

#[cfg(test)]
pub(crate) fn decode_operator_appendix(
    value: &str,
) -> Result<model::ObservationViewSnapshot, String> {
    parser::decode_operator_view(value).map(|(snapshot, _, _, _)| snapshot)
}

pub(crate) fn draw_observation_view(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    let lines = match snapshot.observation_appendix.as_deref() {
        None => vec![
            Line::from(Span::styled(
                " Observation extension disabled",
                Style::default().fg(Color::DarkGray),
            )),
            Line::from(" No observation family snapshot was appended by the runtime."),
        ],
        Some(value) => match parser::decode_operator_view(value) {
            Ok((view, rpi, reference, open_interest)) => {
                let mut lines = rows::lines(area.width, &view);
                if let Some(global) = view.global_account.as_ref() {
                    let mut global_lines = positioning::lines(area.width, global);
                    global_lines.extend(positioning_change::lines(
                        area.width,
                        view.global_account_change.as_ref(),
                    ));
                    lines.splice(1..1, global_lines);
                }
                if let Some(open_interest) = open_interest {
                    lines.splice(1..1, open_interest::lines(&open_interest));
                }
                if let Some(reference) = reference {
                    lines.splice(
                        1..1,
                        reference::lines(area.width, &reference, &view.families),
                    );
                }
                let mut lines = rpi_depth::merge(area.width, lines, rpi, snapshot);
                if let Some(liquidation) = view.liquidation.as_ref() {
                    lines.splice(
                        1..1,
                        liquidation::lines(area.width.saturating_sub(2), liquidation),
                    );
                }
                if let Some(top) = view.top_account.as_ref() {
                    lines.splice(1..1, top_account::lines(area.width, top));
                }
                if let Some(top) = view.top_position.as_ref() {
                    lines.splice(1..1, top_position::lines(area.width, top));
                }
                lines
            }
            Err(reason) => vec![Line::from(Span::styled(
                format!(" UNAVAILABLE · invalid observation appendix · {reason}"),
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            ))],
        },
    };
    frame.render_widget(
        Paragraph::new(lines).wrap(Wrap { trim: false }).block(
            Block::default()
                .title(" Audit / observation families · snapshot only ")
                .borders(Borders::ALL),
        ),
        area,
    );
}
