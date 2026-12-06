//! Getting hold of the user's own copy of the game.
//!
//! The supported way to supply the game is the GOG offline installer
//! (`setup_populous_the_beginning_*.exe`). It is an Inno Setup archive, which
//! we unpack with the `innoextract` command line tool into a cache directory.
//! An already-installed game directory works too.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Error, GameDir, Result};

/// Resolves whatever the user handed us into a usable [`GameDir`].
///
/// * A directory is used as-is.
/// * A GOG installer `.exe` is extracted into `cache_dir` (once) and that is
///   used.
pub fn locate(source: &Path, cache_dir: &Path) -> Result<GameDir> {
    if source.is_dir() {
        return GameDir::open(source);
    }
    if !source.is_file() {
        return Err(Error::Install(format!(
            "{} is neither a game directory nor a GOG installer",
            source.display()
        )));
    }
    if let Ok(dir) = GameDir::open(cache_dir) {
        return Ok(dir);
    }
    extract_gog_installer(source, cache_dir)?;
    GameDir::open(cache_dir)
}

/// Unpacks a GOG installer with `innoextract`.
pub fn extract_gog_installer(installer: &Path, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest).map_err(|source| Error::Io {
        path: dest.to_path_buf(),
        source,
    })?;
    let status = Command::new("innoextract")
        .arg("--silent")
        .arg("--output-dir")
        .arg(dest)
        .arg(installer)
        .status()
        .map_err(|e| {
            Error::Install(format!(
                "could not run `innoextract` ({e}). Install it first, e.g. \
                 `brew install innoextract` or `apt install innoextract`."
            ))
        })?;
    if !status.success() {
        return Err(Error::Install(format!(
            "innoextract failed on {} ({status})",
            installer.display()
        )));
    }
    Ok(())
}

/// Where extracted game data lives when the user does not say otherwise.
pub fn default_cache_dir() -> PathBuf {
    PathBuf::from("gamedata")
}
