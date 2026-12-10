//! Owned off-path files; producers never call or await this adapter.
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};
pub const MAX_STUDY_DISK_BYTES: usize = 16 * 1024 * 1024;
pub struct StudySink {
    root: PathBuf,
    append_bytes: usize,
    status_bytes: usize,
    limit: usize,
}
impl StudySink {
    pub fn new(root: &Path, limit: usize) -> io::Result<Self> {
        if limit == 0 || limit > MAX_STUDY_DISK_BYTES {
            return Err(io::Error::other("STUDY_DISK_BUDGET"));
        }
        if root
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
        {
            return Err(io::Error::other("STUDY_SYMLINK"));
        }
        fs::create_dir_all(root)?;
        if fs::read_dir(root)?.next().is_some() {
            return Err(io::Error::other("STUDY_DIRECTORY_NOT_EMPTY"));
        }
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join("claimed"))?;
        Ok(Self {
            root: root.into(),
            append_bytes: 0,
            status_bytes: 0,
            limit,
        })
    }
    fn budget(&self, extra: usize) -> io::Result<()> {
        if extra > 1024 * 1024
            || self
                .append_bytes
                .saturating_add(self.status_bytes)
                .saturating_add(extra)
                > self.limit
        {
            return Err(io::Error::other("STUDY_DISK_BUDGET"));
        }
        Ok(())
    }
    pub fn append(&mut self, table: &'static str, bytes: &[u8]) -> io::Result<()> {
        if !matches!(
            table,
            "origins.jsonl" | "labels.jsonl" | "models.jsonl" | "header.json" | "failure.json"
        ) {
            return Err(io::Error::other("STUDY_TABLE"));
        }
        self.budget(bytes.len() + 1)?;
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.root.join(table))?;
        f.write_all(bytes)?;
        f.write_all(b"\n")?;
        self.append_bytes += bytes.len() + 1;
        Ok(())
    }
    pub fn status(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.budget(bytes.len())?;
        let tmp = self.root.join("status.tmp");
        let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(bytes)?;
        drop(f);
        fs::rename(tmp, self.root.join("status.json"))?;
        self.status_bytes = bytes.len();
        Ok(())
    }
    pub fn seal(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.budget(bytes.len())?;
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.root.join("report.json"))?;
        f.write_all(bytes)?;
        f.sync_all()?;
        self.append_bytes += bytes.len();
        Ok(())
    }
    pub fn requested_disk_bytes(&self) -> usize {
        self.append_bytes + self.status_bytes
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn directory(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("unicorm-622-sink-{name}-{}", std::process::id()))
    }
    #[test]
    fn live_sink_refuses_a_second_owner_and_out_of_budget_write() {
        let p = directory("budget");
        let mut s = StudySink::new(&p, 16).unwrap();
        assert!(StudySink::new(&p, 16).is_err());
        s.append("origins.jsonl", b"123456789").unwrap();
        assert!(s.append("origins.jsonl", b"123456789").is_err());
        assert_eq!(fs::read(p.join("origins.jsonl")).unwrap(), b"123456789\n");
        fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn live_sink_persists_the_terminal_failure_receipt() {
        let p = directory("failure");
        let mut s = StudySink::new(&p, 64).unwrap();
        s.append("failure.json", b"{\"outcome\":\"X\"}").unwrap();
        assert_eq!(
            fs::read(p.join("failure.json")).unwrap(),
            b"{\"outcome\":\"X\"}\n"
        );
        assert!(s.append("other.json", b"{}").is_err());
        fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn live_sink_status_replacement_does_not_accumulate_unbounded_history() {
        let p = directory("status");
        let mut s = StudySink::new(&p, 32).unwrap();
        for _ in 0..100 {
            s.status(b"current").unwrap();
        }
        assert_eq!(s.requested_disk_bytes(), 7);
        assert_eq!(fs::read_dir(&p).unwrap().count(), 2);
        s.seal(b"finished").unwrap();
        assert!(s.seal(b"again").is_err());
        fs::remove_dir_all(p).unwrap();
    }
}

#[cfg(test)]
mod existing_directory {
    use super::*;
    #[test]
    fn live_sink_refuses_to_adopt_unrelated_existing_files() {
        let p =
            std::env::temp_dir().join(format!("unicorm-622-sink-foreign-{}", std::process::id()));
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join("unrelated"), b"preserve").unwrap();
        assert!(StudySink::new(&p, 16).is_err());
        assert_eq!(fs::read(p.join("unrelated")).unwrap(), b"preserve");
        fs::remove_dir_all(p).unwrap();
    }
}
