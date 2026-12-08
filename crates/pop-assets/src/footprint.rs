//! Footprints: `objects/SHAPES.DAT`.
//!
//! The cells a building covers, for each way it can face. The file is a
//! table of 64 records of 48 bytes followed by the cells of every
//! footprint, a byte per cell.

use crate::reader::Reader;
use crate::{GameDir, Result, format_err};

const COUNT: usize = 64;
const RECORD_SIZE: usize = 48;

#[derive(Debug, Clone)]
pub struct Footprint {
    /// Cells along x.
    pub width: u8,
    /// Cells along z.
    pub depth: u8,
    /// The cell of the footprint that the building is placed by, in half
    /// cells (x, z) from its first.
    pub origin: (u8, u8),
    /// Where its builders gather, in front of its door, in steps of 64
    /// units from the corner of the footprint's first cell.
    pub front: (u8, u8),
    /// Where the wood for it is laid down, in the same steps.
    pub yard: (u8, u8),
    /// Three places (x, height, z) on the building, x and z in steps of 32
    /// units from the footprint's first cell and the height in steps of
    /// 16 (`0x404540`). The one on watch in a guard tower stands at the
    /// second.
    pub places: [(u8, u8, u8); 3],
    /// The three places (x, z) a hut's add-on can stand in, in steps of 32
    /// units from the footprint's first cell.
    pub add_ons: [(u8, u8); 3],
    /// Where it burns (x, size, z), x and z in steps of 32 units from the
    /// footprint's first cell; all three 0 for none (`0x1a`, read by
    /// `0x408840`).
    pub fires: [(u8, u8, u8); 6],
    /// `width * depth` bytes, row by row. Bit 1 is a cell the building
    /// covers, bit 2 one whose first corner is brought level for it, bit
    /// 4 one that has to be clear of trees, and bit `0x20` the cell before
    /// its door.
    pub cells: Vec<u8>,
    /// Where its cells start among those of every footprint.
    pub start: usize,
}

#[derive(Debug, Clone)]
pub struct Footprints {
    records: Vec<Footprint>,
    /// The cells of every footprint, one after another.
    cells: Vec<u8>,
}

impl Footprints {
    pub fn load(game: &GameDir) -> Result<Self> {
        Self::parse(&game.read("objects/shapes.dat")?)
    }

    pub fn parse(data: &[u8]) -> Result<Self> {
        let table = COUNT * RECORD_SIZE;
        if data.len() < table {
            return Err(format_err("footprints", "file too short"));
        }
        let cells = &data[table..];
        let mut footprints = Vec::with_capacity(COUNT);
        for record in data[..table].chunks_exact(RECORD_SIZE) {
            let mut r = Reader::new(record);
            let width = r.u8();
            let depth = r.u8();
            let origin = (r.u8(), r.u8());
            let front = (r.u8(), r.u8());
            let yard = (r.u8(), r.u8());
            let mut places = [(0, 0, 0); 3];
            for place in &mut places {
                *place = (r.u8(), r.u8(), r.u8());
            }
            let mut add_ons = [(0, 0); 3];
            for place in &mut add_ons {
                let x = r.u8();
                r.skip(1);
                *place = (x, r.u8());
            }
            let mut fires = [(0, 0, 0); 6];
            for fire in &mut fires {
                *fire = (r.u8(), r.u8(), r.u8());
            }
            let start = r.u32() as usize;
            let end = start + width as usize * depth as usize;
            if end > cells.len() {
                return Err(format_err("footprints", "cells out of range"));
            }
            footprints.push(Footprint {
                width,
                depth,
                origin,
                front,
                yard,
                places,
                add_ons,
                fires,
                cells: cells[start..end].to_vec(),
                start,
            });
        }
        Ok(Self {
            records: footprints,
            cells: cells.to_vec(),
        })
    }

    pub fn get(&self, index: usize) -> Option<&Footprint> {
        self.records.get(index)
    }

    /// A cell's byte as the original reads it, counted from the first
    /// cell of a footprint, row by row, with no care for where the
    /// footprint ends: past it are the next footprint's cells. 0 past the
    /// end of the file.
    pub fn byte(&self, footprint: &Footprint, offset: usize) -> u8 {
        self.cells
            .get(footprint.start + offset)
            .copied()
            .unwrap_or(0)
    }
}
