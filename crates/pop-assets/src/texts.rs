//! The game's texts in one language, `language/langNN.dat`: UTF-16
//! strings one after another, each ending in a nul, which the game finds
//! by their place in the file.

use crate::{GameDir, Result};

/// The English texts.
const ENGLISH: &str = "language/lang00.dat";

/// The texts of the game, by number.
#[derive(Debug, Clone, Default)]
pub struct Texts {
    texts: Vec<String>,
}

impl Texts {
    pub fn load(game: &GameDir) -> Result<Self> {
        Ok(Self::parse(&game.read(ENGLISH)?))
    }

    pub fn parse(bytes: &[u8]) -> Self {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let texts = units
            .split(|&unit| unit == 0)
            .map(String::from_utf16_lossy)
            .collect();
        Self { texts }
    }

    /// The text of a number, if there is one.
    pub fn get(&self, number: u16) -> Option<&str> {
        self.texts.get(number as usize).map(String::as_str)
    }
}
