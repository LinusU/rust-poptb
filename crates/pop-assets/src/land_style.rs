//! The 36 landscape styles.
//!
//! Each style is a set of tables, `?` being the style as a base-36 digit:
//!
//! * `pal0-?.dat`: the 256 colour palette.
//! * `bigf0-?.dat`: 1152 rows of 256 bytes. Row = (displaced) altitude,
//!   column = brightness from the sun and slope. The value picks a column of
//!   `cliff0`.
//! * `cliff0-?.dat`: 64 rows of 128 palette indices; row 0 is the pristine
//!   land, later rows fade towards damaged ground.
//! * `disp0-?.dat`: a 256x256 signed noise map which jitters the altitude row
//!   so the bands of colour are not perfectly horizontal.
//! * `sky0-?.dat`: the sky image, 512x512 palette indices.
//!
//! The original software renderer evaluated
//! `pal[cliff[bigf[altitude][brightness]]]` for every texel. We keep that as
//! the single source of truth for what a style *looks like* and derive modern
//! materials from it, see [`LandStyle::color`].

use crate::palette::Palette;
use crate::{GameDir, Result, format_err};

pub const STYLE_COUNT: u8 = 36;
/// Rows in `bigf0`.
pub const ALTITUDE_ROWS: usize = 1152;
/// The renderer lifted land this far up the table, so that the lowest rows
/// are reserved for the sea bed.
pub const LAND_ALTITUDE_BIAS: u16 = 150;
pub const WATER_ALTITUDE_BIAS: u16 = 75;
/// Width and height of the sky image.
pub const SKY_SIZE: usize = 512;
/// First of the palette entries the sky image counts from.
const SKY_PALETTE_BASE: u8 = 112;
/// Highest row reachable before noise displacement.
pub const MAX_ALTITUDE_ROW: u16 = 1024;

#[derive(Debug, Clone)]
pub struct LandStyle {
    pub index: u8,
    pub palette: Palette,
    bigf: Vec<u8>,
    cliff: Vec<u8>,
    pub disp: Vec<i8>,
    /// Sky image as palette indices, 512x512, if the style ships one.
    pub sky: Option<Vec<u8>>,
}

impl LandStyle {
    pub fn load(game: &GameDir, index: u8) -> Result<Self> {
        let c = char::from_digit(index as u32, 36)
            .ok_or_else(|| format_err("landscape style", format!("{index} out of range")))?;
        let palette = Palette::parse(&game.read(&format!("data/pal0-{c}.dat"))?)?;
        let bigf = game.read(&format!("data/bigf0-{c}.dat"))?;
        let cliff = game.read(&format!("data/cliff0-{c}.dat"))?;
        let disp = game.read(&format!("data/disp0-{c}.dat"))?;
        if bigf.len() < ALTITUDE_ROWS * 256 || cliff.len() < 128 || disp.len() < 65536 {
            return Err(format_err(
                format!("landscape style {c}"),
                "table has unexpected size",
            ));
        }
        let sky = game
            .read(&format!("data/sky0-{c}.dat"))
            .ok()
            .filter(|s| s.len() >= 512 * 512);
        Ok(Self {
            index,
            palette,
            bigf,
            cliff,
            disp: disp.into_iter().map(|b| b as i8).collect(),
            sky,
        })
    }

    /// Palette index the original renderer would draw for a point at table
    /// row `altitude_row` (0..1152) lit with `brightness` (0..=255, 128 being
    /// flat ground).
    pub fn palette_index(&self, altitude_row: usize, brightness: u8) -> u8 {
        let row = altitude_row.min(ALTITUDE_ROWS - 1);
        let column = self.bigf[row * 256 + brightness as usize] as usize;
        self.cliff[column & 0x7f]
    }

    /// RGB the original renderer would draw, see [`Self::palette_index`].
    pub fn color(&self, altitude_row: usize, brightness: u8) -> [u8; 3] {
        self.palette
            .rgb(self.palette_index(altitude_row, brightness))
    }

    /// The sky image as RGB, `SKY_SIZE` square. Its pixels count into a
    /// run of sky colours in the palette.
    pub fn sky_rgb(&self) -> Option<Vec<[u8; 3]>> {
        let sky = self.sky.as_ref()?;
        let pixels = &sky[..SKY_SIZE * SKY_SIZE];
        let offset = if pixels.iter().all(|&p| p < 16) {
            SKY_PALETTE_BASE
        } else {
            0
        };
        Some(
            pixels
                .iter()
                .map(|&p| self.palette.rgb(p.saturating_add(offset)))
                .collect(),
        )
    }

    /// The raw `cliff0` table: 64 rows of 128 palette indices.
    pub fn cliff_table(&self) -> &[u8] {
        &self.cliff
    }

    /// Table row for a ground height as stored in a level.
    pub fn altitude_row(height: u16, is_water: bool) -> usize {
        let bias = if is_water {
            WATER_ALTITUDE_BIAS
        } else {
            LAND_ALTITUDE_BIAS
        };
        (height.saturating_add(bias)).min(MAX_ALTITUDE_ROW) as usize
    }
}
