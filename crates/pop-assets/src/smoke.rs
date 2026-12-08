//! `data/smoke.txt`: where the smoke rises from the buildings of the
//! tribes but blue, as an offset from where it rises from blue's, for each
//! building and each way it faces. The original also puts the one on
//! watch in a guard tower by it (`0x404540`).
//!
//! It is text, a line `SMOKE building facing x y z` each, `#` beginning a
//! remark; the original reads it at `0x404640`.

use std::collections::HashMap;

use crate::{GameDir, Result};

const FILE: &str = "data/smoke.txt";

/// The offsets by building (0 to 29, the original's own numbering of
/// those that have one) and facing (0 to 3), each `(x, y, z)` as the file
/// gives it.
#[derive(Debug, Clone, Default)]
pub struct SmokeOffsets(HashMap<(u8, u8), (i16, i16, i16)>);

impl SmokeOffsets {
    pub fn load(game: &GameDir) -> Result<Self> {
        Ok(Self::parse(&String::from_utf8_lossy(&game.read(FILE)?)))
    }

    pub fn parse(text: &str) -> Self {
        let mut offsets = HashMap::new();
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("");
            let mut words = line.split_whitespace();
            if words.next() != Some("SMOKE") {
                continue;
            }
            let numbers: Vec<i64> = words.filter_map(|word| word.parse().ok()).collect();
            if let [building, facing, x, y, z] = numbers[..] {
                offsets.insert(
                    (building as u8, facing as u8),
                    (x as i16, y as i16, z as i16),
                );
            }
        }
        Self(offsets)
    }

    pub fn get(&self, building: u8, facing: u8) -> Option<(i16, i16, i16)> {
        self.0.get(&(building, facing)).copied()
    }
}
