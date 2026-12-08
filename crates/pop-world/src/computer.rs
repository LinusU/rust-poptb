//! What a computer player keeps besides its tribe's people and buildings:
//! what its script has set, and the script's own variables.

use pop_assets::level::Script;

/// The tokens a script begins with after its first, and ends with.
pub const BEGIN: u16 = 0x3eb;
pub const END: u16 = 0x3ec;
pub const END_OF_SCRIPT: u16 = 0x3fb;

/// How many variables a script has of its own.
pub const VARIABLES: usize = 64;

/// How many attributes a computer player has (`0x9607ea`, `0x30` bytes a
/// tribe, not in its record).
pub const ATTRIBUTES: usize = 0x30;

/// How many spells a computer player keeps a bucket for.
pub const BUCKETS: usize = 22;

/// What a computer player's script has set and keeps (from `0x536` of its
/// tribe's record, but for the variables and the attributes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Computer {
    /// The script's own variables (`0x3000` of its record at
    /// `0x95d7b2 + 0x3108 × tribe`).
    pub variables: [i32; VARIABLES],
    /// Numbers the script sets that the rest of the player goes by.
    pub attributes: [u8; ATTRIBUTES],
    /// What the player is to be doing, a bit each, switched on and off by
    /// the script (`0x59a`).
    pub states: u32,
    /// Flags (`0x596`), from [`flags`].
    pub flags: u32,
    /// One for each spell: how many times more it may come due, how long
    /// it takes to, in 64 turns, and the turns left until it does
    /// (`0x53e`, four bytes each).
    pub buckets: [Bucket; BUCKETS],
    /// Turns to wait (`0x5bd`), counted down every turn.
    pub wait: u8,
    /// A spell for the shaman (`0x5b7`), and another (`0x5b8`).
    pub shaman_spell: u8,
    pub other_spell: u8,
    /// A marker of the level's (`0x5a6`): the place it marks, as a cell
    /// in the low and high bytes.
    pub marker: u16,
    /// A number the script sets (`0x5a8`), from a value's own number.
    pub number: u16,
    /// A number the script sets (`0x5ba`).
    pub choice: u8,
    /// A number the script sets (`0x5be`): 11 to begin with.
    pub limit: u8,
    /// Where to defend (`0x46e`), as a cell in the low and high bytes.
    pub defend_at: u16,
}

/// The flags of [`Computer::flags`].
pub mod flags {
    /// [`super::Computer::shaman_spell`] is set.
    pub const SHAMAN_SPELL: u32 = 0x10;
    /// [`super::Computer::defend_at`] is set.
    pub const DEFEND: u32 = 0x100;
    /// Set by commands `0x51`, `0x59`, `0x5f` and `0x61` (and the first
    /// cleared by `0x52`); what reads them is not looked into.
    pub const BY_51: u32 = 0x400;
    pub const BY_59: u32 = 0x800;
    pub const BY_5F: u32 = 0x2000;
    pub const BY_61: u32 = 0x4000;
    /// The next count of buildings the script asks for is of those that
    /// are there at all, not only those finished; asking clears it.
    pub const COUNT_ALL: u32 = 0x10000;
    /// The buckets are counted down.
    pub const BUCKETS: u32 = 0x40000;
}

/// A spell's bucket (see [`Computer::buckets`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Bucket {
    pub times: u8,
    pub size: u8,
    pub left: u16,
}

/// The attribute a computer player has at 12 to begin with.
const ATTRIBUTE_SET_AT_START: usize = 0x2b;

impl Computer {
    /// As a computer player begins the level (`0x461d70`).
    pub fn new() -> Self {
        let mut computer = Self::default();
        computer.limit = 11;
        for bucket in &mut computer.buckets {
            bucket.size = 1;
        }
        computer.attributes[ATTRIBUTE_SET_AT_START] = 12;
        computer
    }

    /// The script a computer player runs: the one loaded for it, made one
    /// that does nothing if it does not begin with a block (`0x461d70`).
    pub fn script(loaded: &Script) -> Script {
        let mut script = loaded.clone();
        if script.tokens[1] != BEGIN {
            script.tokens[1..4].copy_from_slice(&[BEGIN, END, END_OF_SCRIPT]);
        }
        script
    }
}

impl Default for Computer {
    fn default() -> Self {
        Self {
            variables: [0; VARIABLES],
            attributes: [0; ATTRIBUTES],
            states: 0,
            flags: 0,
            buckets: [Bucket::default(); BUCKETS],
            wait: 0,
            shaman_spell: 0,
            other_spell: 0,
            marker: 0,
            number: 0,
            choice: 0,
            limit: 0,
            defend_at: 0,
        }
    }
}
