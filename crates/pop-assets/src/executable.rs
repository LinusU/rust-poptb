//! The game's executable, for the tables in its data that no game file
//! holds. They are read from the user's own copy, never copied into ours.
//!
//! The executable is a 32-bit Windows (PE) image: its sections say where
//! in the file each part of memory comes from, so an address the original
//! reads is found by the section it falls in. What a section's memory has
//! past what its file holds is zero.

use crate::game_dir::GameDir;
use crate::{Result, format_err};

/// The name of the executable in the game's directory.
const NAME: &str = "d3dpoptb.exe";

/// The SHA-256 of the build whose tables we know where to find (GOG
/// 1.02): another build may have them elsewhere, so it is not read.
const SHA256: &str = "815ba8a550f571c38b602cf3386f65aab942667a4a2d9c7096b3660deac2eacd";

/// A section: where its memory starts (relative to the image's base), how
/// much there is of it, and where its bytes are in the file and how many.
#[derive(Debug, Clone, Copy)]
struct Section {
    start: u32,
    size: u32,
    file_at: u32,
    file_size: u32,
}

/// The executable, as its memory is when it is loaded.
#[derive(Debug, Clone)]
pub struct Executable {
    bytes: Vec<u8>,
    base: u32,
    sections: Vec<Section>,
}

impl Executable {
    /// Reads the executable from the top of the game's directory.
    pub fn load(game: &GameDir) -> Result<Self> {
        let path = std::fs::read_dir(game.root())
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .find(|entry| entry.file_name().to_string_lossy().to_lowercase() == NAME)
            .map(|entry| entry.path())
            .ok_or_else(|| crate::Error::Missing(NAME.to_string()))?;
        let bytes = std::fs::read(&path).map_err(|source| crate::Error::Io {
            path: path.clone(),
            source,
        })?;
        let found = crate::sha256::hex(&crate::sha256::digest(&bytes));
        if found != SHA256 {
            return Err(format_err(
                NAME,
                format!("not the build whose tables are known (SHA-256 {found})"),
            ));
        }
        Self::parse(bytes)
    }

    fn parse(bytes: Vec<u8>) -> Result<Self> {
        let bad = |detail: &str| format_err(NAME, detail);
        let u16_at = |at: usize| {
            bytes
                .get(at..at + 2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .ok_or_else(|| bad("too short"))
        };
        let u32_at = |at: usize| {
            bytes
                .get(at..at + 4)
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .ok_or_else(|| bad("too short"))
        };
        let header = u32_at(0x3c)? as usize;
        if bytes.get(header..header + 4) != Some(b"PE\0\0") {
            return Err(bad("not a PE image"));
        }
        let count = u16_at(header + 6)? as usize;
        let optional = u16_at(header + 20)? as usize;
        let base = u32_at(header + 24 + 28)?;
        let mut sections = Vec::with_capacity(count);
        for index in 0..count {
            let at = header + 24 + optional + 40 * index;
            sections.push(Section {
                size: u32_at(at + 8)?,
                start: u32_at(at + 12)?,
                file_size: u32_at(at + 16)?,
                file_at: u32_at(at + 20)?,
            });
        }
        Ok(Self {
            bytes,
            base,
            sections,
        })
    }

    /// The `N` bytes at an address in the loaded image, or `None` if they
    /// are not all in one section.
    pub fn bytes<const N: usize>(&self, address: u32) -> Option<[u8; N]> {
        let at = address.checked_sub(self.base)?;
        let section = self
            .sections
            .iter()
            .find(|s| at >= s.start && at + N as u32 <= s.start + s.size)?;
        let mut out = [0; N];
        for (index, byte) in out.iter_mut().enumerate() {
            let offset = at - section.start + index as u32;
            if offset < section.file_size {
                *byte = *self.bytes.get((section.file_at + offset) as usize)?;
            }
        }
        Some(out)
    }

    /// The little-endian 16-bit numbers at an address.
    pub fn u16s<const N: usize>(&self, address: u32) -> Option<[u16; N]> {
        let mut out = [0; N];
        for (index, value) in out.iter_mut().enumerate() {
            *value = u16::from_le_bytes(self.bytes(address + 2 * index as u32)?);
        }
        Some(out)
    }
}
