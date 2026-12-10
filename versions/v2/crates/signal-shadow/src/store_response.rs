//! Restores the response curves from the persisted returns (adapter).
use crate::{Algorithm, CandidateStore, ExitLab};

impl CandidateStore {
    /// Replays every persisted response return into its curve. A horizon
    /// the current settings no longer have is left out.
    pub(crate) fn restore_responses(&self, lab: &mut ExitLab) -> rusqlite::Result<usize> {
        let horizons = lab.horizons();
        let mut statement = self.connection.prepare(
            "SELECT c.algorithm, r.horizon_secs, r.return_bps
             FROM signal_response r JOIN signal_candidate c ON c.candidate_id = r.candidate_id",
        )?;
        let mut rows = statement.query([])?;
        let mut restored = 0;
        while let Some(row) = rows.next()? {
            let algorithm: String = row.get(0)?;
            let horizon_secs: i64 = row.get(1)?;
            let index = horizons.0.iter().position(|h| *h as i64 == horizon_secs);
            if let (Some(algorithm), Some(index)) = (Algorithm::parse(&algorithm), index) {
                lab.restore_response(algorithm, index, row.get(2)?);
                restored += 1;
            }
        }
        Ok(restored)
    }
}
