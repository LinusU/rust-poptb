//! Checks the tables our simulation works from against the original's.
//!
//! Ours are worked out from what they are (sines, arc tangents) rather
//! than copied, so this is what says that working them out gives the very
//! same numbers.

use std::path::Path;

use pop_sim::motion;

use crate::AnyResult;
use crate::layout;

/// The original's table of sines, 2048 of `i32`, and of angles by tangent,
/// 257 of `u16`, by their addresses in memory.
const SINES: u32 = 0x5ddde8;
const ARCS: u32 = 0x5861b4;

/// An executable, to be read by the addresses its contents get in memory.
struct Image {
    bytes: Vec<u8>,
    base: u32,
    /// Of each section: address, length and place in the file.
    sections: Vec<(u32, u32, u32)>,
}

impl Image {
    fn load(path: &Path) -> AnyResult<Self> {
        let bytes = std::fs::read(path)?;
        let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize;
        let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let header = u32_at(0x3c) as usize;
        let count = u16_at(header + 6);
        let first = header + 24 + u16_at(header + 20);
        let sections = (0..count)
            .map(|section| first + section * 40)
            .map(|at| (u32_at(at + 12), u32_at(at + 16), u32_at(at + 20)))
            .collect();
        let base = u32_at(header + 24 + 28);
        Ok(Self {
            bytes,
            base,
            sections,
        })
    }

    fn read(&self, address: u32, len: usize) -> AnyResult<&[u8]> {
        let address = address - self.base;
        let (start, _, in_file) = self
            .sections
            .iter()
            .find(|&&(start, len, _)| (start..start + len).contains(&address))
            .ok_or("address outside the executable")?;
        let at = (in_file + address - start) as usize;
        Ok(&self.bytes[at..at + len])
    }
}

pub fn tables(game: &Path) -> AnyResult<()> {
    let image = Image::load(&game.join(layout::EXE))?;
    let sines = image
        .read(SINES, 2048 * 4)?
        .chunks_exact(4)
        .zip(0..)
        .filter(|&(theirs, angle)| {
            i32::from_le_bytes(theirs.try_into().unwrap()) != motion::sine(angle)
        })
        .count();
    let arcs = image
        .read(ARCS, 257 * 2)?
        .chunks_exact(2)
        .zip(0..)
        .filter(|&(theirs, part)| {
            u16::from_le_bytes([theirs[0], theirs[1]]) as i32 != motion::arc(part)
        })
        .count();
    println!("sines that differ: {sines} of 2048");
    println!("arcs that differ: {arcs} of 257");
    Ok(())
}
