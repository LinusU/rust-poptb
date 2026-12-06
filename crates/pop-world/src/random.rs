//! The simulation's random numbers.

/// The original's generator: one 32-bit seed that every draw replaces.
///
/// The seed is part of the world, since two games only stay in step if they
/// draw the same numbers in the same order. Checked against the original:
/// consecutive turns' seeds are always a few dozen draws apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Random {
    pub seed: u32,
}

impl Random {
    pub const fn new(seed: u32) -> Self {
        Self { seed }
    }

    /// Draws the next number, which is also the new seed. Callers mask or
    /// scale it; the original uses the low bits.
    pub fn next(&mut self) -> u32 {
        self.seed = self
            .seed
            .wrapping_mul(9377)
            .wrapping_add(9439)
            .rotate_right(13);
        self.seed
    }
}
