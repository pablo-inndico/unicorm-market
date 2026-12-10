use super::*;

#[test]
fn private_metadata_capacity_is_retained_memory_without_changing_identity() {
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let mut value = (*settings).clone();
    let before = value.requested_allocation_bytes().unwrap();
    let old_capacity = value.author.capacity();
    value.author.reserve_exact(8192);
    let increase = value.author.capacity() - old_capacity;
    assert!(increase >= 8192);
    assert_eq!(
        value.requested_allocation_bytes().unwrap() - before,
        increase,
        "private author capacity was omitted"
    );
    assert_eq!(value.revision(), settings.revision());
    assert_eq!(value.fingerprint(), settings.fingerprint());
    assert_eq!(value.schema_version(), settings.schema_version());
}

#[test]
fn all_owned_string_and_vector_capacities_are_charged_exactly() {
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let mut value = (*settings).clone();
    value.candidate.pair.0.reserve_exact(101);
    value.author.reserve_exact(203);
    value.reason.reserve_exact(307);
    value.candidate.evidence_set_version.reserve_exact(409);
    value.candidate.subscriptions.reserve_exact(17);
    value
        .candidate
        .book_analysis
        .band_edges_bps
        .reserve_exact(11);
    value
        .candidate
        .futures_evidence_subscriptions
        .reserve_exact(19);
    value
        .candidate
        .spot_evidence_subscriptions
        .reserve_exact(23);
    let candidate = &value.candidate;
    let expected = std::mem::size_of::<SettingsSnapshot>()
        + candidate.pair.0.capacity()
        + value.author.capacity()
        + value.reason.capacity()
        + candidate.evidence_set_version.capacity()
        + candidate.subscriptions.capacity() * std::mem::size_of::<MarketSubscription>()
        + candidate.book_analysis.band_edges_bps.capacity() * std::mem::size_of::<BasisPoints>()
        + candidate.futures_evidence_subscriptions.capacity()
            * std::mem::size_of::<FuturesEvidenceSubscription>()
        + candidate.spot_evidence_subscriptions.capacity()
            * std::mem::size_of::<SpotEvidenceSubscription>();
    assert_eq!(value.requested_allocation_bytes(), Some(expected));
    assert_eq!(
        value, *settings,
        "accounting or reserve changed Settings values or provenance"
    );
    let unchanged = value.clone();
    assert_eq!(value.requested_allocation_bytes(), Some(expected));
    assert_eq!(value, unchanged);
}
