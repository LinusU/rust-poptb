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

/// How many ideas a player has for new tasks (`0x36e`, `0x14` bytes
/// each).
pub const IDEAS: usize = 12;

/// One of a player's ideas for a new task, and how often it has been
/// tried (see `ideas` in `pop-sim`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Idea {
    /// Which idea it is (`0x00`); the original keeps the function that
    /// tries it beside it (`0x04`).
    pub which: u8,
    /// How many times it has been tried (`0x08`).
    pub tried: i32,
    /// A number nothing seen reads (`0x0c`).
    pub weight: i32,
    /// How many ideas from it on take turns by how often they have been
    /// tried (`0x10`), for the first of them.
    pub group: i32,
}

/// The ideas as a player begins (`0x59d878`): which, the number nothing
/// reads, and the group.
const FIRST_IDEAS: [(u8, i32, i32); IDEAS] = [
    (1, 100, 1),
    (0, 90, 10),
    (3, 90, 10),
    (4, 90, 10),
    (5, 90, 10),
    (6, 90, 10),
    (7, 90, 10),
    (8, 90, 10),
    (9, 90, 10),
    (2, 90, 10),
    (0xb, 90, 10),
    (0xa, 50, 1),
];

/// A place to send people to, and how many of each kind to send, as the
/// script sets it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MarkerEntry {
    /// The level's markers to go to, or -1.
    pub markers: [i8; 2],
    /// How many braves, warriors, firewarriors and preachers, 0 to 100.
    pub people: [u8; 4],
}

/// How many spells a computer player's shaman keeps in her list.
pub const SPELL_ENTRIES: usize = 8;

/// A spell a computer player's shaman may cast where she has found
/// enemies, as the script sets it (`0x4c6`, `0xc` bytes each).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SpellEntry {
    /// Mana the tribe is to keep over the spell's cost (`0x00`).
    pub keep: i32,
    /// Set by the script, and not read (`0x04`).
    pub unread: u16,
    /// The spell, by model, or 0 for none (`0x08`).
    pub spell: u8,
    /// How many cells away she can cast it, worked out every turn: 0
    /// while the tribe has not the mana for it (`0x09`).
    pub reach: u8,
    /// How many enemies must be about the place at the least (`0x0a`).
    pub least: u8,
    /// Whether it is for the tribe's own land, else for another's
    /// (`0x0b`).
    pub at_home: u8,
}

/// How many places a computer player's shaman keeps where she found
/// enemies.
pub const FOUND: usize = 4;

/// How many bytes of a task's record mean something of their own for
/// each kind of task (`0x00` to `0x32`).
pub const TASK_DATA: usize = 0x32;

/// How many bytes of a task's record after the step to go on to mean
/// something of their own, for a few kinds (`0x46` to `0x4e`).
pub const TASK_MORE: usize = 9;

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
    /// For some kinds, the step to go on to once it has its people
    /// (`0x44`).
    pub then: u16,
    /// Numbers it was made with (`0x32`).
    pub made_with: [u32; 3],
    /// The rest (`0x00` on), by the kind.
    pub data: [u8; TASK_DATA],
    /// More of it, by the kind (`0x46` on).
    pub more: [u8; TASK_MORE],
}

impl Default for Task {
    fn default() -> Self {
        Task {
            flags: 0,
            kind: 0,
            stage: 0,
            then: 0,
            made_with: [0; 3],
            data: [0; TASK_DATA],
            more: [0; TASK_MORE],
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
    /// With [`flags::PLACE`], a place the script gives (`0x5a4`), x in
    /// the low byte and z in the high, as it gives them. (What reads it
    /// is not looked into.)
    pub place: u16,
    /// With [`flags::MARKER`], a marker of the level's (`0x5a6`): the
    /// place it marks, as a cell in the low and high bytes.
    pub marker: u16,
    /// A number the script sets (`0x5a8`), from a value's own number.
    pub number: u16,
    /// A place for the next attack to go to, as the script found it
    /// (`0x5b0` set): the half cell (`0x5aa`), x in the low byte, and
    /// the thing there, or 0 (`0x5ac`).
    pub target: Option<(u16, u16)>,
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
    /// Its ideas for new tasks, in the order they are tried.
    pub ideas: [Idea; IDEAS],
    /// Where wood is brought from, as the script sets it: the half cell
    /// to look about (`0x5ae`), 0 for the middle of the land, x in the
    /// low byte; and the first and last of the square rings round it to
    /// look in (`0x5bb`, `0x5bc`).
    pub wood_at: u16,
    pub wood_rings: (u8, u8),
    /// The half cell its tribe's shaman was put in as the level was
    /// loaded (`0x5a2`, set at `0x485b9a`), x in the low byte.
    pub shaman_start: u16,
    /// The middle of its tribe's land, once it has one (`0x5b4`): the
    /// half cell of the yard of the first building its tasks of kind 0
    /// lay out (`0x36a`), x in the low byte. Before, where its shaman
    /// was put stands for it.
    pub middle: Option<u16>,
    /// With a middle, how far, in cells, its land reaches from it
    /// (`0x36c`): what its tasks of kind 9 watch.
    pub reach: u8,
    /// Which side of the place it builds about its tasks of kind 0 lay
    /// buildings out on (`0x5b2`), as the script sets it: 0 any, and 1 to
    /// 8 a side (see `to_build` in `pop-sim`).
    pub side: u8,
    /// With [`flags::ATTACKED`], where what was hit stood and where what
    /// hit it was (`0x5bf`, `0x5c1`), as half cells made even, x in the
    /// low byte.
    pub attacked: (u16, u16),
    /// How its shaman goes to defend where it is to (see `defend` in
    /// `pop-sim`).
    pub defence: Defence,
    /// The spells its shaman may cast where she finds enemies.
    pub spells: [SpellEntry; SPELL_ENTRIES],
    /// Where in the square rings round its shaman she looks for enemies
    /// next (`0x52e`), and the last ring's end (`0x530`).
    pub look_at: u16,
    pub look_to: u16,
    /// The half cells she found enemies in (`0x532`), 0 for none; the
    /// half cell 0 is kept as 1.
    pub found: [u16; FOUND],
}

/// How a computer player's shaman goes to defend (`0x45e` to `0x474`):
/// into a guard tower about where it is to defend, or else to a place
/// about it she can get to. The cells about a cell are looked at one or
/// more a turn, by the square rings round it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Defence {
    /// What she is at (`0x474`).
    pub stage: u8,
    /// The half cell looked about (`0x45e`), x in the low byte.
    pub about: u16,
    /// The last of the cells to look at, counted from 0 for the cell
    /// itself (`0x462`), the one to look at next (`0x464`), and how many
    /// to look at a turn (`0x468`).
    pub last: u16,
    pub next: u16,
    pub each_turn: u16,
    /// The half cell found to go to (`0x470`), and the guard tower there
    /// (`0x472`).
    pub found: u16,
    pub tower: u16,
}

/// The flags of [`Computer::flags`].
pub mod flags {
    /// A task is gathering people: [`super::Computer::gathering`].
    pub const GATHERING: u32 = 2;
    /// On guard: an enemy was found on its land, and an attribute says
    /// so (see `watch` in `pop-sim`); what reads it is not looked into.
    pub const ON_GUARD: u32 = 4;
    /// An enemy was found on its land, when it last looked.
    pub const ENEMY_FOUND: u32 = 8;
    /// [`super::Computer::watch_marker`] is set.
    pub const WATCH: u32 = 0x10;
    /// [`super::Computer::place`] is set.
    pub const PLACE: u32 = 0x20;
    /// [`super::Computer::marker`] is set.
    pub const MARKER: u32 = 0x40;
    /// [`super::Computer::defend_at`] is set.
    pub const DEFEND: u32 = 0x100;
    /// Set by commands `0x51`, `0x59`, `0x5f`, `0x61` and `0x63` (and
    /// cleared by `0x52`, `0x60`, `0x62` and `0x64`); what reads them is
    /// not looked into.
    pub const BY_51: u32 = 0x400;
    pub const BY_59: u32 = 0x800;
    pub const BY_5F: u32 = 0x2000;
    pub const BY_61: u32 = 0x4000;
    pub const BY_63: u32 = 0x8000;
    /// The next count of buildings the script asks for is of those that
    /// are there at all, not only those finished; asking clears it.
    pub const COUNT_ALL: u32 = 0x10000;
    /// Wood is brought to the middle of its land (idea `0xb`).
    pub const WOOD: u32 = 0x20000;
    /// The buckets are counted down.
    pub const BUCKETS: u32 = 0x40000;
    /// Its shaman was hit by a firewarrior's shot (`0x4f1d00`).
    pub const SHAMAN_HIT: u32 = 0x1000;
    /// Something of its was hit on its land: [`super::Computer::attacked`]
    /// (`0x4f1d00`). (What reads and clears it is not ported.)
    pub const ATTACKED: u32 = 0x80000;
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
        for (idea, &(which, weight, group)) in computer.ideas.iter_mut().zip(&FIRST_IDEAS) {
            *idea = Idea {
                which,
                tried: 0,
                weight,
                group,
            };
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
            place: 0,
            marker: 0,
            number: 0,
            target: None,
            choice: 0,
            limit: 0,
            defend_at: 0,
            entries: [MarkerEntry::default(); MARKER_ENTRIES],
            tasks: [Task::default(); TASKS],
            next_task: 0,
            gathering: 0,
            gathered_wait: 0,
            ideas: [Idea::default(); IDEAS],
            wood_at: 0,
            wood_rings: (0, 0),
            shaman_start: 0,
            middle: None,
            reach: 0,
            side: 0,
            attacked: (0, 0),
            defence: Defence::default(),
            spells: [SpellEntry::default(); SPELL_ENTRIES],
            look_at: 0,
            look_to: 0,
            found: [0; FOUND],
        }
    }
}
