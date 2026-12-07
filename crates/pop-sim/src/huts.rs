//! The turn of a finished building, and people going into one. Of the
//! building's turn so far only a hut calling its braves in (`0x4055f0`).
//! See "The finished hut" under "Building" in `docs/original-engine.md`.

use pop_world::{
    BuildingKind, Entering, Order, PersonKind, State, Thing, ThingClass, ThingId, World, WorldPos,
};

use crate::build::{
    THERE, building_front_and_yard, building_yard, go_straight, near, set_off, turn_to,
};
use crate::motion::{cosine, sine};
use crate::people::go_to;
use crate::{groups, routes};

/// A hut looks for braves to call in every this many turns of its own.
const CALLS_EVERY: u8 = 16;
/// How far beyond its yard the cells it looks in lie, at a quarter turn
/// from the way it faces.
const BEYOND_THE_YARD: i32 = 0x200;
/// A brave is called in only once it has stood at ease longer than this.
const IDLE_ENOUGH: u16 = 0x10;

/// The cells a hut looks in for braves, round the one beyond its yard,
/// in the order it looks: the ring of eight from the cell before and to
/// the left, and that cell itself last.
const AROUND: [(i32, i32); 9] = [
    (-1, 1),
    (0, 1),
    (1, 1),
    (1, 0),
    (1, -1),
    (0, -1),
    (-1, -1),
    (-1, 0),
    (0, 0),
];

/// How many people a hut holds (the byte at `0x20` of the building's row,
/// `0x5a7228`).
fn room(kind: BuildingKind) -> usize {
    match kind {
        BuildingKind::SmallHut => 3,
        BuildingKind::MediumHut => 4,
        BuildingKind::LargeHut => 5,
        _ => 0,
    }
}

/// The states a person may be called in from: those of having nothing
/// to do (flag 8 of the state's row, `0x5a6f79`).
fn free(state: State) -> bool {
    matches!(state.0, 1 | 13 | 17 | 18 | 19 | 21 | 30)
}

/// A finished building's turn.
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let ThingClass::Building(kind) = thing.class else {
        return;
    };
    let age = thing.age;
    forget_the_coming(world, id);
    let Some(thing) = world.things.get(id) else {
        return;
    };
    if thing.building.is_none_or(|record| record.under_way) {
        return;
    }
    if kind.is_hut() && age % CALLS_EVERY == 0 {
        call_in(world, id, kind);
    }
}

/// Every sixteenth turn a hut with room looks round beyond its yard for
/// a brave of its tribe with nothing to do, and calls the first it finds
/// in.
fn call_in(world: &mut World, id: ThingId, kind: BuildingKind) {
    let Some(hut) = world.things.get(id) else {
        return;
    };
    let Some(record) = hut.building else {
        return;
    };
    if record.people_inside() + record.coming.max(0) as usize >= room(kind) || record.crowded {
        return;
    }
    let (tribe, angle) = (hut.tribe, hut.angle);
    let Some(yard) = building_yard(world, id) else {
        return;
    };
    let quarter = (angle + 0x200) & 0x7ff;
    let middle = yard.offset(
        (sine(quarter) * BEYOND_THE_YARD) >> 16,
        (cosine(quarter) * BEYOND_THE_YARD) >> 16,
    );
    let (cx, cz) = middle.cell();
    let called = AROUND.iter().find_map(|&(dx, dz)| {
        let (x, z) = (
            (cx as i32 + dx).rem_euclid(128) as usize,
            (cz as i32 + dz).rem_euclid(128) as usize,
        );
        world.things.in_cell(x, z).find(|&other| {
            world
                .things
                .get(other)
                .is_some_and(|thing| thing.tribe == tribe && callable(thing))
        })
    });
    if let Some(brave) = called {
        call(world, brave, id);
    }
}

/// Whether a person may be called into a hut: a brave standing about
/// with nothing to do, and long enough.
fn callable(thing: &Thing) -> bool {
    let (Some(person), Some(motion)) = (thing.person, thing.motion) else {
        return false;
    };
    thing.class == ThingClass::Person(PersonKind::Brave)
        && !thing.dormant
        && free(person.state)
        && motion.speed == 0
        && person.idle > IDLE_ENOUGH
}

/// Calls a brave into a hut: what it was told before is taken away, and
/// it turns to going in when its turn comes (`0x43b180`).
fn call(world: &mut World, brave: ThingId, hut: ThingId) {
    let Some(thing) = world.things.get_mut(brave) else {
        return;
    };
    groups::leave(thing, &world.rules, &mut world.random);
    if let Some(person) = thing.person.as_mut() {
        person.order = Some(Order::Enter(hut));
        person.new_order = true;
    }
}

/// Every turn of a building, finished or not: those who came up to its
/// door are forgotten after a while (`0x403280`). With more come than it
/// holds, one is forgotten every eighth turn until none are left.
fn forget_the_coming(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let age = thing.age;
    let Some(record) = thing.building.as_mut() else {
        return;
    };
    if record.crowded {
        if record.coming == 0 {
            record.crowded = false;
        } else if age & 7 == 0 {
            record.coming -= 1;
        }
    } else if record.coming_for > 0 {
        record.coming_for -= 1;
        if record.coming_for == 0 {
            record.coming = 0;
        }
    }
}

/// What one going into a building is at: the original's stage (`0x2d`).
mod stage {
    /// Just told.
    pub const TOLD: u8 = 0;
    /// Walking to the building's yard.
    pub const TO_YARD: u8 = 1;
    /// At the yard.
    pub const AT_YARD: u8 = 4;
    /// Walking straight to the door.
    pub const TO_DOOR: u8 = 5;
}

/// What the countdown of one going into a building is set to as it
/// begins; nothing counts it down after.
const TOLD_COUNTDOWN: i16 = 0x100;

/// A turn of going into a building (order kind 8, `0x434610`): to its
/// yard, then straight to its door, and in. Whether it is done with the
/// order, in or not.
pub(crate) fn go_in(world: &mut World, thing: &mut Thing, building: ThingId) -> bool {
    let Some(person) = thing.person else {
        return true;
    };
    // Looking for company is only for the walk to the yard.
    if let Some(person) = thing.person.as_mut() {
        person.groups = false;
    }
    let Some(target) = world.things.get(building) else {
        return true;
    };
    let (Some(record), ThingClass::Building(kind)) = (target.building, target.class) else {
        return true;
    };
    if record.under_way {
        return true;
    }
    if person.stage == stage::TOLD {
        let person = thing.person.as_mut().unwrap();
        person.work = Some(building);
        person.countdown = TOLD_COUNTDOWN;
        person.stage = stage::TO_YARD;
        let (cx, cz) = thing.pos.cell();
        let here = world
            .land
            .built(cx as i32, cz as i32)
            .map(|built| built.building);
        if here == Some(building) {
            // Already by it: straight on to the door.
            person.stage = stage::AT_YARD;
        } else if let Some(yard) = building_yard(world, building) {
            go_to(world, thing, yard);
            set_off(world, thing);
        }
    }
    let at = thing.person.map_or(stage::TOLD, |person| person.stage);
    if at == stage::TO_YARD {
        let person = thing.person.as_mut().unwrap();
        person.groups = true;
        if thing.age & 1 == 0 && near(person.goal, thing.pos, THERE) {
            person.stage = stage::AT_YARD;
            // (What wood it carries it would lay down here, `0x4d58c0`.)
        }
        return false;
    }
    let full = record.people_inside() >= room(kind);
    match at {
        stage::AT_YARD => {
            thing.person.as_mut().unwrap().stage = stage::TO_DOOR;
            set_off(world, thing);
            let Some((door, _)) = building_front_and_yard(world, building) else {
                return true;
            };
            turn_to(thing, door);
            if let Some(motion) = thing.motion.as_mut() {
                motion.entering = Entering::Finished;
            }
            go_straight(world, thing, door);
            let Some(record) = world
                .things
                .get_mut(building)
                .and_then(|target| target.building.as_mut())
            else {
                return true;
            };
            if record.coming as usize >= room(kind) {
                return true;
            }
            if !record.crowded {
                record.coming_for = 16;
                if record.coming < 0x78 {
                    record.coming += 1;
                }
                if record.coming as usize > room(kind) {
                    record.crowded = true;
                }
            }
            full
        }
        stage::TO_DOOR => {
            if full {
                return true;
            }
            let goal = thing.person.map_or(thing.pos, |person| person.goal);
            if thing.age & 1 == 0 && near(goal, thing.pos, THERE) {
                take_in(world, thing, building);
                return true;
            }
            false
        }
        _ => false,
    }
}

/// Where one rests that is done with its order where it stands, or has
/// none: where it stands, or by the yard of a building it stands in.
pub(crate) fn rest_after(world: &World, thing: &Thing) -> WorldPos {
    let (cx, cz) = thing.pos.cell();
    world
        .land
        .built(cx as i32, cz as i32)
        .and_then(|built| building_yard(world, built.building))
        .unwrap_or(thing.pos)
}

/// A person goes into a building (`0x407150`): it takes the first free
/// place there, its orders are taken away, it stands still and is off
/// the map.
fn take_in(world: &mut World, thing: &mut Thing, building: ThingId) {
    let Some(record) = world
        .things
        .get_mut(building)
        .and_then(|target| target.building.as_mut())
    else {
        return;
    };
    let Some(place) = record.inside.iter_mut().find(|place| place.is_none()) else {
        return;
    };
    *place = Some(thing.id);
    groups::leave(thing, &world.rules, &mut world.random);
    if let Some(motion) = thing.motion.as_mut() {
        motion.held = true;
    }
    if let Some(person) = thing.person.as_mut() {
        person.inside = true;
    }
    world.things.leave_cell(thing.id);
}

/// How long one inside a building stands before it stands still: the
/// length of its walking animation (`0x4d3250`), six turns for a brave.
pub(crate) const SETTLING_IN: i16 = 6;

/// Going into state 21, of being inside a building. It is marked as
/// having a spot, though it stands on none.
pub(crate) fn begin_inside(world: &mut World, thing: &mut Thing) {
    routes::give_up(&mut world.routes, thing);
    if let Some(motion) = thing.motion.as_mut() {
        motion.speed = 0;
    }
    if let Some(person) = thing.person.as_mut() {
        person.countdown = SETTLING_IN;
        person.has_spot = true;
    }
}

/// A turn of being inside a building: it settles, and then stays.
pub(crate) fn inside(thing: &mut Thing) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    person.countdown -= 1;
    if person.countdown <= 0 {
        person.countdown = 0;
        if let Some(motion) = thing.motion.as_mut() {
            motion.speed = 0;
        }
    }
}
