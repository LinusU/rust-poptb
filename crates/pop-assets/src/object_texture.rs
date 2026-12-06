//! Object textures: `data/BL320-?.DAT`, one per landscape style.
//!
//! 256 tiles of 32x32 palette indices, stored as an image 256 pixels wide
//! (eight tiles per row). Model faces name a tile and give texel
//! coordinates within it. The colours come from the style's own palette,
//! which is how the same hut looks at home in every world.

use crate::{GameDir, Result, format_err};

pub const TILE_SIZE: usize = 32;
pub const TILE_COUNT: usize = 256;
const TILES_PER_ROW: usize = 8;

#[derive(Debug, Clone)]
pub struct ObjectTextures {
    data: Vec<u8>,
}

impl ObjectTextures {
    pub fn load(game: &GameDir, style: u8) -> Result<Self> {
        let c = char::from_digit(style as u32, 36)
            .ok_or_else(|| format_err("object textures", format!("style {style} out of range")))?;
        let data = game.read(&format!("data/bl320-{c}.dat"))?;
        if data.len() < TILE_COUNT * TILE_SIZE * TILE_SIZE {
            return Err(format_err(format!("object textures {c}"), "file too short"));
        }
        Ok(Self { data })
    }

    /// Palette index of one texel of a tile.
    pub fn texel(&self, tile: usize, x: usize, y: usize) -> u8 {
        let (col, row) = (tile % TILES_PER_ROW, tile / TILES_PER_ROW);
        self.data[(row * TILE_SIZE + y) * TILES_PER_ROW * TILE_SIZE + col * TILE_SIZE + x]
    }
}
