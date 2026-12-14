//! A v4 record keeps the pressure and the refill share; a v3 record still
//! reads, with neither.
use crate::codec::{checksum, decode, encode};
use crate::store_spec::record;
use v2_entry_signals::Direction;

#[test]
fn a_record_written_before_the_pressure_line_reads_back_without_it() {
    let mut written = record(1_000, Some(100.25), Some(Direction::Up));
    assert_eq!(decode(&encode(&written)).unwrap(), written, "v4 round trip");
    // The same record as the previous version wrote it.
    let text = encode(&written);
    let (body, _) = text.rsplit_once("\n#").unwrap();
    let mut lines: Vec<String> = body.split('\n').map(str::to_owned).collect();
    lines[0] = "direction-record-v3".into();
    let ceiling: Vec<&str> = lines[2].split('\t').collect();
    lines[2] = ceiling[..6].join("\t");
    lines.remove(5);
    let body = lines.join("\n");
    let v3 = format!("{body}\n#{:016x}", checksum(&body));
    written.pressure = None;
    written.ceiling = written.ceiling.map(|zone| v2_direction_host::ZoneRow {
        refill_share: None,
        ..zone
    });
    assert_eq!(decode(&v3).unwrap(), written);
}
