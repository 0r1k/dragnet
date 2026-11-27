//! Small JSON files in `~/.local/share/dragnet/` (or the platform's data
//! dir): starred jobs, opened jobs, filters and the last search.

use std::path::PathBuf;

use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct Store {
    dir: Option<PathBuf>,
}

impl Store {
    pub fn new() -> Self {
        Self {
            dir: dirs::data_dir().map(|d| d.join("dragnet")),
        }
    }

    /// A store that never touches the disk (tests, `--dump`).
    pub fn none() -> Self {
        Self { dir: None }
    }

    /// Missing or unreadable files give the default: a corrupt state file
    /// must never stop the app from starting.
    pub fn load<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        self.dir
            .as_ref()
            .and_then(|d| std::fs::read(d.join(name)).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save<T: Serialize + ?Sized>(&self, name: &str, value: &T) -> std::io::Result<()> {
        let Some(dir) = &self.dir else {
            return Ok(());
        };
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join(format!(".{name}.tmp"));
        std::fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
        std::fs::rename(tmp, dir.join(name))
    }
}
