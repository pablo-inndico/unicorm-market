//! The decision panel inside the console: where its run folder is and
//! how often it is read again. Reading is read-only and never sends a
//! command to the runtime.
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::decision_board::DecisionBoard;

/// How often the run folder is read again while the panel is shown.
const EVERY: Duration = Duration::from_secs(2);

/// The run folder and its newest board.
pub(crate) struct DecisionControls {
    folder: Option<PathBuf>,
    board: Result<DecisionBoard, String>,
    read_at: Option<Instant>,
}

impl Default for DecisionControls {
    fn default() -> Self {
        Self::at(run_folder())
    }
}

/// `V2_FLOW_RUN`, else the working directory when it holds a `status.json`.
fn run_folder() -> Option<PathBuf> {
    if let Some(folder) = std::env::var_os("V2_FLOW_RUN") {
        return Some(PathBuf::from(folder));
    }
    let here = std::env::current_dir().ok()?;
    here.join("status.json").is_file().then_some(here)
}

impl DecisionControls {
    pub(crate) fn at(folder: Option<PathBuf>) -> Self {
        Self {
            folder,
            board: Err("not read yet".into()),
            read_at: None,
        }
    }

    /// Whether a run folder was found, so the console can open on it.
    pub(crate) fn has_run(&self) -> bool {
        self.folder.is_some()
    }

    /// Reads the folder again when the last read is older than `EVERY`.
    pub(crate) fn refresh(&mut self) {
        if self.read_at.is_some_and(|at| at.elapsed() < EVERY) {
            return;
        }
        self.read_at = Some(Instant::now());
        let read = match &self.folder {
            Some(folder) => DecisionBoard::read(folder),
            None => Err("no run folder".into()),
        };
        // A status caught mid-write keeps the last board on screen.
        if read.is_ok() || self.board.is_err() {
            self.board = read;
        }
    }

    pub(crate) fn board(&self) -> Result<&DecisionBoard, &str> {
        self.board.as_ref().map_err(String::as_str)
    }
}
