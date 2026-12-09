//! The game's balance file, `levels/constant.dat`.
//!
//! It is a text file of lines `P3CONST_NAME = number # remark`, lightly
//! scrambled: every byte has all its bits flipped but one, and which one
//! goes round with the byte's place in the file. The game starts from
//! numbers built into it and takes from this file the ones it names, so a
//! number not found here keeps its built-in value.

use std::collections::HashMap;

use crate::{GameDir, Result};

const FILE: &str = "levels/constant.dat";
const PREFIX: &str = "P3CONST_";

/// The numbers of the balance file by name, without the `P3CONST_`.
#[derive(Debug, Clone, Default)]
pub struct Constants {
    values: HashMap<String, i64>,
}

impl Constants {
    pub fn load(game: &GameDir) -> Result<Self> {
        Ok(Self::parse(&game.read(FILE)?))
    }

    pub fn parse(scrambled: &[u8]) -> Self {
        let text: String = scrambled
            .iter()
            .enumerate()
            .map(|(place, &byte)| !(byte ^ (1 << ((place + 5) & 7))) as char)
            .collect();
        let mut values = HashMap::new();
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("");
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            let Some(name) = name.trim().strip_prefix(PREFIX) else {
                continue;
            };
            // A name given twice (`CONV_SPY`) is the first's: the game
            // looks for each of its names in the file and stops at the
            // first line that has it (`0x49c1a0`).
            if let Ok(value) = value.trim().parse() {
                values.entry(name.to_string()).or_insert(value);
            }
        }
        Self { values }
    }

    /// A number of the file, if the file names it.
    pub fn get(&self, name: &str) -> Option<i64> {
        self.values.get(name).copied()
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}
