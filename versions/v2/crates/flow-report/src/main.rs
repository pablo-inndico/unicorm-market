//! `v2-flow-report <run folder>`: prints the results of a measurement run.
//!
//! Read-only: the two logs are opened read-only and read in short steps,
//! the status and settings files are only read, and nothing is created in
//! the folder. Safe to run beside the process that writes the run.
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut arguments = std::env::args().skip(1);
    let (Some(folder), None) = (arguments.next(), arguments.next()) else {
        eprintln!("usage: v2-flow-report <run folder>");
        return ExitCode::from(2);
    };
    match v2_flow_report::report(Path::new(&folder)) {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(reason) => {
            eprintln!("v2-flow-report: {reason}");
            ExitCode::FAILURE
        }
    }
}
