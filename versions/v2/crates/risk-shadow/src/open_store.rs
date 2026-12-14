//! Persistence of the single open shadow position (restart recovery).
use crate::{InjectedFault, Store};
use rusqlite::{OptionalExtension, params};
use v2_risk_contracts::TradeSide;
use v2_risk_simulation::{Fault, OpenState};

/// The ten real-valued fields, in a fixed order. Stored as hexadecimal bit
/// patterns so every value, an unknown (NaN) impact included, is restored
/// exactly; a rounded input could rebuild a different plan.
fn numbers(s: &OpenState) -> [f64; 10] {
    [
        s.quantity,
        s.midpoint,
        s.spread_bps,
        s.target_distance_bps,
        s.stop_distance_bps,
        s.buy_impact_quote,
        s.sell_impact_quote,
        s.entry_half_spread_quote,
        s.entry_impact_quote,
        s.max_favorable_bps,
    ]
}

fn encode(s: &OpenState) -> String {
    let mut values: Vec<f64> = numbers(s).to_vec();
    values.push(s.max_adverse_bps);
    let words: Vec<String> = values
        .iter()
        .map(|v| format!("{:016x}", v.to_bits()))
        .collect();
    words.join(" ")
}

fn decode(text: &str) -> Option<[f64; 11]> {
    let mut values = [0.0; 11];
    let mut words = text.split(' ');
    for value in &mut values {
        *value = f64::from_bits(u64::from_str_radix(words.next()?, 16).ok()?);
    }
    words.next().is_none().then_some(values)
}

fn venue_name(fault: Fault) -> &'static str {
    match fault {
        Fault::Reject => "Reject",
        Fault::Silence => "Silence",
        // A late acknowledgement is not injected live; it restores as none.
        Fault::None | Fault::LateAck { .. } => "None",
    }
}

impl Store {
    /// Writes the open position; the previous row is replaced.
    pub fn save_open(&self, state: &OpenState, fault: InjectedFault) -> rusqlite::Result<()> {
        self.connection.execute(
            "INSERT OR REPLACE INTO shadow_open (slot, side, injected_fault, venue_fault,
               protection_confirmed, counterfactual, opened_at_us, last_seen_us, held_blind_us,
               unprotected_us, numbers) VALUES (1,?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                format!("{:?}", state.side),
                fault.name(),
                venue_name(state.fault),
                state.protection_confirmed,
                state.counterfactual,
                state.opened_at_us as i64,
                state.last_seen_us as i64,
                state.held_blind_us as i64,
                state.unprotected_us as i64,
                encode(state),
            ],
        )?;
        Ok(())
    }
    /// The position a previous process left open, if any. A row that cannot
    /// be decoded is an error, never a silently dropped position.
    pub fn load_open(&self) -> rusqlite::Result<Option<(OpenState, InjectedFault)>> {
        let row = self
            .connection
            .query_row(
                "SELECT side, injected_fault, venue_fault, protection_confirmed, counterfactual,
                   opened_at_us, last_seen_us, held_blind_us, unprotected_us, numbers
                 FROM shadow_open WHERE slot = 1",
                [],
                |row| {
                    let text: String = row.get(9)?;
                    let n = decode(&text).ok_or(rusqlite::Error::InvalidQuery)?;
                    let state = OpenState {
                        side: match row.get::<_, String>(0)?.as_str() {
                            "Long" => TradeSide::Long,
                            _ => TradeSide::Short,
                        },
                        quantity: n[0],
                        midpoint: n[1],
                        spread_bps: n[2],
                        target_distance_bps: n[3],
                        stop_distance_bps: n[4],
                        opened_at_us: row.get::<_, i64>(5)? as u64,
                        last_seen_us: row.get::<_, i64>(6)? as u64,
                        buy_impact_quote: n[5],
                        sell_impact_quote: n[6],
                        protection_confirmed: row.get(3)?,
                        counterfactual: row.get(4)?,
                        fault: match row.get::<_, String>(2)?.as_str() {
                            "Reject" => Fault::Reject,
                            "Silence" => Fault::Silence,
                            _ => Fault::None,
                        },
                        entry_half_spread_quote: n[7],
                        entry_impact_quote: n[8],
                        max_favorable_bps: n[9],
                        max_adverse_bps: n[10],
                        held_blind_us: row.get::<_, i64>(7)? as u64,
                        unprotected_us: row.get::<_, i64>(8)? as u64,
                    };
                    Ok((state, InjectedFault::parse(&row.get::<_, String>(1)?)))
                },
            )
            .optional()?;
        Ok(row)
    }
    /// Removes the open position once it is closed.
    pub fn clear_open(&self) -> rusqlite::Result<()> {
        self.connection.execute("DELETE FROM shadow_open", [])?;
        Ok(())
    }
}
