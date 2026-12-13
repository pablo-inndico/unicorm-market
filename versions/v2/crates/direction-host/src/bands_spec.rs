//! Bands remember what traded and what was liquidated at each price.
use crate::bands::BandMemory;
use crate::fixtures::{SECOND, T0, book, settings};

/// The band of the memory that holds `price`.
fn band_of(bands: &[v2_entry_signals::PriceBand], price: f64) -> v2_entry_signals::PriceBand {
    let holds =
        |band: &&v2_entry_signals::PriceBand| band.low_price <= price && price < band.high_price;
    *bands.iter().find(holds).expect("a band holds the price")
}

#[test]
fn traded_and_liquidated_notional_accumulate_in_absolute_bands_of_the_configured_width() {
    let keys = settings("");
    let mut memory = BandMemory::new(&keys);
    memory.traded(T0, 100.00, 500.0);
    memory.traded(T0 + 1, 100.00, 250.0);
    memory.traded(T0 + 2, 101.00, 40.0);
    memory.liquidated(T0 + 3, 99.00, 900.0);
    memory.traded(T0 + 4, f64::NAN, 1.0);
    memory.liquidated(T0 + 5, 99.0, -4.0);

    let market = book(0, 1, &[(99.80, 2.0), (99.0, 1.0)], &[(100.00, 3.0)]);
    let bands = memory.bands(&market);
    assert!(
        bands
            .windows(2)
            .all(|pair| pair[0].high_price <= pair[1].low_price)
    );
    let near = band_of(&bands, 100.0);
    // Five basis points wide, whatever the price.
    assert!((near.high_price / near.low_price - 1.000_5).abs() < 1e-12);
    assert_eq!(near.traded_quote, 750.0);
    assert_eq!(near.resting_quote, 300.0);
    assert_eq!(band_of(&bands, 99.80).resting_quote, 199.6);
    assert_eq!(band_of(&bands, 101.0).traded_quote, 40.0);
    let below = band_of(&bands, 99.0);
    assert_eq!((below.liquidated_quote, below.resting_quote), (900.0, 99.0));
    // Nothing is known to have persisted before the first checkpoint.
    assert!(bands.iter().all(|band| band.persistence == 0.0));
    // The bands do not move with the book.
    let moved = memory.bands(&book(SECOND, 2, &[(120.0, 1.0)], &[(121.0, 1.0)]));
    assert_eq!(band_of(&moved, 100.0).traded_quote, 750.0);
    assert_eq!(band_of(&moved, 100.0).low_price, near.low_price);
}

#[test]
fn persistence_is_the_share_of_displayed_depth_already_there_at_the_last_checkpoint() {
    let keys = settings("");
    let mut memory = BandMemory::new(&keys);
    let before = book(0, 1, &[(99.0, 4.0)], &[(101.0, 2.0), (102.0, 5.0)]);
    memory.checkpoint(T0, &before);
    // Thirty seconds later: the bid doubled, one ask halved, one is new.
    let after = book(
        30 * SECOND,
        2,
        &[(99.0, 8.0)],
        &[(101.0, 1.0), (103.0, 5.0)],
    );
    let bands = memory.bands(&after);
    assert_eq!(
        band_of(&bands, 99.0).persistence,
        0.5,
        "half of it was there"
    );
    assert_eq!(
        band_of(&bands, 101.0).persistence,
        1.0,
        "all that is left was there"
    );
    assert_eq!(band_of(&bands, 103.0).persistence, 0.0, "all of it is new");

    // A checkpoint is taken once per `zones.valid_for_us`, not on every call.
    memory.checkpoint(T0 + 29 * SECOND, &after);
    assert_eq!(band_of(&memory.bands(&after), 103.0).persistence, 0.0);
    memory.checkpoint(T0 + 30 * SECOND, &after);
    assert_eq!(band_of(&memory.bands(&after), 103.0).persistence, 1.0);
}

const HOUR: u64 = 3_600 * SECOND;

#[test]
fn a_band_remembers_the_day_and_nothing_older_within_a_bounded_memory() {
    let keys = settings("direction.band_capacity = 8");
    assert_eq!(keys.direction.zones.memory_us, 24 * HOUR);
    let market = book(0, 1, &[(99.0, 1.0)], &[(101.0, 1.0)]);
    let mut memory = BandMemory::new(&keys);
    memory.traded(T0, 100.0, 500.0);
    memory.liquidated(T0, 100.0, 30.0);
    // Six hours later what traded then is still there.
    memory.traded(T0 + 6 * HOUR, 100.0, 70.0);
    let band = band_of(&memory.bands(&market), 100.0);
    assert_eq!((band.traded_quote, band.liquidated_quote), (570.0, 30.0));
    // A day after the first trade it is gone; the later one is not.
    memory.traded(T0 + 24 * HOUR, 100.0, 1.0);
    let band = band_of(&memory.bands(&market), 100.0);
    assert_eq!((band.traded_quote, band.liquidated_quote), (71.0, 0.0));
    // After a silent day the band is no longer remembered at all.
    memory.traded(T0 + 60 * HOUR, 150.0, 1.0);
    assert_eq!(memory.remembered(), 1);

    // Forty different bands under a capacity of eight: the eight nearest
    // to the newest trade stay.
    for step in 0..40 {
        memory.traded(T0 + 60 * HOUR + step, 150.0 + step as f64, 10.0);
    }
    assert_eq!(memory.remembered(), 8);
    let bands = memory.bands(&market);
    assert_eq!(band_of(&bands, 189.0).traded_quote, 10.0);
    assert!(
        bands
            .iter()
            .all(|band| band.low_price < 102.0 || band.low_price > 181.0)
    );
}

#[test]
fn holds_and_breaks_of_the_day_are_counted_per_band_and_forgotten_with_it() {
    let keys = settings("zones.min_hold_quote = 100");
    let market = book(0, 1, &[(99.0, 1.0)], &[(101.0, 1.0)]);
    let mut memory = BandMemory::new(&keys);
    // Bands are 5 bps wide: 100.00, 100.06 and 100.12 are three of them.
    let (below, zone, above) = (100.00, 100.06, 100.12);
    let mut at = T0;
    let mut print = |memory: &mut BandMemory, price: f64, buyer: bool, quote: f64| {
        at += SECOND;
        memory.traded(at, price, quote);
        memory.pushed(at, price, quote, buyer);
    };
    // Two visits from below that absorb buying and turn back.
    for _ in 0..2 {
        print(&mut memory, below, false, 1.0);
        print(&mut memory, zone, true, 150.0);
        print(&mut memory, below, false, 1.0);
    }
    let band = band_of(&memory.bands(&market), zone);
    assert_eq!((band.held, band.broken, band.absorbed_quote), (2, 0, 300.0));
    // Then the price trades through it.
    print(&mut memory, zone, true, 10.0);
    print(&mut memory, above, true, 1.0);
    let band = band_of(&memory.bands(&market), zone);
    assert_eq!((band.held, band.broken), (2, 1));
    // A day later the band has no past.
    memory.traded(T0 + 25 * HOUR, zone, 1.0);
    let band = band_of(&memory.bands(&market), zone);
    assert_eq!((band.held, band.broken, band.absorbed_quote), (0, 0, 0.0));
}

#[test]
fn a_visit_reads_the_depth_it_hits_and_the_band_remembers_what_it_put_back() {
    let keys = settings("zones.min_hold_quote = 100");
    let mut memory = BandMemory::new(&keys);
    // Buyers come up from 100.00 into the band of 100.10.
    memory.pushed(T0, 100.0, 1.0, true);
    memory.pushed(T0 + SECOND, 100.1, 50.0, true);
    memory.pressure_book(&book(SECOND, 1, &[(100.0, 9.0)], &[(100.1, 10.0)]));
    memory.pushed(T0 + 2 * SECOND, 100.1, 500.0, true);
    // The asks of the band still show 10 lots after about 550 quote taken.
    memory.pressure_book(&book(2 * SECOND, 2, &[(100.0, 9.0)], &[(100.1, 10.0)]));
    let pressure = memory
        .pressure(T0 + 3 * SECOND)
        .expect("a visit from below");
    assert_eq!(pressure.from, 1);
    assert!(pressure.low_price <= 100.1 && 100.1 < pressure.high_price);
    assert_eq!(pressure.pushed_quote, 550.0);
    assert_eq!(pressure.elapsed_us, 2 * SECOND);
    assert_eq!(pressure.depth_quote, Some(1_001.0), "the bids are not hit");
    assert_eq!(pressure.refill_ratio, Some(1.0));
    // Back down: the visit ends and its band keeps a replaced share of one.
    memory.pushed(T0 + 4 * SECOND, 100.0, 1.0, false);
    let market = book(4 * SECOND, 3, &[(100.0, 9.0)], &[(100.1, 10.0)]);
    let band = band_of(&memory.bands(&market), 100.1);
    assert_eq!((band.refilled, band.refill_visits), (1.0, 1));
    // A gap in the book forgets the depth of the visit in course.
    memory.pushed(T0 + 5 * SECOND, 100.1, 500.0, true);
    memory.pressure_book(&market);
    memory.interrupt_book();
    assert_eq!(memory.pressure(T0 + 6 * SECOND).unwrap().depth_quote, None);
}
