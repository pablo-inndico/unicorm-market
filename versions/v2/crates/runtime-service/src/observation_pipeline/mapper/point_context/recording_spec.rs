use super::*;
use crate::observation_pipeline::status::point_currency_spec::fixture::Harness;

#[test]
fn only_the_actual_bound_item_exports_portable_provenance() {
    let h = Harness::new();
    let original = h.item(true, 1, 1);
    assert_eq!(
        original.point.recorded_provenance(&original),
        Some(original.point.provenance())
    );
    for mode in 0..4 {
        let mut changed = original.clone();
        match mode {
            0 => changed.point = PointContext::default(),
            1 => changed.observation.header.sample.provider_sequence += 1,
            2 => changed.settings = Arc::new((*h.settings).clone()),
            _ => {
                if let ObservationPayload::ReferencePrice { mark_price, .. } =
                    &mut changed.observation.payload
                {
                    *mark_price += 1.0;
                }
            }
        }
        assert_eq!(
            changed.point.recorded_provenance(&changed),
            None,
            "mode={mode}"
        );
    }
}

#[test]
fn expired_ingress_scope_cannot_export_bound_metadata() {
    let item = {
        let h = Harness::new();
        h.item(true, 1, 1)
    };
    assert_eq!(item.point.recorded_provenance(&item), None);
}
