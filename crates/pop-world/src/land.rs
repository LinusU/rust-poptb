//! The deformable landscape.

use crate::{MAP_SIZE, WorldPos};

/// Ground heights on the wrapping 128x128 grid. Height zero is sea level;
/// there is no terrain below it.
///
/// Every mutation bumps [`Land::revision`], which is how observers (the
/// renderer, path finding caches...) learn that they are out of date without
/// the simulation knowing they exist.
#[derive(Debug, Clone)]
pub struct Land {
    heights: Vec<u16>,
    /// Per cell, whether it is folded along the line between its x+1 and its
    /// z+1 corner rather than between the other two.
    folds: Vec<bool>,
    revision: u64,
}

impl Land {
    /// The land of a level, set up the way the original does it on loading.
    pub fn from_heights(heights: Vec<u16>) -> Self {
        assert_eq!(heights.len(), MAP_SIZE * MAP_SIZE);
        let mut land = Self {
            heights,
            folds: vec![false; MAP_SIZE * MAP_SIZE],
            revision: 1,
        };
        for z in 0..MAP_SIZE as i32 {
            for x in 0..MAP_SIZE as i32 {
                land.folds[index(x, z)] = land.fold_of(x, z);
            }
        }
        land.lift_inland_points();
        land
    }

    /// Land that is taken as it is, with the way each cell is folded given
    /// rather than worked out. For holding the original's land up to ours.
    pub fn from_parts(heights: Vec<u16>, folds: Vec<bool>) -> Self {
        assert_eq!(heights.len(), MAP_SIZE * MAP_SIZE);
        assert_eq!(folds.len(), MAP_SIZE * MAP_SIZE);
        Self {
            heights,
            folds,
            revision: 1,
        }
    }

    /// Whether a cell is folded along the line between its x+1 and its z+1
    /// corner.
    pub fn fold(&self, cx: i32, cz: i32) -> bool {
        self.folds[index(cx, cz)]
    }

    /// A square of four grid points is two triangles, and which two is
    /// decided by the corner that is furthest from the average height: it
    /// gets a triangle of its own.
    fn fold_of(&self, x: i32, z: i32) -> bool {
        let corners = [
            self.height(x, z) as i32,
            self.height(x, z + 1) as i32,
            self.height(x + 1, z) as i32,
            self.height(x + 1, z + 1) as i32,
        ];
        let average = corners.iter().sum::<i32>() >> 2;
        let apart = corners.map(|height| (average - height).abs());
        let most = apart.into_iter().max().unwrap_or(0);
        apart[0] == most || apart[3] == most
    }

    /// Points at sea level that are surrounded by land are not sea: the
    /// original lifts them one step, which is what keeps a hollow from
    /// being taken for water.
    fn lift_inland_points(&mut self) {
        let around =
            |x: i32, z: i32| (-1..=1).flat_map(move |dz| (-1..=1).map(move |dx| (x + dx, z + dz)));
        let near_land: Vec<bool> = (0..MAP_SIZE as i32)
            .flat_map(|z| (0..MAP_SIZE as i32).map(move |x| (x, z)))
            .map(|(x, z)| around(x, z).any(|(x, z)| self.height(x, z) != 0))
            .collect();
        for z in 0..MAP_SIZE as i32 {
            for x in 0..MAP_SIZE as i32 {
                if self.height(x, z) == 0 && around(x, z).all(|(x, z)| near_land[index(x, z)]) {
                    self.heights[index(x, z)] = 1;
                }
            }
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
        self.heights[index(x, z)]
    }

    pub fn set_height(&mut self, x: i32, z: i32, height: u16) {
        self.heights[index(x, z)] = height;
        for (cx, cz) in [(x - 1, z - 1), (x, z - 1), (x - 1, z), (x, z)] {
            self.folds[index(cx, cz)] = self.fold_of(cx, cz);
        }
        self.revision += 1;
    }

    /// Ground height under a position, as the original works it out: on the
    /// triangle of the cell that the position is over, in steps of two
    /// units, rounding each slope down. That rounding can put a spot on
    /// nearly flat ground a step below sea level.
    pub fn height_at(&self, pos: WorldPos) -> i16 {
        let (cx, cz) = ((pos.x >> 9) as i32, (pos.z >> 9) as i32);
        let (fx, fz) = (((pos.x & 0x1fe) >> 1) as i32, ((pos.z & 0x1fe) >> 1) as i32);
        let h00 = self.height(cx, cz) as i32;
        let h10 = self.height(cx + 1, cz) as i32;
        let h01 = self.height(cx, cz + 1) as i32;
        let h11 = self.height(cx + 1, cz + 1) as i32;
        let along = |rise: i32, part: i32| (rise * part) >> 8;
        let height = if self.folds[index(cx, cz)] {
            if fx + fz >= 256 {
                h11 + along(h10 - h11, 256 - fz) + along(h01 - h11, 256 - fx)
            } else {
                h00 + along(h10 - h00, fx) + along(h01 - h00, fz)
            }
        } else if fx <= fz {
            h00 + along(h11 - h01, fx) + along(h01 - h00, fz)
        } else {
            h00 + along(h11 - h10, fz) + along(h10 - h00, fx)
        };
        height as i16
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

/// Where a grid point or cell is in the row-major grids; coordinates wrap.
fn index(x: i32, z: i32) -> usize {
    let x = x.rem_euclid(MAP_SIZE as i32) as usize;
    let z = z.rem_euclid(MAP_SIZE as i32) as usize;
    z * MAP_SIZE + x
}
