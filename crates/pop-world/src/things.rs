//! The table of things.
//!
//! Things are numbered as the original numbers them, by the slot of its
//! table that each gets. The numbers matter: its orders name things by
//! slot, and two games only stay in step if a new thing gets the same slot
//! in both.

use crate::WorldPos;
use crate::thing::{Errand, SceneryKind, Thing, ThingClass, ThingId, Tribe};

/// Slots of the table. Slot 0 is never used, and the last 160 are for
/// things that are only for show.
const SLOTS: usize = 2000;
/// The table is two pools. The low one, below this slot, takes what stays
/// where it is: buildings, building sites, wood, every other tree.
const LOW_POOL: u16 = 640;
/// The high pool ends below this slot.
const HIGH_POOL_END: u16 = 1840;
/// With more than this many slots of the high pool in use, shots, spells
/// and effects are put in the low pool, while fewer than
/// [`LOW_POOL_SPARE`] of its slots are in use.
const HIGH_POOL_CROWDED: usize = 1100;
const LOW_POOL_SPARE: usize = 0x251;

/// The original's types of thing, which it counts things by.
const TYPES: usize = 12;

#[derive(Debug, Clone)]
pub struct Things {
    slots: Vec<Option<Thing>>,
    /// Free slots of each pool; the next to be given out is last. A pool
    /// starts from its highest slot and works down.
    free_low: Vec<u16>,
    free_high: Vec<u16>,
    /// How many things of each type have been made, wrapping.
    made: [u8; TYPES],
    /// Counts trees, which go to the low and the high pool by turns.
    trees: u8,
    /// The slots in use, in the order their things were made.
    in_use: Vec<u16>,
}

impl Default for Things {
    fn default() -> Self {
        Self::new()
    }
}

impl Things {
    pub fn new() -> Self {
        Self {
            slots: vec![None; SLOTS],
            free_low: (1..LOW_POOL).collect(),
            free_high: (LOW_POOL..HIGH_POOL_END).collect(),
            made: [0; TYPES],
            trees: 0,
            in_use: Vec::new(),
        }
    }

    /// Makes a thing, in the slot the original would give it. `None` if
    /// the table is full.
    ///
    /// A thing starts with the number of things of its type made before it
    /// as its age, which spreads what things do every so many turns over
    /// the turns.
    pub fn make(
        &mut self,
        class: ThingClass,
        tribe: Option<Tribe>,
        pos: WorldPos,
    ) -> Option<&mut Thing> {
        let kind = class.type_number();
        let low = match class {
            ThingClass::Building(_) => true,
            ThingClass::Scenery(SceneryKind::WoodPile) => true,
            ThingClass::Scenery(SceneryKind::Tree(_)) => {
                self.trees = self.trees.wrapping_add(1);
                self.trees & 1 == 1
            }
            _ => false,
        };
        let high_in_use = (HIGH_POOL_END - LOW_POOL) as usize - self.free_high.len();
        let low_in_use = (LOW_POOL - 1) as usize - self.free_low.len();
        let short_lived = matches!(kind, 7 | 8 | 11);
        let overflow = !low
            && high_in_use > HIGH_POOL_CROWDED
            && short_lived
            && low_in_use < LOW_POOL_SPARE
            && !self.free_low.is_empty();
        let slot = if low || overflow {
            self.free_low.pop()?
        } else {
            self.free_high.pop()?
        };
        let age = self.made[kind as usize];
        self.made[kind as usize] = age.wrapping_add(1);
        self.in_use.push(slot);
        self.slots[slot as usize] = Some(Thing {
            id: ThingId(slot as u32),
            class,
            tribe,
            pos,
            angle: 0,
            look: 0,
            dormant: false,
            age,
            motion: None,
            selected: false,
            errand: Errand::None,
        });
        self.slots[slot as usize].as_mut()
    }

    pub fn get(&self, id: ThingId) -> Option<&Thing> {
        self.slots.get(id.0 as usize).and_then(Option::as_ref)
    }

    pub fn get_mut(&mut self, id: ThingId) -> Option<&mut Thing> {
        self.slots.get_mut(id.0 as usize).and_then(Option::as_mut)
    }

    /// The things in the order they take their turns: the newest first.
    /// (The original keeps the things in use in a list and puts a new one
    /// at its head.)
    pub fn turn_order(&self) -> Vec<ThingId> {
        self.in_use
            .iter()
            .rev()
            .map(|&slot| ThingId(slot as u32))
            .collect()
    }

    /// Every thing, by slot.
    pub fn iter(&self) -> impl Iterator<Item = &Thing> {
        self.slots.iter().flatten()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Thing> {
        self.slots.iter_mut().flatten()
    }
}
