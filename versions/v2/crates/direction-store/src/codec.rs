//! The text form of a record: tab-separated words, one line per part,
//! real numbers as the sixteen hexadecimal digits of their bits so they
//! read back exactly, and a checksum on the last line.
//!
//! `direction-record-v4` adds the refill share of each zone as a seventh
//! word of its line and a pressure line after the live line. Records of
//! `direction-record-v3` read back with neither.
use v2_direction_host::{LiveRow, LogRecord, PieceRow, ZoneRow};
use v2_entry_signals::Direction;

const FORMAT: &str = "direction-record-v4";
const PREVIOUS: &str = "direction-record-v3";
pub(crate) const NONE: &str = "-";

/// Why a stored text is not a record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecordError {
    /// Not written by this store or by this version of it.
    Foreign,
    /// The checksum does not match the body.
    Checksum,
    /// A part is missing or unreadable; the name says which.
    Malformed(&'static str),
}

pub(crate) fn real(value: f64) -> String {
    format!("{:016x}", value.to_bits())
}

pub(crate) fn maybe(value: Option<f64>) -> String {
    value.map_or_else(|| NONE.to_owned(), real)
}

fn zone(zone: Option<ZoneRow>) -> String {
    zone.map_or_else(
        || NONE.to_owned(),
        |zone| {
            let reals = [
                zone.distance_bps,
                zone.strength,
                zone.absorbed_quote,
                zone.depth_ratio,
            ];
            let reals: Vec<String> = reals.into_iter().map(real).collect();
            format!(
                "{}\t{}\t{}\t{}",
                reals.join("\t"),
                zone.held,
                zone.broken,
                maybe(zone.refill_share)
            )
        },
    )
}

/// The live row as one line: sixteen numbers in a fixed order, then the
/// state of the move.
fn live(row: &LiveRow) -> String {
    let [short, mid, long] = row.context_nets;
    let mut words = vec![
        real(row.long_share),
        real(row.short_share),
        real(row.conflict),
        real(row.context_for),
        real(row.context_against),
        real(row.move_with),
        real(row.move_against),
    ];
    let optional = [
        row.thesis_net,
        short,
        mid,
        long,
        row.risk_net,
        row.timing_net,
        row.basis_bps,
        row.liquidation_imbalance,
        row.volume_ratio,
        row.approach_bps,
        row.approach_change_bps,
    ];
    words.extend(optional.into_iter().map(maybe));
    words.push(label(&row.move_state).to_owned());
    words.join("\t")
}

fn parse_live(line: &str) -> Result<LiveRow, RecordError> {
    let words: Vec<&str> = line.split('\t').collect();
    let [a, b, c, d, e, f, g, optional @ .., state] = &words[..] else {
        return Err(RecordError::Malformed("live"));
    };
    let [
        thesis,
        short,
        mid,
        long,
        risk,
        timing,
        basis,
        forced,
        volume,
        near,
        nearer,
    ] = optional
    else {
        return Err(RecordError::Malformed("live"));
    };
    let (must, may) = (
        |word| parse_real(word, "live"),
        |word| parse_maybe(word, "live"),
    );
    Ok(LiveRow {
        long_share: must(a)?,
        short_share: must(b)?,
        conflict: must(c)?,
        context_for: must(d)?,
        context_against: must(e)?,
        move_with: must(f)?,
        move_against: must(g)?,
        thesis_net: may(thesis)?,
        context_nets: [may(short)?, may(mid)?, may(long)?],
        risk_net: may(risk)?,
        timing_net: may(timing)?,
        basis_bps: may(basis)?,
        liquidation_imbalance: may(forced)?,
        volume_ratio: may(volume)?,
        approach_bps: may(near)?,
        approach_change_bps: may(nearer)?,
        move_state: text(state),
    })
}

fn label(text: &str) -> &str {
    if text.is_empty() { NONE } else { text }
}

/// FNV-1a over the bytes of the body.
pub(crate) fn checksum(body: &str) -> u64 {
    body.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

pub(crate) fn encode(record: &LogRecord) -> String {
    let side = match record.side {
        Some(Direction::Up) => "up",
        Some(Direction::Down) => "down",
        None => NONE,
    };
    let head = [
        record.instant_us.to_string(),
        record.settings_fingerprint.to_string(),
        maybe(record.reference_price),
        side.to_owned(),
        maybe(record.strength),
        label(&record.reason).to_owned(),
    ];
    let mut lines = vec![
        FORMAT.to_owned(),
        head.join("\t"),
        zone(record.ceiling),
        zone(record.floor),
        live(&record.live),
        crate::pressure_codec::pressure(record.pressure),
        record.skipped.join("\t"),
    ];
    lines.extend(record.pieces.iter().map(|row| {
        let strength = real(row.signed_strength);
        let words = [
            &row.piece,
            &row.role,
            &row.family,
            &strength,
            label(&row.abstention),
        ];
        words.join("\t")
    }));
    let body = lines.join("\n");
    format!("{body}\n#{:016x}", checksum(&body))
}

pub(crate) fn parse_real(word: &str, name: &'static str) -> Result<f64, RecordError> {
    let bits = u64::from_str_radix(word, 16).map_err(|_| RecordError::Malformed(name))?;
    Ok(f64::from_bits(bits))
}

pub(crate) fn parse_maybe(word: &str, name: &'static str) -> Result<Option<f64>, RecordError> {
    if word == NONE {
        Ok(None)
    } else {
        parse_real(word, name).map(Some)
    }
}

fn parse_zone(line: &str) -> Result<Option<ZoneRow>, RecordError> {
    if line == NONE {
        return Ok(None);
    }
    let words: Vec<&str> = line.split('\t').collect();
    let (distance, strength, absorbed, depth, held, broken, refill) = match words[..] {
        [distance, strength, absorbed, depth, held, broken] => {
            (distance, strength, absorbed, depth, held, broken, NONE)
        }
        [distance, strength, absorbed, depth, held, broken, refill] => {
            (distance, strength, absorbed, depth, held, broken, refill)
        }
        _ => return Err(RecordError::Malformed("zone")),
    };
    let count = |word: &str| word.parse().map_err(|_| RecordError::Malformed("zone"));
    Ok(Some(ZoneRow {
        distance_bps: parse_real(distance, "zone")?,
        strength: parse_real(strength, "zone")?,
        absorbed_quote: parse_real(absorbed, "zone")?,
        depth_ratio: parse_real(depth, "zone")?,
        held: count(held)?,
        broken: count(broken)?,
        refill_share: parse_maybe(refill, "zone")?,
    }))
}

fn text(word: &str) -> String {
    if word == NONE {
        String::new()
    } else {
        word.to_owned()
    }
}

fn parse_piece(line: &str) -> Result<PieceRow, RecordError> {
    let words: Vec<&str> = line.split('\t').collect();
    let [piece, role, family, strength, abstention] = words[..] else {
        return Err(RecordError::Malformed("piece"));
    };
    Ok(PieceRow {
        piece: piece.to_owned(),
        role: role.to_owned(),
        family: family.to_owned(),
        signed_strength: parse_real(strength, "piece")?,
        abstention: text(abstention),
    })
}

pub(crate) fn decode(stored: &str) -> Result<LogRecord, RecordError> {
    let current = stored.starts_with(FORMAT);
    if !current && !stored.starts_with(PREVIOUS) {
        return Err(RecordError::Foreign);
    }
    let (body, sum) = stored
        .rsplit_once("\n#")
        .ok_or(RecordError::Malformed("checksum"))?;
    if u64::from_str_radix(sum, 16) != Ok(checksum(body)) {
        return Err(RecordError::Checksum);
    }
    let mut lines = body.split('\n').skip(1);
    let mut line = |name| lines.next().ok_or(RecordError::Malformed(name));
    let head: Vec<&str> = line("head")?.split('\t').collect();
    let [instant, fingerprint, price, side, strength, reason] = head[..] else {
        return Err(RecordError::Malformed("head"));
    };
    let whole = |word: &str, name| {
        word.parse::<u64>()
            .map_err(|_| RecordError::Malformed(name))
    };
    let (ceiling, floor) = (parse_zone(line("ceiling")?)?, parse_zone(line("floor")?)?);
    let live = parse_live(line("live")?)?;
    let pressure = if current {
        crate::pressure_codec::parse_pressure(line("pressure")?)?
    } else {
        None
    };
    let skipped = line("skipped")?;
    Ok(LogRecord {
        instant_us: whole(instant, "instant")?,
        settings_fingerprint: whole(fingerprint, "fingerprint")?,
        reference_price: parse_maybe(price, "price")?,
        side: match side {
            "up" => Some(Direction::Up),
            "down" => Some(Direction::Down),
            NONE => None,
            _ => return Err(RecordError::Malformed("side")),
        },
        strength: parse_maybe(strength, "strength")?,
        reason: text(reason),
        ceiling,
        floor,
        live,
        skipped: skipped
            .split('\t')
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect(),
        pieces: lines.map(parse_piece).collect::<Result<_, _>>()?,
        pressure,
    })
}
