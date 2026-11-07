use crate::{FailureCode, SettingsRepository, SettingsSnapshot};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct FileSettingsRepository {
    path: PathBuf,
}

impl FileSettingsRepository {
    #[must_use]
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
        }
    }
}

impl SettingsRepository for FileSettingsRepository {
    fn load_latest(&self) -> Result<Option<SettingsSnapshot>, FailureCode> {
        match fs::read_to_string(&self.path) {
            Ok(serialized) => SettingsSnapshot::deserialize(&serialized)
                .map(Some)
                .map_err(|e| e.failure_code()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(FailureCode::PersistenceDegraded),
        }
    }
    fn save(&self, snapshot: &SettingsSnapshot) -> Result<(), FailureCode> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|_| FailureCode::PersistenceDegraded)?;
        }
        let temporary = self.path.with_extension("tmp");
        fs::write(&temporary, snapshot.serialize())
            .map_err(|_| FailureCode::PersistenceDegraded)?;
        fs::rename(&temporary, &self.path).map_err(|_| FailureCode::PersistenceDegraded)
    }
}
