//! Models that move by turning from one shape to the next
//! (`objects/morph0-N.dat`, read at `0x40c850` into `0x87cc08`): 25 rows
//! of `0x170` bytes, each the model it starts as (an `i32`, -1 for none),
//! how many shapes it goes through, the shapes, and how many frames each
//! is turned to over (`i32`s at `0x58`). The game reckons from these at
//! load where each shape's frames start and end (`0x40ce30`): the first
//! from 0, each next from one past the last's end, each ending its count
//! of frames after it starts.

use crate::{GameDir, Result};

const ROW: usize = 0x170;
const COUNTS_AT: usize = 0x58;

/// One model that moves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Morph {
    /// The model it starts as.
    pub model: u16,
    /// Where each shape's frames start, and the last frame of all.
    pub starts: Vec<u16>,
    pub last: u16,
}

/// The models that move, of a bank.
#[derive(Debug, Clone, Default)]
pub struct Morphs(pub Vec<Morph>);

impl Morphs {
    /// The bank a level uses, as its models are found
    /// ([`crate::object3d::ModelBank::load_for_level`]).
    pub fn load_for_level(game: &GameDir, bank: u8) -> Result<Self> {
        let has_file = game.exists(&format!("objects/objs0-{bank}.dat")) && bank != 1;
        let bank = if has_file { bank } else { 0 };
        Ok(Self::parse(
            &game.read(&format!("objects/morph0-{bank}.dat"))?,
        ))
    }

    pub fn parse(file: &[u8]) -> Self {
        let int = |row: &[u8], at: usize| {
            i32::from_le_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]])
        };
        let mut morphs = Vec::new();
        for row in file.chunks_exact(ROW) {
            let model = int(row, 0);
            let count = int(row, 4).clamp(0, 20) as usize;
            if model < 0 || count == 0 {
                continue;
            }
            let (mut starts, mut last) = (Vec::new(), 0u16);
            for shape in 0..count {
                let frames = int(row, COUNTS_AT + 4 * shape) as u16;
                let start = if shape == 0 { 0 } else { last + 1 };
                starts.push(start);
                last = start + frames;
            }
            morphs.push(Morph {
                model: model as u16,
                starts,
                last,
            });
        }
        Self(morphs)
    }

    /// The one starting as a model.
    pub fn of(&self, model: u16) -> Option<&Morph> {
        self.0.iter().find(|morph| morph.model == model)
    }
}
