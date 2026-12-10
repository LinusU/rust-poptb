//! The game's balance file, `levels/constant.dat`.
//!
//! It is a text file of lines `P3CONST_NAME = number # remark`, lightly
//! scrambled: every byte has all its bits flipped but one, and which one
//! goes round with the byte's place in the file. The game starts from
//! numbers built into it and takes from this file the ones it names, so a
//! number not found here keeps its built-in value.

use std::collections::HashMap;

use crate::executable::Executable;
use crate::{GameDir, Result};

const FILE: &str = "levels/constant.dat";
const PREFIX: &str = "P3CONST_";

/// The game's table of the names it takes from the file (`0x5aa5f0`,
/// read by `0x49c1a0`): a row of `0x1f` bytes for each, the name (at
/// most `0x19` bytes with its nul), how many bytes its number has (1, 2
/// or 4, at `0x19`), and where the number is kept (at `0x1b`), built in
/// before the file is read. A row with no name ends it.
const NAMES_AT: u32 = 0x5aa5f0;
const NAME_ROW: u32 = 0x1f;
const NAME_LONGEST: usize = 0x19;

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

    /// Every number the game takes from the file and the file does not
    /// name is the one built into the game, from its table of names.
    pub fn fill_in(&mut self, exe: &Executable) {
        let mut row = NAMES_AT;
        while let Some(bytes) = exe.bytes::<{ NAME_ROW as usize }>(row) {
            if bytes[0] == 0 {
                break;
            }
            let name = &bytes[..NAME_LONGEST];
            let name = &name[..name.iter().position(|&b| b == 0).unwrap_or(NAME_LONGEST)];
            let at = u32::from_le_bytes([bytes[0x1b], bytes[0x1c], bytes[0x1d], bytes[0x1e]]);
            let value = match bytes[0x19] {
                1 => exe.bytes::<1>(at).map(|[b]| b as i64),
                2 => exe.bytes::<2>(at).map(|b| i16::from_le_bytes(b) as i64),
                4 => exe.bytes::<4>(at).map(|b| i32::from_le_bytes(b) as i64),
                _ => None,
            };
            if let Some(value) = value {
                self.values
                    .entry(String::from_utf8_lossy(name).into_owned())
                    .or_insert(value);
            }
            row += NAME_ROW;
        }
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
