//! Access to an installed (or extracted) copy of the game.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::{Error, Result};

/// The sub-directories of the game we read from.
const SUBDIRS: &[&str] = &["data", "levels", "objects", "sound", "language"];

/// A game installation on disk.
///
/// The original shipped for a case-insensitive file system and its file
/// names are a wild mix of cases (`BL320-0.DAT`, `pal0-0.dat`, `Facs0-8.dat`),
/// so every lookup goes through a lower-cased index built once up front.
#[derive(Debug, Clone)]
pub struct GameDir {
    root: PathBuf,
    /// `"data/pal0-0.dat"` (lower case, forward slash) to the real path.
    index: HashMap<String, PathBuf>,
}

impl GameDir {
    /// Opens a game directory, checking that it looks like the real thing.
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        let mut index = HashMap::new();
        let top = std::fs::read_dir(&root).map_err(|source| Error::Io {
            path: root.clone(),
            source,
        })?;
        for entry in top.flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if !SUBDIRS.contains(&name.as_str()) || !entry.path().is_dir() {
                continue;
            }
            let Ok(files) = std::fs::read_dir(entry.path()) else {
                continue;
            };
            for file in files.flatten() {
                let file_name = file.file_name().to_string_lossy().to_lowercase();
                index.insert(format!("{name}/{file_name}"), file.path());
            }
        }
        let dir = Self { root, index };
        for required in [
            "data/pal0-0.dat",
            "levels/levl2001.dat",
            "objects/objs0-0.dat",
        ] {
            if !dir.exists(required) {
                return Err(Error::Missing(format!(
                    "{required} (is {} a Populous: The Beginning installation?)",
                    dir.root.display()
                )));
            }
        }
        Ok(dir)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn exists(&self, rel: &str) -> bool {
        self.index.contains_key(&rel.to_lowercase())
    }

    pub fn path(&self, rel: &str) -> Result<&Path> {
        self.index
            .get(&rel.to_lowercase())
            .map(PathBuf::as_path)
            .ok_or_else(|| Error::Missing(rel.to_string()))
    }

    pub fn read(&self, rel: &str) -> Result<Vec<u8>> {
        let path = self.path(rel)?;
        std::fs::read(path).map_err(|source| Error::Io {
            path: path.to_path_buf(),
            source,
        })
    }

    /// Every indexed file in `subdir`, as lower-case names.
    pub fn list(&self, subdir: &str) -> Vec<String> {
        let prefix = format!("{}/", subdir.to_lowercase());
        let mut names: Vec<String> = self
            .index
            .keys()
            .filter_map(|k| k.strip_prefix(&prefix).map(str::to_string))
            .collect();
        names.sort();
        names
    }
}
