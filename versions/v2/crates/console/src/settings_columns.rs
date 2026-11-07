use ratatui::{
    style::Style,
    text::{Line, Span},
};

#[derive(Clone, Copy)]
pub(crate) struct ComparisonColumns {
    label_width: usize,
    selected_width: usize,
}

impl ComparisonColumns {
    pub(crate) const fn new(label_width: usize, selected_width: usize) -> Self {
        Self {
            label_width,
            selected_width,
        }
    }

    pub(crate) fn header(self, selected: &str, runtime: &str) -> Line<'static> {
        self.row("", selected, runtime)
    }

    pub(crate) fn row(self, label: &str, selected: &str, runtime: &str) -> Line<'static> {
        self.styled_row(label, selected, runtime, Style::default(), Style::default())
    }
    pub(crate) fn styled_row(
        self,
        label: &str,
        selected: &str,
        runtime: &str,
        selected_style: Style,
        runtime_style: Style,
    ) -> Line<'static> {
        Line::from(vec![
            Span::raw(format!("  {}", fixed_cell(label, self.label_width, 1))),
            Span::styled(fixed_cell(selected, self.selected_width, 2), selected_style),
            Span::styled(runtime.to_owned(), runtime_style),
        ])
    }
}

fn fixed_cell(value: &str, width: usize, gap: usize) -> String {
    let content_width = width.saturating_sub(gap);
    let clipped = value.chars().take(content_width).collect::<String>();
    format!("{clipped:<width$}")
}
