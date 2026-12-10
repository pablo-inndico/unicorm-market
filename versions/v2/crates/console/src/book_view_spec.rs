use super::*;
use ratatui::{backend::TestBackend, Terminal};
#[test]
fn book_attachment_panels_are_readable_in_wide_narrow_and_missing_states() {
    for (w, h) in [(160, 45), (80, 30), (40, 15)] {
        for (settings, page) in [false, true]
            .into_iter()
            .flat_map(|s| (0..5).map(move |p| (s, p)))
        {
            let mut v = BookView::empty("DISABLED", "enable then Apply");
            v.applied_revision = Some(44);
            v.applied_fingerprint = Some(12345);
            let backend = TestBackend::new(w, h);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal
                .draw(|f| draw(f, f.area(), &Ok(v.clone()), settings, page))
                .unwrap();
            let text = terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .map(|c| c.symbol())
                .collect::<String>();
            assert!(text.contains("Book analysis"));
            if settings && w >= 80 {
                assert!(
                    text.contains("SELECTED") && text.contains("RUNTIME") && text.contains("12345")
                );
            }
            terminal
                .draw(|f| {
                    draw(
                        f,
                        f.area(),
                        &Err("old service: unsupported".into()),
                        settings,
                        page,
                    )
                })
                .unwrap();
        }
    }
}

#[test]
fn book_attachment_populated_pages_keep_headers_values_and_reasons_aligned() {
    let mut v = BookView::empty("ADVISORY", "descriptive only");
    v.pair = "BTCUSDT".into();
    v.bands.push(BookBandRow {
        lower_bps: 0.,
        upper_bps: 5.,
        bid_quote: Some(19990.),
        ask_quote: Some(10005.),
        bid_cumulative_quote: Some(19990.),
        ask_cumulative_quote: Some(10005.),
        imbalance: Some(0.33),
        bid_top_price: Some(9995.),
        ask_top_price: Some(10005.),
        bid_top_share: Some(1.),
        ask_top_share: Some(1.),
        bid_gap_bps: None,
        ask_gap_bps: None,
        bid_recovery: None,
        ask_recovery: None,
        bid_addition_quote: Some(8.),
        ask_addition_quote: Some(9.),
        bid_reduction_quote: Some(3.),
        ask_reduction_quote: Some(4.),
        bid_recovery_state: "NO_EPISODE".into(),
        ask_recovery_state: "Warming".into(),
        bid_structure_reason: "top READY; gap NoInteriorPair".into(),
        ask_structure_reason: "top READY; gap UnsupportedRegion".into(),
        bid_reason: "READY".into(),
        ask_reason: "UnsupportedRegion".into(),
    });
    v.anchors.push(BookAnchorRow {
        side: "Bid".into(),
        price: 9995.,
        occupancy: Some(1.),
        coverage_bps: 10000,
        run_us: 120000000,
        ready: true,
        reason: "READY".into(),
    });
    for page in 0..5 {
        let mut terminal = Terminal::new(TestBackend::new(160, 45)).unwrap();
        terminal
            .draw(|f| draw(f, f.area(), &Ok(v.clone()), false, page))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let rows = (0..45)
            .map(|y| {
                (0..160)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>();
        let text = rows.join("\n");
        let expected = [
            ("BID quote", "19990.00"),
            ("BID quote", "19990.00"),
            ("BID price/share", "9995.00"),
            ("BID + / -", "8.00"),
            ("OCCUPANCY", "1.00"),
        ][page];
        let header = rows.iter().find(|r| r.contains(expected.0)).unwrap();
        let value = rows.iter().find(|r| r.contains(expected.1)).unwrap();
        assert_eq!(
            header.find(expected.0).unwrap(),
            value.find(expected.1).unwrap()
        );
        if page == 4 {
            assert!(text.contains("anchors"));
        } else {
            assert!(text.contains("UnsupportedRegion"));
        }
        if page == 0 {
            assert!(text.contains("▰"));
        }
        if page == 3 {
            assert!(text.contains("NO_EPISODE"));
        }
        if page == 4 {
            assert!(text.contains("READY"));
        }
    }
}
