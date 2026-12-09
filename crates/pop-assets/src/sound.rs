//! The bank of sound samples (`Sound/soundd2.sdt`).
//!
//! A count (`u32`), then the offset of each sample (`u32`, from the start
//! of the file). A sample has a header of `0x28` bytes: its length
//! (`u32`), the length of its sound in bytes (`u32`), its name (16 bytes,
//! padded with zeros), its rate in samples a second (`u16` at `0x18`) and
//! its bits a sample (byte at `0x1a`, 16); then the sound, one channel of
//! little-endian 16-bit samples.

use crate::reader::Reader;
use crate::{GameDir, Result, format_err};

#[derive(Debug, Clone)]
pub struct Sound {
    pub name: String,
    /// Samples a second.
    pub rate: u32,
    pub samples: Vec<i16>,
}

#[derive(Debug, Clone, Default)]
pub struct SoundBank {
    pub sounds: Vec<Sound>,
}

impl SoundBank {
    pub fn load(game: &GameDir) -> Result<Self> {
        const FILE: &str = "sound/soundd2.sdt";
        Self::parse(&game.read(FILE)?, FILE)
    }

    pub fn parse(data: &[u8], what: &str) -> Result<Self> {
        if data.len() < 4 {
            return Err(format_err(what, "truncated"));
        }
        let mut r = Reader::at(data, 0);
        let count = r.u32() as usize;
        if r.remaining() < count * 4 {
            return Err(format_err(what, "truncated sample table"));
        }
        let offsets: Vec<usize> = (0..count).map(|_| r.u32() as usize).collect();
        let mut sounds = Vec::with_capacity(count);
        for offset in offsets {
            let Some(header) = data.get(offset..offset + 0x28) else {
                return Err(format_err(what, "sample header out of the file"));
            };
            let mut h = Reader::at(header, 0);
            let header_len = h.u32() as usize;
            let len = h.u32() as usize;
            let name = header[8..0x18]
                .split(|&b| b == 0)
                .next()
                .unwrap_or_default()
                .iter()
                .map(|&b| b as char)
                .collect();
            let rate = u16::from_le_bytes([header[0x18], header[0x19]]) as u32;
            let start = offset + header_len;
            let Some(bytes) = data.get(start..start + len) else {
                return Err(format_err(what, "sample out of the file"));
            };
            let samples = bytes
                .chunks_exact(2)
                .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            sounds.push(Sound {
                name,
                rate,
                samples,
            });
        }
        Ok(Self { sounds })
    }
}
