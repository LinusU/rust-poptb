//! The deformable landscape.

use crate::{CELL_UNITS, MAP_SIZE, WorldPos};

/// Ground heights on the wrapping 128x128 grid. Height zero is sea level;
/// there is no terrain below it.
///
/// Every mutation bumps [`Land::revision`], which is how observers (the
/// renderer, path finding caches...) learn that they are out of date without
/// the simulation knowing they exist.
#[derive(Debug, Clone)]
pub struct Land {
    heights: Vec<u16>,
    revision: u64,
}

impl Land {
    pub fn from_heights(heights: Vec<u16>) -> Self {
        assert_eq!(heights.len(), MAP_SIZE * MAP_SIZE);
        Self {
            heights,
            revision: 1,
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Raw grid, row-major: `z * MAP_SIZE + x`.
    pub fn heights(&self) -> &[u16] {
        &self.heights
    }

    /// Height of a grid point; coordinates wrap.
    pub fn height(&self, x: i32, z: i32) -> u16 {
        let x = x.rem_euclid(MAP_SIZE as i32) as usize;
        let z = z.rem_euclid(MAP_SIZE as i32) as usize;
        self.heights[z * MAP_SIZE + x]
    }

    pub fn set_height(&mut self, x: i32, z: i32, height: u16) {
        let x = x.rem_euclid(MAP_SIZE as i32) as usize;
        let z = z.rem_euclid(MAP_SIZE as i32) as usize;
        self.heights[z * MAP_SIZE + x] = height;
        self.revision += 1;
    }

    /// Ground height under an arbitrary position, interpolated between the
    /// four surrounding grid points. Integer only, so it is deterministic.
    pub fn height_at(&self, pos: WorldPos) -> u16 {
        let cell = CELL_UNITS as i64;
        let (cx, cz) = (
            (pos.x as u32 / CELL_UNITS) as i32,
            (pos.z as u32 / CELL_UNITS) as i32,
        );
        let (fx, fz) = (
            (pos.x as u32 % CELL_UNITS) as i64,
            (pos.z as u32 % CELL_UNITS) as i64,
        );
        let h00 = self.height(cx, cz) as i64;
        let h10 = self.height(cx + 1, cz) as i64;
        let h01 = self.height(cx, cz + 1) as i64;
        let h11 = self.height(cx + 1, cz + 1) as i64;
        let top = h00 * (cell - fx) + h10 * fx;
        let bottom = h01 * (cell - fx) + h11 * fx;
        ((top * (cell - fz) + bottom * fz) / (cell * cell)) as u16
    }

    /// Whether all four corners of a cell are at sea level.
    pub fn is_water_cell(&self, cx: i32, cz: i32) -> bool {
        self.height(cx, cz) == 0
            && self.height(cx + 1, cz) == 0
            && self.height(cx, cz + 1) == 0
            && self.height(cx + 1, cz + 1) == 0
    }

    pub fn max_height(&self) -> u16 {
        self.heights.iter().copied().max().unwrap_or(0)
    }
}
