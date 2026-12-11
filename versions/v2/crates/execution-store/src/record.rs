//! The text form of one open position. Every real number is stored as its
//! hexadecimal bit pattern, so an unknown (NaN) impact and every last digit
//! come back exactly: a rounded input could rebuild a different plan.
use v2_risk_contracts::TradeSide;
use v2_risk_simulation::{Fault, OpenState};

/// Why a stored text is not a position.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecordError {
    /// Written by something else, or in another format version.
    Foreign,
    /// The content does not match its checksum.
    Checksum,
    /// A field is missing, extra or unreadable; the text names it.
    Malformed(&'static str),
}

/// The real-valued fields, in their fixed order.
fn numbers(state: &OpenState) -> [f64; 11] {
    [
        state.quantity,
        state.midpoint,
        state.spread_bps,
        state.target_distance_bps,
        state.stop_distance_bps,
        state.buy_impact_quote,
        state.sell_impact_quote,
        state.entry_half_spread_quote,
        state.entry_impact_quote,
        state.max_favorable_bps,
        state.max_adverse_bps,
    ]
}

fn fault_words(fault: Fault) -> (&'static str, u64) {
    match fault {
        Fault::None => ("none", 0),
        Fault::Reject => ("reject", 0),
        Fault::Silence => ("silence", 0),
        Fault::LateAck { delay_us } => ("late_ack", delay_us),
    }
}

pub(crate) fn encode(state: &OpenState) -> String {
    let side = match state.side {
        TradeSide::Long => "long",
        TradeSide::Short => "short",
    };
    let (fault, delay_us) = fault_words(state.fault);
    let mut words = vec![side.to_owned(), fault.to_owned()];
    let whole = [
        delay_us,
        u64::from(state.protection_confirmed),
        u64::from(state.counterfactual),
        state.opened_at_us,
        state.last_seen_us,
        state.held_blind_us,
        state.unprotected_us,
    ];
    words.extend(whole.iter().map(u64::to_string));
    words.extend(
        numbers(state)
            .iter()
            .map(|value| format!("{:016x}", value.to_bits())),
    );
    words.join(" ")
}

pub(crate) fn decode(text: &str) -> Result<OpenState, RecordError> {
    let mut words = text.split(' ');
    let mut word = |name| words.next().ok_or(RecordError::Malformed(name));
    let side = match word("side")? {
        "long" => TradeSide::Long,
        _ => TradeSide::Short,
    };
    let fault = word("fault")?;
    let mut whole = [0_u64; 7];
    for value in &mut whole {
        *value = word("whole number")?
            .parse()
            .map_err(|_| RecordError::Malformed("whole number"))?;
    }
    let mut real = [0.0_f64; 11];
    for value in &mut real {
        let bits = u64::from_str_radix(word("real number")?, 16);
        *value = f64::from_bits(bits.map_err(|_| RecordError::Malformed("real number"))?);
    }
    let fault = match fault {
        "reject" => Fault::Reject,
        "silence" => Fault::Silence,
        "late_ack" => Fault::LateAck { delay_us: whole[0] },
        _ => Fault::None,
    };
    Ok(OpenState {
        side,
        quantity: real[0],
        midpoint: real[1],
        spread_bps: real[2],
        target_distance_bps: real[3],
        stop_distance_bps: real[4],
        opened_at_us: whole[3],
        last_seen_us: whole[4],
        buy_impact_quote: real[5],
        sell_impact_quote: real[6],
        protection_confirmed: whole[1] == 1,
        counterfactual: whole[2] == 1,
        fault,
        entry_half_spread_quote: real[7],
        entry_impact_quote: real[8],
        max_favorable_bps: real[9],
        max_adverse_bps: real[10],
        held_blind_us: whole[5],
        unprotected_us: whole[6],
    })
}
