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

/// How many marker entries a player keeps (`0x476`, 8 bytes each).
pub const MARKER_ENTRIES: usize = 10;

/// How many tasks a player can have under way (`0x36`, `0x52` bytes
/// each).
pub const TASKS: usize = 10;

/// The kind of task that sends people to markers, one entry after
/// another.
pub const TO_MARKERS: u8 = 0x18;

/// A place to send people to, and how many of each kind to send, as the
/// script sets it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MarkerEntry {
    /// The level's markers to go to, or -1.
    pub markers: [i8; 2],
    /// How many braves, warriors, firewarriors and preachers, 0 to 100.
    pub people: [u8; 4],
}

/// How many bytes of a task's record mean something of their own for
/// each kind of task (`0x00` to `0x32`).
pub const TASK_DATA: usize = 0x32;

/// Something a computer player has under way, carried out a step at a
/// time. Most of the record means something of its own for each kind of
/// task, and is read as such.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Task {
    /// In use (bit 1 of `0x3e`), and the rest of its flags.
    pub flags: u32,
    /// What kind of task it is (`0x4f`).
    pub kind: u8,
    /// Which step it is at (`0x42`).
    pub stage: u16,
    /// Numbers it was made with (`0x32`).
    pub made_with: [u32; 3],
    /// The rest (`0x00` on), by the kind.
    pub data: [u8; TASK_DATA],
}

impl Default for Task {
    fn default() -> Self {
        Task {
            flags: 0,
            kind: 0,
            stage: 0,
            made_with: [0; 3],
            data: [0; TASK_DATA],
        }
    }
}

impl Task {
    pub fn in_use(&self) -> bool {
        self.flags & 1 != 0
    }

    pub fn u8_at(&self, at: usize) -> u8 {
        self.data[at]
    }

    pub fn set_u8(&mut self, at: usize, value: u8) {
        self.data[at] = value;
    }

    pub fn i16_at(&self, at: usize) -> i16 {
        i16::from_le_bytes([self.data[at], self.data[at + 1]])
    }

    pub fn set_i16(&mut self, at: usize, value: i16) {
        self.data[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }

    pub fn i32_at(&self, at: usize) -> i32 {
        i32::from_le_bytes(self.data[at..at + 4].try_into().expect("four bytes"))
    }

    pub fn set_i32(&mut self, at: usize, value: i32) {
        self.data[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
}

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
    /// With [`flags::WATCH`], the level's marker about which it watches
    /// for enemies (`0x5b7`) rather than about where its shaman began;
    /// and then how far it watches, in half cells (`0x5b8`).
    pub watch_marker: u8,
    pub watch_reach: u8,
    /// A marker of the level's (`0x5a6`): the place it marks, as a cell
    /// in the low and high bytes.
    pub marker: u16,
    /// A number the script sets (`0x5a8`), from a value's own number.
    pub number: u16,
    /// A number the script sets (`0x5ba`).
    pub choice: u8,
    /// How far its tribe's buildings reach, for the land it may build on
    /// (`0x5be`), as the script sets it: 5, 7, 9, or anything else for
    /// 11, which it is to begin with.
    pub limit: u8,
    /// Where to defend (`0x46e`), as a cell in the low and high bytes.
    pub defend_at: u16,
    /// Where to send people, as the script sets it.
    pub entries: [MarkerEntry; MARKER_ENTRIES],
    /// What it has under way.
    pub tasks: [Task; TASKS],
    /// The task to look at next (`0x5b5`): one a turn, in turn.
    pub next_task: u8,
    /// The one task that may gather people at a time (`0x5b3`), with
    /// flag [`flags::GATHERING`]; 10 once none has.
    pub gathering: u8,
    /// Set to 20 when a task has gathered its people (`0x5b1`). (What
    /// reads it is not ported.)
    pub gathered_wait: u8,
}

/// The flags of [`Computer::flags`].
pub mod flags {
    /// A task is gathering people: [`super::Computer::gathering`].
    pub const GATHERING: u32 = 2;
    /// [`super::Computer::watch_marker`] is set.
    pub const WATCH: u32 = 0x10;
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
        for entry in &mut computer.entries {
            entry.markers = [-1, -1];
        }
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
            watch_marker: 0,
            watch_reach: 0,
            marker: 0,
            number: 0,
            choice: 0,
            limit: 0,
            defend_at: 0,
            entries: [MarkerEntry::default(); MARKER_ENTRIES],
            tasks: [Task::default(); TASKS],
            next_task: 0,
            gathering: 0,
            gathered_wait: 0,
        }
    }
}
