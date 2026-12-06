//! What a person is doing.
//!
//! The original runs every person as a small machine: a state, a stage
//! within the state, and a handful of numbers that mean different things
//! from state to state. That is kept as it is, since what a person does
//! next, and every random number it draws on the way, hangs on it. What
//! each state does is in `pop-sim`.

use crate::{PersonKind, Random, ThingId, WorldPos};

/// What a person is in the middle of, by the original's number for it.
/// The ones whose behaviour is known have names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct State(pub u8);

impl State {
    /// Not in the world.
    pub const NONE: State = State(0);
    /// Standing for a while, then back to what its kind does by default.
    pub const WAITING: State = State(1);
    /// Walking one way and then another, for good.
    pub const STROLLING: State = State(4);
    /// A wild man on his way to a tree.
    pub const TO_TREE: State = State(5);
    /// A wild man on his way to the water's edge.
    pub const TO_WATER: State = State(6);
    /// What a wild man does by default: walks a bit, stands a bit.
    pub const ROAMING: State = State(8);
    /// What a follower does by default: whatever its orders say.
    pub const UNDER_ORDERS: State = State(10);
    /// A wild man at the tree he went to.
    pub const AT_TREE: State = State(15);
    /// A wild man standing in the shallows.
    pub const AT_WATER: State = State(16);
    /// A follower with nothing to do, on its own spot in its cell.
    pub const AT_EASE: State = State(19);
    /// Turned to something that caught its eye.
    pub const STARING: State = State(34);

    /// Whether going into the state leaves the speed as it was. Every
    /// other state begins with a fresh draw of it.
    pub fn keeps_speed(self) -> bool {
        matches!(self.0, 10 | 22 | 40)
    }
}

/// The state of a person and the numbers that go with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Person {
    pub state: State,
    /// The state it was in before this one.
    pub came_from: State,
    /// How far into the state it is. In some states a plain count instead.
    pub stage: u8,
    /// The stage has just begun and has yet to set itself up.
    pub entered: bool,
    /// Turns left of whatever the stage is timing.
    pub countdown: i16,
    /// The thing the state is about: the tree walked to, who is stared at.
    pub target: Option<ThingId>,
    /// Where it is going in the end. The walking step steers by
    /// [`crate::Motion::aim`], which is this or a place on the way.
    pub goal: WorldPos,
    /// For a wild man: how long until he next looks for a tree, counted
    /// down every fourth turn he is roaming.
    pub until_tree: u8,
    /// The same for going to the water.
    pub until_water: u8,
}

/// A wild man next goes to a tree after this long or up to as long again,
/// counted every fourth turn of roaming.
pub const TREE_WAIT: u32 = 32;
/// The same for going to the water.
pub const WATER_WAIT: u32 = 29;

/// A new wait: the least or up to as long again. One draw.
pub fn wait(random: &mut Random, least: u32) -> u8 {
    (least + random.next() % least) as u8
}

/// How a kind of person moves.
#[derive(Debug, Clone, Copy)]
pub struct Gait {
    /// The most it turns in a turn.
    pub turn: i32,
    /// The speed it sets out with is this plus up to a quarter more.
    pub pace: i32,
    /// The longest step along either axis.
    pub longest_step: i32,
    /// The fastest it rises or falls.
    pub fastest_fall: i32,
}

impl Gait {
    pub fn of(kind: PersonKind) -> Self {
        let (turn, pace, fastest_fall) = match kind {
            PersonKind::Wild => (256, 40, 2048),
            PersonKind::Brave => (256, 64, 512),
            PersonKind::Warrior => (256, 48, 512),
            PersonKind::Preacher => (256, 48, 512),
            PersonKind::Spy => (256, 64, 512),
            PersonKind::Firewarrior => (256, 32, 512),
            PersonKind::Shaman => (256, 56, 512),
            PersonKind::AngelOfDeath => (2048, 140, 256),
        };
        Self {
            turn,
            pace,
            longest_step: 192,
            fastest_fall,
        }
    }

    /// The speed for a new stretch of walking. One draw.
    pub fn roll_speed(&self, random: &mut Random) -> i32 {
        self.pace + (random.next() % (self.pace as u32 >> 2).max(1)) as i32
    }
}
