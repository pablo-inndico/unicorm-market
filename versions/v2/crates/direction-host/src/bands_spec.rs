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

#[test]
fn notional_is_forgotten_after_two_epochs_and_the_memory_never_exceeds_its_capacity() {
    let keys = settings("direction.band_capacity = 8");
    let epoch = keys.direction.ladder.context_long_us;
    let market = book(0, 1, &[(99.0, 1.0)], &[(101.0, 1.0)]);
    let mut memory = BandMemory::new(&keys);
    memory.traded(T0, 100.0, 500.0);
    memory.traded(T0 + epoch, 100.0, 70.0);
    assert_eq!(band_of(&memory.bands(&market), 100.0).traded_quote, 570.0);
    // In the third epoch the first one is gone.
    memory.traded(T0 + 2 * epoch, 100.0, 1.0);
    assert_eq!(band_of(&memory.bands(&market), 100.0).traded_quote, 71.0);
    // After two silent epochs the band is no longer remembered at all.
    memory.traded(T0 + 5 * epoch, 150.0, 1.0);
    assert_eq!(memory.remembered(), 1);

    // Forty different bands under a capacity of eight: the eight nearest
    // to the newest trade stay.
    for step in 0..40 {
        memory.traded(T0 + 5 * epoch + step, 150.0 + step as f64, 10.0);
    }
    assert_eq!(memory.remembered(), 8);
    let bands = memory.bands(&market);
    assert_eq!(band_of(&bands, 189.0).traded_quote, 10.0);
    assert_eq!(band_of(&bands, 182.0).traded_quote, 10.0);
    assert!(
        bands
            .iter()
            .all(|band| band.low_price < 102.0 || band.low_price > 181.0)
    );
}
