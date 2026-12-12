//! The report of a folder, and what it leaves in it.
use crate::report;

#[test]
fn a_folder_without_logs_is_reported_as_such_and_nothing_is_created_in_it() {
    let folder = std::env::temp_dir().join(format!("flow-report-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    assert!(report(&folder).is_err());
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("status.json"), "{\"live\":{}}\n").unwrap();
    let text = report(&folder).unwrap();
    assert!(text.contains("{\"live\":{}}"), "{text}");
    assert_eq!(text.matches("not available").count(), 2, "{text}");
    // Only the status file written above is there.
    let files: Vec<_> = std::fs::read_dir(&folder).unwrap().collect();
    assert_eq!(files.len(), 1);
    // Settings that do not validate stop the report with their reason.
    std::fs::write(folder.join("operation.settings"), "history.memory_us = 1\n").unwrap();
    assert!(report(&folder).unwrap_err().contains("operation.settings"));
    std::fs::remove_dir_all(&folder).unwrap();
}
