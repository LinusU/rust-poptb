//! Boat and balloon huts, and what their workers do. Those who go into
//! one stay on the map: they walk to the hull and round it, and hammer,
//! and the hut sends them out in turn to fetch wood, until there is
//! enough for the vehicle. See "Boat and balloon huts" in
//! `docs/original-engine.md`.

use pop_world::{BuildingKind, Entering, Thing, ThingClass, ThingId, VehicleKind, World, WorldPos};

use crate::build::{self, WoodFor, go_straight, set_off, turn_at_once};
use crate::queue::moved;

/// The stages of going in that are a boat or balloon hut's own, by the
/// original's numbers (`0x2d`).
pub(crate) mod stage {
    /// Just gone in.
    pub const IN: u8 = 10;
    /// At work in it.
    pub const AT_WORK: u8 = 11;
}

/// What one at work in a boat or balloon hut is at, by the original's
/// numbers (`0xa8`).
mod activity {
    /// Sent out for wood: going to the front.
    pub const SENT_OUT: u8 = 0x1f;
    /// Going to the hull.
    pub const TO_HULL: u8 = 0x2f;
    /// Going to somewhere about the hull.
    pub const ROUND_HULL: u8 = 0x30;
    /// Hammering at it.
    pub const HAMMERING: u8 = 0x31;
    /// Out for wood: what fetching it begins with.
    pub const FETCHING: u8 = 2;
}

/// How near the hull one going there has to come, besides the usual
/// `0x38`.
const BY_THE_HULL: i32 = 0x200;
/// How near the front one sent out has to come.
const AT_THE_FRONT: i32 = 0x70;
/// How far about the hull one goes to hammer (`0x24` of the hut's row).
const ROUND_THE_HULL: i32 = 0x80;
/// The least turns one hammers for, and the most more.
const HAMMERS_AT_LEAST: u8 = 0x10;
const HAMMERS_MORE: u32 = 0x1f;
/// The turns of hammering after which the only one in a hut is sent out
/// for wood.
const SENT_OUT_AFTER: i16 = 0x50;

/// The model of what shows a vehicle being made.
const HULL: u8 = 7;

/// How high above the ground those at work in the hut stand (`0x26` of
/// the hut's row).
fn deck(vehicle: VehicleKind) -> i16 {
    match vehicle {
        VehicleKind::Boat => 70,
        VehicleKind::Balloon => 116,
    }
}

/// Where the hull of a hut's vehicle is (`0x409f90`): out from the
/// front, the way the hut faces (a balloon's a quarter turn round), by
/// `0x200` for a boat and `0x500` for a balloon.
fn hull(world: &World, building: ThingId) -> Option<WorldPos> {
    let thing = world.things.get(building)?;
    let ThingClass::Building(kind) = thing.class else {
        return None;
    };
    let (angle, distance) = match kind.makes()? {
        VehicleKind::Boat => (thing.angle, 0x200),
        VehicleKind::Balloon => (thing.angle - 0x200, 0x500),
    };
    let (front, _) = build::building_front_and_yard(world, building)?;
    Some(moved(front, angle & 0x7ff, distance))
}

/// Whether one has come within a reach of where it is going, besides
/// the usual `0x38` on each axis (`0x432da0`).
fn within(thing: &Thing, reach: i32) -> bool {
    thing.person.is_some_and(|person| {
        let (dx, dz) = thing.pos.delta_to(person.goal);
        dx.abs() < reach + 0x38 && dz.abs() < reach + 0x38
    })
}

/// Begins an activity anew.
fn turn_to_part(thing: &mut Thing, activity: u8) {
    if let Some(person) = thing.person.as_mut() {
        person.activity = activity;
        person.fresh = true;
    }
}

/// Whether the activity is new, and if so, that it no longer is.
fn begun(thing: &mut Thing) -> bool {
    let Some(person) = thing.person.as_mut() else {
        return false;
    };
    let fresh = person.fresh;
    person.fresh = false;
    fresh
}

/// A turn of one at work in a boat or balloon hut (`0x4da5b0`). Whether
/// it is done there: only once the hut is gone.
pub(crate) fn work(world: &mut World, thing: &mut Thing, building: ThingId) -> bool {
    let Some(vehicle) = world
        .things
        .get(building)
        .and_then(|target| match target.class {
            ThingClass::Building(kind) if target.building.is_some() => kind.makes(),
            _ => None,
        })
    else {
        return true;
    };
    let Some(person) = thing.person else {
        return true;
    };
    match person.moving_up {
        0 => {
            if person.anew {
                if let Some(person) = thing.person.as_mut() {
                    person.anew = false;
                    person.countdown = 0;
                }
                turn_to_part(thing, activity::TO_HULL);
                if let Some(motion) = thing.motion.as_mut() {
                    motion.entering = Entering::Finished;
                }
            }
            if let Some(person) = thing.person.as_mut() {
                person.perch = deck(vehicle);
            }
            at_the_hull(world, thing, building);
        }
        1 => {
            if person.anew {
                if let Some(person) = thing.person.as_mut() {
                    person.anew = false;
                    person.perch = 0;
                }
                turn_to_part(thing, activity::FETCHING);
                if let Some(motion) = thing.motion.as_mut() {
                    motion.entering = Entering::No;
                }
            }
            if let Some(wood_for) = WoodFor::building(world, building)
                && build::fetch_wood(world, thing, &wood_for)
                && let Some(person) = thing.person.as_mut()
            {
                person.moving_up = 0;
                person.anew = true;
            }
        }
        _ => {}
    }
    false
}

/// A turn of one at work on the hull, or sent out from it.
fn at_the_hull(world: &mut World, thing: &mut Thing, building: ThingId) {
    let Some(person) = thing.person else {
        return;
    };
    let even = thing.age & 1 == 0;
    match person.activity {
        activity::SENT_OUT => {
            if begun(thing) {
                set_off(world, thing);
                if let Some((front, _)) = build::building_front_and_yard(world, building) {
                    go_straight(world, thing, front);
                }
            }
            if even
                && within(thing, AT_THE_FRONT - 0x38)
                && let Some(person) = thing.person.as_mut()
            {
                person.moving_up = 1;
                person.anew = true;
            }
        }
        activity::TO_HULL => {
            if begun(thing) {
                set_off(world, thing);
                if let Some(at) = hull(world, building) {
                    go_straight(world, thing, at);
                }
            }
            if even && within(thing, BY_THE_HULL) {
                turn_to_part(thing, activity::ROUND_HULL);
            }
        }
        activity::ROUND_HULL => {
            if begun(thing)
                && let Some(at) = hull(world, building)
            {
                let angle = (world.random.next() & 0x7ff) as i32;
                go_straight(world, thing, moved(at, angle, ROUND_THE_HULL));
                turn_at_once(thing, angle);
            }
            if even && within(thing, 0x38) {
                turn_to_part(thing, activity::HAMMERING);
            }
        }
        activity::HAMMERING => {
            if begun(thing) {
                if let Some(motion) = thing.motion.as_mut() {
                    motion.speed = 0;
                }
                let turns = (world.random.next() & HAMMERS_MORE) as u8 + HAMMERS_AT_LEAST;
                if let Some(person) = thing.person.as_mut() {
                    person.settling = turns;
                }
            }
            let Some(person) = thing.person.as_mut() else {
                return;
            };
            person.countdown += 1;
            person.settling = person.settling.wrapping_sub(1);
            if person.settling == 0 {
                turn_to_part(thing, activity::TO_HULL);
            }
        }
        _ => {}
    }
}

/// A boat or balloon hut's turn (`0x406600`): with fewer than half of
/// those inside out for wood, the first of the others is sent out; the
/// only one inside is sent out once it has hammered for a while.
pub(crate) fn turn(world: &mut World, id: ThingId, kind: BuildingKind) {
    let Some(vehicle) = kind.makes() else {
        return;
    };
    // What showed the vehicle being made may be gone.
    let hull = world.things.get(id).and_then(|thing| thing.building?.hull);
    if hull.is_some_and(|hull| world.things.get(hull).is_none())
        && let Some(record) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.building.as_mut())
    {
        record.hull = None;
    }
    let Some(record) = world.things.get(id).and_then(|thing| thing.building) else {
        return;
    };
    let inside: Vec<ThingId> = record
        .inside
        .iter()
        .flatten()
        .copied()
        .filter(|&person| world.things.get(person).is_some())
        .collect();
    let out = |world: &World, person: ThingId| {
        world
            .things
            .get(person)
            .and_then(|thing| thing.person)
            .is_some_and(|person| person.moving_up != 0)
    };
    let first_idle = inside.iter().copied().find(|&person| !out(world, person));
    let send = match inside.len() {
        0 => None,
        1 => first_idle.filter(|&person| {
            world
                .things
                .get(person)
                .and_then(|thing| thing.person)
                .is_some_and(|person| person.countdown >= SENT_OUT_AFTER)
        }),
        count => {
            let away = inside.iter().filter(|&&person| out(world, person)).count();
            first_idle.filter(|_| away < count.div_ceil(2))
        }
    };
    if let Some(person) = send
        && let Some(thing) = world.things.get_mut(person)
    {
        turn_to_part(thing, activity::SENT_OUT);
    }
    // With some wood in and some at work on it, the vehicle being made
    // shows (with only one inside it does not).
    if inside.len() >= 2 && first_idle.is_some() && record.sprog != 0 && record.hull.is_none() {
        show_hull(world, id, vehicle);
    }
}

/// Puts up what shows the vehicle being made (type 6, model 7), at the
/// hull, standing as high as those at work on it.
fn show_hull(world: &mut World, id: ThingId, vehicle: VehicleKind) {
    let Some(at) = hull(world, id) else {
        return;
    };
    let Some(shown) = world.things.make(ThingClass::Marker(6, HULL), None, at) else {
        return;
    };
    shown.height = deck(vehicle);
    let shown = shown.id;
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    {
        record.hull = Some(shown);
    }
}
