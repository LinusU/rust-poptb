//! The ways across the land that walkers have found.
//!
//! A way is found once and walked by everyone going the same way: the
//! original keeps them in a table, and so that two games stay in step a
//! way has to get the same slot of it in both.

use crate::Quarter;

/// Slots of the table. Slot 0 is never used, and neither is the last.
pub const ROUTE_SLOTS: usize = 400;
/// A route holds no more places than this. A longer way is walked a
/// stretch at a time.
pub const LONGEST_ROUTE: usize = 23;
/// How many searches that found no way are remembered.
pub const DEAD_ENDS: usize = 8;

/// A way from one place to another, as places to walk to in turn.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Route {
    /// How many people are walking it. With none the slot is free.
    pub walkers: i16,
    pub from: Quarter,
    pub to: Quarter,
    /// One walks to the middle of the cell of each.
    pub places: Vec<Quarter>,
    /// Which of the places are over water, a bit each, the first place
    /// the lowest. (The route's flag 1 says some of it is.)
    pub afloat: u32,
    /// Whether it goes to a vehicle to get into (flag 2).
    pub to_vehicle: bool,
    /// Taken by one who was stuck, found it, and is yet to be sent on its
    /// way (bit 2 of `0x02`, `0x4ea400`): sending keeps to it.
    pub kept: bool,
}

/// A search that found no way, kept so that it is not made again at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DeadEnd {
    /// Turns it is remembered for yet; none, and it is forgotten.
    pub turns_left: u16,
    /// The cells it was between, as the first quarter of each.
    pub from: Quarter,
    pub to: Quarter,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Routes {
    slots: Vec<Route>,
    /// The slot last given to a new route. The next is looked for after
    /// it.
    pub last_made: u16,
    /// The slot of the route that someone last set out on. Routes to
    /// share are looked for from it backwards.
    pub last_taken: u16,
    /// How many routes have walkers.
    pub in_use: u16,
    /// How many searches each tribe has made this turn.
    pub searches: [u16; 4],
    pub dead_ends: [DeadEnd; DEAD_ENDS],
}

impl Default for Routes {
    fn default() -> Self {
        Self::new()
    }
}

impl Routes {
    pub fn new() -> Self {
        Self {
            slots: vec![Route::default(); ROUTE_SLOTS + 1],
            last_made: 0,
            last_taken: 0,
            in_use: 0,
            searches: [0; 4],
            dead_ends: [DeadEnd::default(); DEAD_ENDS],
        }
    }

    pub fn get(&self, slot: u16) -> Option<&Route> {
        self.slots.get(slot as usize).filter(|_| slot != 0)
    }

    /// Puts a route in a slot, as it is.
    pub fn set(&mut self, slot: u16, route: Route) {
        if let Some(place) = self.slots.get_mut(slot as usize) {
            *place = route;
        }
    }

    /// The routes that have walkers, with their slots.
    pub fn walked(&self) -> impl Iterator<Item = (u16, &Route)> {
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, route)| route.walkers != 0)
            .map(|(slot, route)| (slot as u16, route))
    }

    /// The first free slot after the one last given out, which it then
    /// is.
    pub fn free_slot(&mut self) -> Option<u16> {
        let last = ROUTE_SLOTS as u16 - 1;
        let mut slot = self.last_made;
        for _ in 0..ROUTE_SLOTS {
            slot = if slot >= last { 1 } else { slot + 1 };
            if self.slots[slot as usize].walkers == 0 {
                self.last_made = slot;
                return Some(slot);
            }
        }
        None
    }

    /// Counts one more walker on a route.
    pub fn join(&mut self, slot: u16) {
        self.last_taken = slot;
        let route = &mut self.slots[slot as usize];
        if route.walkers <= 0 {
            self.in_use += 1;
        }
        route.walkers += 1;
    }

    /// Marks whether the next sending of one who walks a route is to
    /// keep to it.
    pub fn keep(&mut self, slot: u16, kept: bool) {
        if let Some(route) = self.slots.get_mut(slot as usize) {
            route.kept = kept;
        }
    }

    /// Counts one walker fewer on a route.
    pub fn leave(&mut self, slot: u16) {
        let Some(route) = self.slots.get_mut(slot as usize) else {
            return;
        };
        if route.walkers >= 1 {
            route.walkers -= 1;
            if route.walkers <= 0 {
                self.in_use = self.in_use.wrapping_sub(1);
            }
        }
    }

    /// The slots that a route to share is looked for in: as many as there
    /// are routes with walkers, from the one last taken backwards, whether
    /// or not they have walkers themselves.
    pub fn lately_taken(&self) -> impl Iterator<Item = u16> + '_ {
        let mut slot = self.last_taken;
        (0..self.in_use).map(move |_| {
            if slot < 1 {
                slot = ROUTE_SLOTS as u16;
            }
            let at = slot;
            slot -= 1;
            at
        })
    }
}
