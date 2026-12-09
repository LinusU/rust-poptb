//! `PSFB` sprite banks (`HSPR0-0.DAT`, ...), and the effects bank
//! (`HFX20-0.DAT`), whose table is a file of its own.
//!
//! Header: `"PSFB"`, sprite count (`u32`), then per sprite `width: u16`,
//! `height: u16`, `offset: u32` (from the start of the file).
//!
//! Pixels are run-length coded row by row with signed control bytes:
//! `0` ends the row, a negative value skips that many transparent pixels and
//! a positive value `n` is followed by `n` literal palette indices.

use crate::reader::Reader;
use crate::{GameDir, Result, format_err};

#[derive(Debug, Clone, Copy)]
pub struct SpriteInfo {
    pub width: u16,
    pub height: u16,
    offset: u32,
}

#[derive(Debug, Clone)]
pub struct SpriteBank {
    pub sprites: Vec<SpriteInfo>,
    data: Vec<u8>,
}

/// A decoded sprite: palette indices plus a coverage mask.
#[derive(Debug, Clone)]
pub struct SpriteImage {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    /// `true` where the sprite has a pixel.
    pub mask: Vec<bool>,
}

impl SpriteBank {
    pub fn load(game: &GameDir, rel: &str) -> Result<Self> {
        Self::parse(game.read(rel)?, rel)
    }

    pub fn parse(data: Vec<u8>, what: &str) -> Result<Self> {
        if data.len() < 8 || &data[..4] != b"PSFB" {
            return Err(format_err(what, "missing PSFB signature"));
        }
        let mut r = Reader::at(&data, 4);
        let count = r.u32() as usize;
        if r.remaining() < count * 8 {
            return Err(format_err(what, "truncated sprite table"));
        }
        let sprites = (0..count)
            .map(|_| SpriteInfo {
                width: r.u16(),
                height: r.u16(),
                offset: r.u32(),
            })
            .collect();
        Ok(Self { sprites, data })
    }

    /// A bank whose table is a file of its own (`HFX20-0.TAB` with
    /// `HFX20-0.DAT`): per sprite `offset: u32` into the pixels, `width:
    /// u8`, `height: u8`.
    pub fn load_with_table(game: &GameDir, pixels: &str, table: &str) -> Result<Self> {
        let data = game.read(pixels)?;
        let table = game.read(table)?;
        let sprites = table
            .chunks_exact(6)
            .map(|entry| SpriteInfo {
                offset: u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]),
                width: entry[4] as u16,
                height: entry[5] as u16,
            })
            .collect();
        Ok(Self { sprites, data })
    }

    pub fn len(&self) -> usize {
        self.sprites.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sprites.is_empty()
    }

    pub fn decode(&self, index: usize) -> Option<SpriteImage> {
        let info = *self.sprites.get(index)?;
        let (w, h) = (info.width as usize, info.height as usize);
        let mut pixels = vec![0u8; w * h];
        let mut mask = vec![false; w * h];
        let mut src = info.offset as usize;
        'rows: for y in 0..h {
            let mut x = 0usize;
            loop {
                let Some(&control) = self.data.get(src) else {
                    break 'rows;
                };
                src += 1;
                let control = control as i8;
                if control == 0 {
                    break;
                } else if control < 0 {
                    x += control.unsigned_abs() as usize;
                } else {
                    let n = control as usize;
                    let Some(run) = self.data.get(src..src + n) else {
                        break 'rows;
                    };
                    src += n;
                    for (i, &p) in run.iter().enumerate() {
                        if x + i < w {
                            pixels[y * w + x + i] = p;
                            mask[y * w + x + i] = true;
                        }
                    }
                    x += n;
                }
            }
        }
        Some(SpriteImage {
            width: w,
            height: h,
            pixels,
            mask,
        })
    }
}
