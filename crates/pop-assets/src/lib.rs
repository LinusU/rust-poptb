//! Readers for the original *Populous: The Beginning* data files.
//!
//! This crate knows nothing about rendering or simulation. It turns the
//! bytes shipped with the game into plain Rust data structures, and nothing
//! else. The game files themselves are never redistributed: users point us
//! at their own copy (see [`install`]).

pub mod anim;
pub mod constants;
pub mod executable;
pub mod footprint;
pub mod game_dir;
pub mod install;
pub mod land_style;
pub mod level;
pub mod morph;
pub mod object3d;
pub mod object_texture;
pub mod palette;
mod reader;
pub mod sha256;
pub mod smoke;
pub mod sound;
pub mod sprite;
pub mod texts;

pub use constants::Constants;
pub use game_dir::GameDir;
pub use texts::Texts;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
    #[error("game file not found: {0}")]
    Missing(String),
    #[error("{what}: {detail}")]
    Format { what: String, detail: String },
    #[error("{0}")]
    Install(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn format_err(what: impl Into<String>, detail: impl Into<String>) -> Error {
    Error::Format {
        what: what.into(),
        detail: detail.into(),
    }
}
