use super::*;
use ratatui::{Terminal, backend::TestBackend, widgets::Paragraph};

#[test]
fn actual_runtime_golden_paints_partial_banner_and_aligned_side_columns() {
    let view = spec::decoded();
    for width in [80, 120] {
        let lines = lines(width, &view);
        let mut terminal = Terminal::new(TestBackend::new(width, 30)).unwrap();
        terminal
            .draw(|frame| frame.render_widget(Paragraph::new(lines), frame.area()))
            .unwrap();
        let rows = terminal
            .backend()
            .buffer()
            .content()
            .chunks(usize::from(width))
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
            .collect::<Vec<_>>();
        if width == 80 {
            println!(
                "LIQUIDATION_TUI_PREVIEW_BEGIN\n{}\nLIQUIDATION_TUI_PREVIEW_END",
                rows[..22].join("\n")
            );
        }
        assert!(
            rows.iter()
                .any(|row| row.contains("PARTIAL_PROVIDER_COVERAGE"))
        );
        assert!(rows.iter().any(|row| row.contains("AS ASSESSED")));
        let header = rows.iter().find(|row| row.contains("ORDER SIDE")).unwrap();
        let buy = rows.iter().find(|row| row.starts_with(" BUY")).unwrap();
        let sell = rows.iter().find(|row| row.starts_with(" SELL")).unwrap();
        assert_eq!(header[15..24].trim(), "SNAPSHOTS");
        assert_eq!(buy[24..42].trim(), "-");
        assert_eq!(sell[15..24].trim(), "2");
        assert_eq!(sell[24..42].trim(), "400.0000");
        assert_eq!(sell[42..60].trim(), "400.0000");
        assert!(
            rows.iter()
                .any(|row| row.contains("original") && row.contains("cumulative"))
        );
    }
}

#[test]
fn inverted_clock_is_a_warning_and_cold_or_stale_never_paints_fake_values() {
    let mut view = spec::decoded();
    view.published_at_us = 1_999_999;
    view.latest_age_us = None;
    view.input_age_us = None;
    view.assessment_age_us = None;
    let text = lines(80, &view)
        .iter()
        .map(|line| line.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("age unavailable - clock order"));
    view.snapshot.window.availability = v2_market_observation::ObservationAvailability::Stale;
    for side in &mut view.snapshot.window.sides {
        side.notional = None;
        side.intensity = None;
    }
    let text = lines(80, &view)
        .iter()
        .map(|line| line.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("STALE"));
    assert!(!text.contains("400.0000"));
    view.snapshot.latest = None;
    view.snapshot.window =
        v2_market_observation::liquidation::LiquidationReducer::new(1_000_000, 4)
            .unwrap()
            .view();
    let text = lines(80, &view)
        .iter()
        .map(|line| line.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("WARMING"));
    assert!(text.contains("no enriched input"));
}

#[test]
fn extreme_finite_numbers_and_long_identity_keep_rows_inside_the_viewport() {
    let mut view = spec::decoded();
    view.published_at_us = u64::MAX;
    let age = Some(u64::MAX - view.snapshot.window.assessed_at_us);
    view.latest_age_us = age;
    view.input_age_us = age;
    view.assessment_age_us = age;
    view.snapshot.owner_generation = u64::MAX;
    let pair = v2_market_observation::PairIdentity::new("ABCDEFGHIJKLMNOPQRSTUSDT").unwrap();
    let source = view.snapshot.window.source.as_mut().unwrap();
    source.pair = pair;
    source.source_generation = u64::MAX;
    let latest = view.snapshot.latest.as_mut().unwrap();
    latest.sample.source = *source;
    latest.details.instrument =
        v2_market_observation::liquidation::LiquidationInstrument::new(pair.as_str()).unwrap();
    latest.details.average_price = 9_999_999.999_96;
    latest.details.order_price = f64::MAX;
    latest.details.original_quantity = 1e200;
    latest.details.last_filled_quantity = 1e-200;
    view.snapshot.window.sides[1].notional = Some(f64::MAX);
    view.snapshot.window.sides[1].intensity = Some(f64::MAX);
    assert!(view.snapshot.is_valid());
    for width in [80, 120] {
        for line in lines(width, &view) {
            assert!(
                line.width() <= usize::from(width),
                "row exceeds {width}: {line}"
            );
            let text = line.to_string();
            if text.starts_with(" Prices") {
                assert_eq!(&text[35..42], " order ");
                assert_eq!(text[42..54].trim(), "1.798e308");
            }
        }
    }
}

#[test]
fn compact_main_area_keeps_the_partial_banner_and_side_values_aligned() {
    let view = spec::decoded();
    let lines = lines(50, &view);
    for line in &lines {
        assert!(line.width() <= 50, "compact overflow: {line}");
    }
    let text = lines
        .iter()
        .map(|line| line.to_string())
        .collect::<Vec<_>>();
    assert!(
        text.iter()
            .any(|line| line.contains("PARTIAL_PROVIDER_COVERAGE"))
    );
    let header = text
        .iter()
        .find(|line| line.contains("ORDER SIDE"))
        .unwrap();
    let sell = text.iter().find(|line| line.starts_with(" SELL")).unwrap();
    assert_eq!(header[11..20].trim(), "SNAPSHOTS");
    assert_eq!(sell[20..34].trim(), "400.0000");
    assert_eq!(sell[34..48].trim(), "400.0000");
}

fn section(lines: &[String], label: &str) -> String {
    let start = lines
        .iter()
        .position(|line| line.starts_with(&format!(" {label}")))
        .unwrap();
    std::iter::once(lines[start][15..].trim().to_owned())
        .chain(
            lines[start + 1..]
                .iter()
                .take_while(|line| line.starts_with("               "))
                .map(|line| line.trim().to_owned()),
        )
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn last_enriched_identity_and_independent_ages_are_visible_at_every_supported_width() {
    for (publication, assessment, latest_age, input_age, assessment_age) in [
        (
            3_000_000,
            2_000_000,
            Some(2_000_000),
            Some(1_000_000),
            Some(1_000_000),
        ),
        (2_250_000, 2_500_000, Some(1_250_000), Some(250_000), None),
        (1_500_000, 2_500_000, Some(500_000), None, None),
        (999_999, 2_500_000, None, None, None),
    ] {
        let mut view = spec::decoded();
        let latest = view.snapshot.latest.as_mut().unwrap();
        latest.sample.receive_time_us = 1_000_000;
        latest.sample.event_time_us = 999_999;
        latest.details.trade_time_us = 999_998;
        view.snapshot.window.assessed_at_us = assessment;
        view.published_at_us = publication;
        view.latest_age_us = latest_age;
        view.input_age_us = input_age;
        view.assessment_age_us = assessment_age;
        assert!(view.snapshot.is_valid());
        for width in [50, 80, 120] {
            let lines = lines(width, &view);
            assert!(lines.iter().all(|line| line.width() <= usize::from(width)));
            let lines = lines
                .iter()
                .map(|line| line.to_string())
                .collect::<Vec<_>>();
            let enriched = section(&lines, "Enriched age");
            match latest_age {
                Some(age) => assert!(enriched.contains(&format!(
                    "{} ms",
                    v2_runtime_core::micros_to_millis_floor(age)
                ))),
                None => assert!(enriched.contains("UNAVAILABLE")),
            }
            let derived = section(&lines, "Derived ages");
            if let Some(age) = input_age {
                assert!(
                    derived.contains(&v2_runtime_core::micros_to_millis_floor(age).to_string())
                );
            }
            let text = lines
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            assert!(text.contains("received=1000000"));
            assert!(text.contains("event=999999"));
            assert!(text.contains("trade=999998"));
            assert!(text.contains("sequence=unreported"));
            assert!(text.contains("payload verified"));
            if assessment_age.is_none() {
                assert!(text.contains("clock order"));
            }
        }
    }
}
