//! The numbers a game is balanced by.
//!
//! The original has them built in and lets its balance file change some;
//! [`Rules::default`] is what is built in.

use pop_assets::Constants;

use crate::{PersonKind, Random};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    /// How fast each kind of person walks over flat ground, in units a
    /// turn, by [`PersonKind`]. A stretch of walking is done at this or
    /// up to a quarter more.
    pub pace: [i32; 8],
    /// How many turns each kind of person fidgets for when it does, by
    /// [`PersonKind`]; 0 for those that do not. (The original has the
    /// lengths of the animations it plays for it, which these are for
    /// the animations the game comes with.)
    pub fidget: [i16; 8],
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            pace: [40, 64, 48, 48, 64, 32, 56, 140],
            fidget: [0, 12, 14, 0, 0, 28, 0, 0],
        }
    }
}

impl Rules {
    /// The built-in numbers with those of the balance file in their place.
    pub fn from_constants(constants: &Constants) -> Self {
        let mut rules = Self::default();
        for (kind, name) in [
            (PersonKind::Brave, "BRAVE_SPEED"),
            (PersonKind::Warrior, "WARRIOR_SPEED"),
            (PersonKind::Preacher, "RELIGIOUS_SPEED"),
            (PersonKind::Spy, "SPY_SPEED"),
            (PersonKind::Firewarrior, "SUPER_WARRIOR_SPEED"),
            (PersonKind::Shaman, "MEDICINE_MAN_SPEED"),
        ] {
            if let Some(pace) = constants.get(name) {
                rules.pace[kind as usize] = pace as i32;
            }
        }
        rules
    }

    /// The speed for a new stretch of walking. One draw.
    pub fn roll_speed(&self, kind: PersonKind, random: &mut Random) -> i32 {
        let pace = self.pace[kind as usize];
        pace + (random.next() % (pace as u32 >> 2).max(1)) as i32
    }
}
