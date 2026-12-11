//! The table of things.
//!
//! Things are numbered as the original numbers them, by the slot of its
//! table that each gets. The numbers matter: its orders name things by
//! slot, and two games only stay in step if a new thing gets the same slot
//! in both.

use crate::thing::{SceneryKind, Thing, ThingClass, ThingId, Tribe};
use crate::{MAP_SIZE, WorldPos};

/// Slots of the table. Slot 0 is never used, and the last 160 are for
/// things that are only for show.
const SLOTS: usize = 2000;
/// The table is two pools. The low one, below this slot, takes what stays
/// where it is: buildings, building sites, wood, every other tree.
const LOW_POOL: u16 = 640;
/// The high pool ends below this slot.
const HIGH_POOL_END: u16 = 1840;
/// With more than this many slots of the high pool in use, scenery,
/// shots, spells and effects are put in the low pool, while fewer than
/// [`LOW_POOL_SPARE`] of its slots are in use.
const HIGH_POOL_CROWDED: usize = 1100;
const LOW_POOL_SPARE: usize = 0x251;

/// Turn ends a slot waits through after its thing has gone, counting the
/// one it went on.
const SLOT_REST: u8 = 3;

/// The original's types of thing, which it counts things by.
const TYPES: usize = 12;

#[derive(Debug, Clone)]
pub struct Things {
    slots: Vec<Option<Thing>>,
    /// Free slots of each pool; the next to be given out is last. A pool
    /// starts from its highest slot and works down.
    free_low: Vec<u16>,
    free_high: Vec<u16>,
    /// The free slots of the last 160, for what is only shown.
    free_shown: Vec<u16>,
    /// How many things of each type have been made, wrapping.
    made: [u8; TYPES],
    /// Counts trees, which go to the low and the high pool by turns.
    trees: u8,
    /// The slots in use, in the order their things were made.
    in_use: Vec<u16>,
    /// The same for the things only shown, which take their turns after
    /// the others (the list at `0x890330`).
    shown: Vec<u16>,
    /// The things standing in each cell of the map, the one that came
    /// last at the end. What looks through a cell meets them latest
    /// first, so the order decides who is found.
    cells: Vec<Vec<u16>>,
    /// Slots whose things are gone, with the turns left until each can be
    /// given out again, in the order the things went.
    leaving: Vec<(u16, u8)>,
    /// Of those, the slots whose things lay dormant when they went: their
    /// state byte is 0.
    gone_dormant: std::collections::HashSet<u16>,
    /// How many times the lists have been made anew (see
    /// [`Things::relist`]).
    relisted: u32,
    /// The effects made since this was last taken, by model and where
    /// each was made: some are heard as they are set up (`0x509c10`).
    pub effects_made: Vec<(u8, WorldPos)>,
    /// Where the things removed last stood, by slot: the original's slots
    /// keep it, and one going after a thing that has gone still reads it.
    left_at: std::collections::HashMap<u32, WorldPos>,
}

/// The table's book-keeping, for putting a table together as it was at
/// some moment of a game (see [`Things::restored`]).
#[derive(Debug, Clone, Default)]
pub struct Pools {
    /// Free slots of each pool, the next to be given out first. Slots
    /// left out are taken to follow, from the highest down.
    pub free_high: Vec<u16>,
    pub free_low: Vec<u16>,
    /// Slots whose things are gone and the turns each has left to wait,
    /// the latest to go first.
    pub leaving: Vec<(u16, u8)>,
    pub made: [u8; TYPES],
    pub trees: u8,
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
            free_shown: (HIGH_POOL_END..SLOTS as u16).collect(),
            made: [0; TYPES],
            left_at: Default::default(),
            trees: 0,
            in_use: Vec::new(),
            shown: Vec::new(),
            cells: vec![Vec::new(); MAP_SIZE * MAP_SIZE],
            leaving: Vec::new(),
            gone_dormant: Default::default(),
            relisted: 0,
            effects_made: Vec::new(),
        }
    }

    /// A table as it was at some moment: the things with the slots they
    /// had, in the order they take their turns (the newest first), the
    /// things of each cell that has any (the last to come first), and the
    /// book-keeping.
    pub fn restored(
        things: Vec<Thing>,
        turn_order: &[ThingId],
        cells: &[Vec<ThingId>],
        pools: Pools,
    ) -> Self {
        let mut table = Self::new();
        for thing in things {
            let slot = thing.id.0 as usize;
            table.slots[slot] = Some(thing);
        }
        table.in_use = turn_order.iter().rev().map(|id| id.0 as u16).collect();
        table.shown = (HIGH_POOL_END..SLOTS as u16)
            .filter(|&slot| table.slots[slot as usize].is_some())
            .collect();
        for cell in cells {
            // A shot is listed where it is to land for as long as it
            // flies, so the cell is told by another of its things if it
            // has any.
            let mut there = cell.iter().filter_map(|&id| table.get(id));
            let Some(first) = there
                .clone()
                .find(|thing| thing.shot.is_none())
                .or(there.next())
            else {
                continue;
            };
            let at = cell_of(first.pos);
            table.cells[at] = cell.iter().rev().map(|id| id.0 as u16).collect();
        }
        let taken = |table: &Self, slot: u16| {
            table.slots[slot as usize].is_some()
                || pools.leaving.iter().any(|&(leaving, _)| leaving == slot)
        };
        let pool = |table: &Self, slots: std::ops::Range<u16>, next: &[u16]| -> Vec<u16> {
            let mut free: Vec<u16> = slots
                .filter(|&slot| !taken(table, slot) && !next.contains(&slot))
                .collect();
            free.extend(next.iter().rev());
            free
        };
        table.free_low = pool(&table, 1..LOW_POOL, &pools.free_low);
        table.free_high = pool(&table, LOW_POOL..HIGH_POOL_END, &pools.free_high);
        table.free_shown = pool(&table, HIGH_POOL_END..SLOTS as u16, &[]);
        table.leaving = pools.leaving.iter().rev().copied().collect();
        table.made = pools.made;
        table.trees = pools.trees;
        table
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
            ThingClass::Building(_) | ThingClass::Shape => true,
            ThingClass::Scenery(SceneryKind::WoodPile) => true,
            ThingClass::Scenery(SceneryKind::Tree(_)) => {
                self.trees = self.trees.wrapping_add(1);
                self.trees & 1 == 1
            }
            _ => false,
        };
        let high_in_use = (HIGH_POOL_END - LOW_POOL) as usize - self.free_high.len();
        let low_in_use = (LOW_POOL - 1) as usize - self.free_low.len();
        let may_overflow = matches!(kind, 5 | 7 | 8 | 11);
        let overflow = !low
            && high_in_use > HIGH_POOL_CROWDED
            && may_overflow
            && low_in_use < LOW_POOL_SPARE
            && !self.free_low.is_empty();
        let slot = if low || overflow {
            self.free_low.pop()?
        } else {
            self.free_high.pop()?
        };
        let age = self.made[kind as usize];
        // (Things of type 10 are not counted.)
        if kind != 10 {
            self.made[kind as usize] = age.wrapping_add(1);
        }
        self.put(slot, class, tribe, pos, age)
    }

    /// How many things only shown would be made before one took a slot,
    /// if it is free.
    pub fn shown_wait(&self, slot: u16) -> Option<usize> {
        self.free_shown.iter().rev().position(|&free| free == slot)
    }

    /// Makes a thing that is only shown (`0x4edbd0`), in the highest free
    /// slot of the last 160. Its age is how many of its type have been
    /// made, and it is not counted among them. `None` if there is no room.
    pub fn make_shown(
        &mut self,
        class: ThingClass,
        tribe: Option<Tribe>,
        pos: WorldPos,
    ) -> Option<&mut Thing> {
        let slot = self.free_shown.pop()?;
        let age = self.made[class.type_number() as usize];
        self.shown.push(slot);
        self.put(slot, class, tribe, pos, age)
    }

    fn put(
        &mut self,
        slot: u16,
        class: ThingClass,
        tribe: Option<Tribe>,
        pos: WorldPos,
        age: u8,
    ) -> Option<&mut Thing> {
        if matches!(
            class,
            ThingClass::Scenery(SceneryKind::Tree(_) | SceneryKind::Fire)
        ) {
            self.refill(cell_of(pos));
        }
        if slot < HIGH_POOL_END {
            self.in_use.push(slot);
        }
        if let ThingClass::Marker(7, model) = class {
            self.effects_made.push((model, pos));
        }
        if class.lies_in_a_cell() {
            self.cells[cell_of(pos)].push(slot);
        }
        self.slots[slot as usize] = Some(Thing {
            id: ThingId(slot as u32),
            class,
            tribe,
            pos,
            height: 0,
            angle: 0,
            look: 0,
            dormant: false,
            age,
            motion: None,
            person: None,
            selected: false,
            groups: 0,
            effect: None,
            shot: None,
            stone: None,
            riding: None,
            group: None,
            shape: None,
            building: None,
            timber: None,
            stump: None,
            soul: None,
            flame: None,
            rock: None,
            piece: None,
            ruin: None,
            wants: None,
            fight: None,
            melee: None,
            post: None,
            cast: None,
            figure: None,
            head: None,
            trigger: None,
            discovery: None,
            mark: None,
            shaken_from: None,
            sinking: false,
            vehicle: None,
        });
        self.slots[slot as usize].as_mut()
    }

    pub fn get(&self, id: ThingId) -> Option<&Thing> {
        self.slots.get(id.0 as usize).and_then(Option::as_ref)
    }

    /// To change anything about a thing but where it is; for that there
    /// is [`Things::move_to`].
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

    /// The things only shown, in the order they take their turns, after
    /// the others have had theirs: the newest first.
    pub fn shown_order(&self) -> Vec<ThingId> {
        self.shown
            .iter()
            .rev()
            .map(|&slot| ThingId(slot as u32))
            .collect()
    }

    /// Takes a thing out of the world. Its slot is kept back for
    /// [`SLOT_REST`] turns, so that what still names the thing by its slot
    /// does not find another there; but for one only shown, which is the
    /// next of its pool to be given out.
    pub fn remove(&mut self, id: ThingId) -> Option<Thing> {
        let thing = self.slots.get_mut(id.0 as usize)?.take()?;
        let slot = id.0 as u16;
        if matches!(thing.class, ThingClass::Scenery(_)) {
            self.refill(cell_of(thing.pos));
        }
        self.left_at.insert(id.0, thing.pos);
        self.in_use.retain(|&used| used != slot);
        self.cells[cell_of(thing.pos)].retain(|&there| there != slot);
        if slot >= HIGH_POOL_END {
            // What is only shown gives its slot back at once.
            self.shown.retain(|&used| used != slot);
            self.free_shown.push(slot);
        } else {
            self.leaving.push((slot, SLOT_REST));
            match thing.dormant {
                true => self.gone_dormant.insert(slot),
                false => self.gone_dormant.remove(&slot),
            };
        }
        Some(thing)
    }

    /// The original works a cell's flags out again (`0x44fad0`) as a
    /// tree or a fire is made in it or scenery goes from it, and then any
    /// stone of a site standing there fills it.
    fn refill(&mut self, cell: usize) {
        for at in 0..self.cells[cell].len() {
            let slot = self.cells[cell][at] as usize;
            if let Some(stone) = self.slots[slot]
                .as_mut()
                .and_then(|thing| thing.stone.as_mut())
            {
                stone.fills = true;
            }
        }
    }

    /// Where a thing is, or the one last in its slot stood.
    pub fn last_pos(&self, id: ThingId) -> Option<WorldPos> {
        self.get(id)
            .map(|thing| thing.pos)
            .or_else(|| self.left_at.get(&id.0).copied())
    }

    /// What the original's walk of the things does when the turn of one
    /// removed the one it was to go to next (`0x4ec8aa`): that one is in
    /// the list of things that went (`0x4edcf0`), so the walk goes on
    /// from it to those that went before it, the latest first, counting
    /// each one's age byte up (so its slot is kept back a turn longer)
    /// and giving it a turn that does nothing, having type 0, and ends at
    /// the end of that list. Whether the slot was one going.
    ///
    /// The original skips one whose state byte is 0, as a dormant
    /// thing's is.
    pub fn walk_leaving_from(&mut self, id: ThingId) -> bool {
        let slot = id.0 as u16;
        let Some(from) = self
            .leaving
            .iter()
            .rposition(|&(leaving, _)| leaving == slot)
        else {
            return false;
        };
        for (slot, turns) in &mut self.leaving[..=from] {
            if !self.gone_dormant.contains(slot) {
                *turns += 1;
            }
        }
        true
    }

    /// Makes the lists of the table anew from its slots (`0x4ee300`), as
    /// Armageddon does once it has cleared the world: each slot in turn,
    /// from the lowest, is put at the head of its list. So the things in
    /// use take their turns from the highest slot down, each pool gives
    /// out its highest free slot first, and the slots that were kept back
    /// are free at once (their flag cleared before, as at `0x477c95`).
    pub fn relist(&mut self) {
        self.leaving.clear();
        self.in_use.clear();
        self.shown.clear();
        self.free_low.clear();
        self.free_high.clear();
        self.free_shown.clear();
        for slot in 1..SLOTS as u16 {
            let used = self.slots[slot as usize].is_some();
            match (used, slot >= HIGH_POOL_END) {
                (true, false) => self.in_use.push(slot),
                (true, true) => self.shown.push(slot),
                (false, true) => self.free_shown.push(slot),
                (false, false) if slot < LOW_POOL => self.free_low.push(slot),
                (false, false) => self.free_high.push(slot),
            }
        }
        self.relisted = self.relisted.wrapping_add(1);
    }

    /// How many times the lists have been made anew: the walk of the
    /// things through a turn goes on along the new lists.
    pub fn relisted(&self) -> u32 {
        self.relisted
    }

    /// Counts a turn for the slots that are kept back, and frees those
    /// whose time is up. A freed slot is the next of its pool to be given
    /// out. To be called at the end of every turn.
    pub fn end_turn(&mut self) {
        // The latest to go is counted first, so of two slots freed on the
        // same turn it is the earlier one that is given out first.
        let mut kept = Vec::with_capacity(self.leaving.len());
        for (slot, turns) in std::mem::take(&mut self.leaving).into_iter().rev() {
            if turns > 1 {
                kept.push((slot, turns - 1));
            } else if slot < LOW_POOL {
                self.free_low.push(slot);
            } else if slot < HIGH_POOL_END {
                self.free_high.push(slot);
            } else {
                self.free_shown.push(slot);
            }
        }
        kept.reverse();
        self.leaving = kept;
    }

    /// Moves a thing. In a cell it was not in before, it is the latest
    /// to have come.
    pub fn move_to(&mut self, id: ThingId, pos: WorldPos) {
        let Some(thing) = self.slots.get_mut(id.0 as usize).and_then(Option::as_mut) else {
            return;
        };
        let (from, to) = (cell_of(thing.pos), cell_of(pos));
        thing.pos = pos;
        if from != to && thing.class.lies_in_a_cell() {
            let slot = id.0 as u16;
            let was_there = self.cells[from].iter().position(|&there| there == slot);
            if let Some(place) = was_there {
                self.cells[from].remove(place);
                self.cells[to].push(slot);
            }
        }
    }

    /// Puts back a thing that was copied out with [`Things::get`] and
    /// changed, where it is included.
    pub fn put_back(&mut self, thing: Thing) {
        let id = thing.id;
        let pos = thing.pos;
        let Some(slot) = self.slots.get_mut(id.0 as usize).and_then(Option::as_mut) else {
            return;
        };
        let was = slot.pos;
        *slot = Thing { pos: was, ..thing };
        self.move_to(id, pos);
    }

    /// Takes a thing off the map without ending it, or puts it back.
    /// Nothing looking through its cell finds it meanwhile.
    pub fn set_dormant(&mut self, id: ThingId, dormant: bool) {
        let Some(thing) = self.slots.get_mut(id.0 as usize).and_then(Option::as_mut) else {
            return;
        };
        if thing.dormant == dormant {
            return;
        }
        thing.dormant = dormant;
        let (cell, slot) = (cell_of(thing.pos), id.0 as u16);
        if dormant {
            self.cells[cell].retain(|&there| there != slot);
        } else {
            self.cells[cell].push(slot);
        }
    }

    /// Takes a thing off its cell's list for good, as one that goes into
    /// a building: it stays in the world and takes its turns, but nothing
    /// looking through the cell finds it, wherever it moves.
    pub fn leave_cell(&mut self, id: ThingId) {
        let Some(thing) = self.slots.get(id.0 as usize).and_then(Option::as_ref) else {
            return;
        };
        let (cell, slot) = (cell_of(thing.pos), id.0 as u16);
        self.cells[cell].retain(|&there| there != slot);
    }

    /// Puts a thing that left its cell's list back on it, as one that
    /// comes out of a building.
    pub fn enter_cell(&mut self, id: ThingId) {
        let Some(thing) = self.slots.get(id.0 as usize).and_then(Option::as_ref) else {
            return;
        };
        let (cell, slot) = (cell_of(thing.pos), id.0 as u16);
        if !self.cells[cell].contains(&slot) {
            self.cells[cell].push(slot);
        }
    }

    /// The things in a cell, the one that came last first.
    pub fn in_cell(&self, cx: usize, cz: usize) -> impl Iterator<Item = ThingId> + '_ {
        self.cells[(cz % MAP_SIZE) * MAP_SIZE + cx % MAP_SIZE]
            .iter()
            .rev()
            .map(|&slot| ThingId(slot as u32))
    }

    /// Every thing, by slot.
    pub fn iter(&self) -> impl Iterator<Item = &Thing> {
        self.slots.iter().flatten()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Thing> {
        self.slots.iter_mut().flatten()
    }
}

fn cell_of(pos: WorldPos) -> usize {
    let (cx, cz) = pos.cell();
    cz * MAP_SIZE + cx
}
