use super::RecordCursor;
use v2_market_observation::ObservationPayload;
pub(super) fn encode(out: &mut Vec<u8>, ordinal: u64) {
    out.extend([13, 1]);
    out.extend(ordinal.to_le_bytes());
}
pub(super) fn decode(cursor: &mut RecordCursor<'_>) -> Result<ObservationPayload, String> {
    if cursor.u8()? != 1 {
        return Err("unknown liquidation assessment schema".into());
    }
    Ok(ObservationPayload::LiquidationAssessment {
        ordinal: cursor.u64()?,
    })
}
#[cfg(test)]
#[test]
fn marker_scalar_rejects_unknown_schema_and_truncation() {
    let mut bytes = Vec::new();
    encode(&mut bytes, 7);
    assert_eq!(
        decode(&mut RecordCursor::new(&bytes[1..])).unwrap(),
        ObservationPayload::LiquidationAssessment { ordinal: 7 }
    );
    assert!(decode(&mut RecordCursor::new(&[2, 0])).is_err());
    assert!(decode(&mut RecordCursor::new(&[1, 0])).is_err());
}
