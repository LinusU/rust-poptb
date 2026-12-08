//! The turn of a finished building, and people going into one. Of the
//! building's turn so far only what a hut does: calling its braves in
//! (`0x4055f0`), and making more (`0x404c80`).
//! See "The finished hut" under "Building" in `docs/original-engine.md`.

use pop_world::thing::effect;
use pop_world::{
    BuildingKind, Entering, Order, PersonKind, Quarter, State, Thing, ThingClass, ThingId, Tribe,
    World, WorldPos,
};

use crate::build::{
    THERE, building_front_and_yard, building_yard, go_straight, near, set_off, turn_to,
};
use crate::motion::{cosine, sine};
use crate::people::{self, cell_middle, go_to};
use crate::{build, census, effects, groups, routes, train, wood};

/// A hut looks for braves to call in every this many turns of its own.
const CALLS_EVERY: u8 = 16;
/// How far beyond its yard the cells it looks in lie, at a quarter turn
/// from the way it faces.
const BEYOND_THE_YARD: i32 = 0x200;
/// A brave is called in only once it has stood at ease longer than this.
const IDLE_ENOUGH: u16 = 0x10;
/// A hut comes nearer to growing every this many turns of its own, by
/// this much for each one inside.
const GROWS_EVERY: u8 = 16;
const GROWTH: i16 = 8;
/// How far a hut comes before it grows (`0x36` of its row: the same for
/// every hut).
const GROWN: i16 = 2400;
/// A hut short of wood to grow sends for some every this many turns of
/// its own.
const SENDS_EVERY: u8 = 128;
/// A hut comes nearer to making a brave every this many turns of its
/// own, by this much and as much again for each one inside.
const SPROGS_EVERY: u8 = 4;
const SPROG_STEP: i16 = 2;
/// How far short of making a brave a hut is when it is finished.
pub(crate) const SPROG_HEAD_START: i32 = 0x36;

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

/// How many people a building holds (the byte at `0x20` of the
/// building's row, `0x5a7228`).
pub(crate) fn room(kind: BuildingKind) -> usize {
    match kind {
        BuildingKind::SmallHut => 3,
        BuildingKind::MediumHut | BuildingKind::BoatHut => 4,
        BuildingKind::LargeHut => 5,
        // The rows say 5 for the temple and the trainers, but in the game
        // they hold 1 (whatever sets that has not been found).
        BuildingKind::Temple
        | BuildingKind::SpyTrainer
        | BuildingKind::WarriorTrainer
        | BuildingKind::FirewarriorTrainer
        | BuildingKind::GuardTower
        | BuildingKind::Prison => 1,
        BuildingKind::BalloonHut => 6,
        BuildingKind::VaultOfKnowledge => 0,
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
    build::keep_ground(world, id);
    forget_the_coming(world, id);
    let Some(thing) = world.things.get(id) else {
        return;
    };
    if thing.building.is_none_or(|record| record.under_way) {
        return;
    }
    if kind.trains().is_some() {
        train::turn(world, id, kind);
    } else if kind.is_hut() {
        if age % CALLS_EVERY == 0 {
            call_in(world, id, kind);
        }
        grow(world, id, kind);
        sprog(world, id, kind);
    }
    if age % SMOKES_EVERY == 0 {
        smoke(world, id);
    }
}

/// Every sixteenth turn of its own a hut that can grow comes 8 nearer to
/// it for each one inside, up to 2400 (`0x36` of its row), and once there
/// with all the wood the next size takes lying at its yard, it grows.
/// Every 128th turn, three quarters of the way there and short of wood,
/// it sends one of those inside to fetch some (`0x4050c0`).
fn grow(world: &mut World, id: ThingId, kind: BuildingKind) {
    let Some(next) = kind.grows_into() else {
        return;
    };
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let age = thing.age;
    if age % GROWS_EVERY != 0 {
        return;
    }
    let Some(record) = thing.building.as_mut() else {
        return;
    };
    let inside = record.people_inside() as i16;
    if inside == 0 {
        record.no_wood = false;
        return;
    }
    record.growth += GROWTH * inside;
    let mut grown = false;
    if record.growth >= GROWN {
        record.growth = GROWN;
        grown = wood_wanted(world, id, next) == 0;
    }
    if grown {
        build::grow_hut(world, id, next);
        return;
    }
    if age % SENDS_EVERY != 0 {
        return;
    }
    let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    else {
        return;
    };
    record.no_wood = false;
    if record.growth >= GROWN * 12 / 16 && wood_wanted(world, id, next) > 0 {
        send_for_wood(world, id);
    }
}

/// How much more wood a hut wants lying at its yard to grow into the
/// next size: what that takes, less what lies there (`0x40b4f0`).
fn wood_wanted(world: &World, id: ThingId, next: BuildingKind) -> i16 {
    let lying = building_yard(world, id).map_or(0, |yard| wood::lying_in(world, Quarter::of(yard)));
    (world.rules.wood_for(next) - lying).max(0)
}

/// Has the first brave inside a hut fetch wood for it to grow with, once
/// the search for wood at its yard has found some that does not lie there
/// already.
fn send_for_wood(world: &mut World, id: ThingId) {
    let Some(record) = world.things.get(id).and_then(|thing| thing.building) else {
        return;
    };
    let Some(brave) = record.inside.into_iter().flatten().find(|&person| {
        world
            .things
            .get(person)
            .is_some_and(|thing| thing.class == ThingClass::Person(PersonKind::Brave))
    }) else {
        return;
    };
    let (Some(yard), Some(asker)) = (building_yard(world, id), world.things.get(brave).cloned())
    else {
        return;
    };
    let angle = world.things.get(id).map_or(0, |thing| thing.angle);
    let mut cached = record.wood_search;
    let search = wood::search_for(world, &mut cached, Quarter::of(yard), angle, &asker);
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    {
        record.wood_search = cached;
    }
    let Some(index) = search else {
        return;
    };
    let search = &mut world.wood.searches[index];
    if !search.elsewhere {
        set_no_wood(world, id);
        return;
    }
    search.idle = 0;
    if search.unchecked > 0 {
        return;
    }
    match wood::ask(world, index, brave, true) {
        wood::Found::Wood(found) => {
            let Some(at) = world.things.get(found).map(|wood| wood.pos) else {
                return;
            };
            send(world, brave, id, at);
        }
        wood::Found::Nothing => set_no_wood(world, id),
        _ => {}
    }
}

/// Sends a brave out of a hut for the wood near a place: it is to fetch
/// it, bring it in, and see to the hut. What it was told before is
/// taken away.
fn send(world: &mut World, brave: ThingId, hut: ThingId, at: WorldPos) {
    let Some(person) = world
        .things
        .get_mut(brave)
        .and_then(|thing| thing.person.as_mut())
    else {
        return;
    };
    person.give(Order::Fetch(at, None));
    person.queue(1, Order::Enter(hut));
    person.queue(2, Order::Build(hut));
    person.new_order = true;
}

fn set_no_wood(world: &mut World, id: ThingId) {
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    {
        record.no_wood = true;
    }
}

/// Every fourth turn of its own, while its tribe has room for more, a hut
/// comes nearer to making a brave: 2, and 2 more for each one inside it.
/// Once it gets to the time the tribe's numbers give, it makes one, and
/// starts again from nothing (`0x404c80`). With no room it starts again.
fn sprog(world: &mut World, id: ThingId, kind: BuildingKind) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(tribe) = thing.tribe else {
        return;
    };
    if thing.age % SPROGS_EVERY != 0 {
        return;
    }
    let room = census::has_room(world, tribe);
    let time = world
        .rules
        .sprog_time(kind, census::heads(world, tribe))
        .min(i16::MAX as i32) as i16;
    let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    else {
        return;
    };
    if !room {
        record.sprog = 0;
        return;
    }
    record.sprog += SPROG_STEP * (record.people_inside() as i16 + 1);
    if record.sprog < time {
        return;
    }
    record.sprog = 0;
    make_brave(world, id, tribe);
}

/// A hut makes a brave at its front (`0x404c80`). A wild man goes for it,
/// the one counted last. A spark shows at its yard, and the brave is to
/// rest beyond the yard, where the hut looks for braves to call in.
fn make_brave(world: &mut World, id: ThingId, tribe: Tribe) {
    let Some(hut) = world.things.get(id) else {
        return;
    };
    let angle = hut.angle;
    let Some((front, yard)) = building_front_and_yard(world, id) else {
        return;
    };
    let Some(brave) = people::make(world, PersonKind::Brave, tribe, front, angle) else {
        return;
    };
    // The wild man counted last dies for it, unless he is being won
    // over by a tribe (state 32).
    if let Some(wild) = world.last_wild_man
        && world
            .things
            .get(wild)
            .and_then(|thing| thing.person)
            .is_some_and(|person| person.state != State(32))
    {
        people::kill(world, wild);
    }
    effects::sparkle(world, tribe, yard);
    let beyond = beyond_the_yard(world, id, yard);
    let rest = cell_middle(rest_at(world, beyond));
    if let Some(person) = world
        .things
        .get_mut(brave)
        .and_then(|thing| thing.person.as_mut())
    {
        person.rest = rest;
        person.spot_slot = 0;
        person.spot_sharers = 0;
    }
}

/// The place beyond a hut's yard, at a quarter turn from the way it
/// faces, round which it calls its braves in.
pub(crate) fn beyond_the_yard(world: &World, id: ThingId, yard: WorldPos) -> WorldPos {
    let angle = world.things.get(id).map_or(0, |hut| hut.angle);
    let quarter = (angle + 0x200) & 0x7ff;
    yard.offset(
        (sine(quarter) * BEYOND_THE_YARD) >> 16,
        (cosine(quarter) * BEYOND_THE_YARD) >> 16,
    )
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
    let tribe = hut.tribe;
    let Some(yard) = building_yard(world, id) else {
        return;
    };
    let (cx, cz) = beyond_the_yard(world, id, yard).cell();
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
        person.give(Order::Enter(hut));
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
    /// Just taken into a trainer.
    pub const TAKEN: u8 = 12;
    /// Standing in a trainer.
    pub const IN_TRAINING: u8 = 13;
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
            // What wood it carries it lays down here (`0x4d58c0`).
            wood::lay_down(world, thing);
        }
        return false;
    }
    // With the building full it gives up, at the yard or on the way to
    // the door.
    if record.people_inside() >= room(kind) {
        return matches!(at, stage::AT_YARD | stage::TO_DOOR);
    }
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
            false
        }
        stage::TO_DOOR => {
            let goal = thing.person.map_or(thing.pos, |person| person.goal);
            if thing.age & 1 == 0 && near(goal, thing.pos, THERE) {
                // One taken into a trainer keeps its order while it is
                // trained.
                if kind.trains().is_some() {
                    train::take_in(world, thing, building);
                    thing.person.as_mut().unwrap().stage = stage::TAKEN;
                    return false;
                }
                take_in(world, thing, building);
                return true;
            }
            false
        }
        stage::TAKEN => {
            thing.person.as_mut().unwrap().stage = stage::IN_TRAINING;
            if let Some(motion) = thing.motion.as_mut() {
                motion.speed = 0;
            }
            false
        }
        _ => false,
    }
}

/// Where one rests that is done with its order where it stands, or has
/// none: where it stands, or by the yard of a building it stands in.
pub(crate) fn rest_after(world: &World, thing: &Thing) -> WorldPos {
    rest_at(world, thing.pos)
}

/// A place to rest at, or the yard of a building that stands there
/// (`0x4044b0`).
pub(crate) fn rest_at(world: &World, at: WorldPos) -> WorldPos {
    let (cx, cz) = at.cell();
    world
        .land
        .built(cx as i32, cz as i32)
        .and_then(|built| building_yard(world, built.building))
        .unwrap_or(at)
}

/// One inside a building that begins an order comes out of it, unless
/// the order is to go into that building (`0x43d510`).
pub(crate) fn leave_for_order(world: &mut World, thing: &mut Thing) {
    let Some(person) = thing.person else {
        return;
    };
    if !person.inside {
        return;
    }
    let building = world
        .things
        .iter()
        .find(|other| {
            other
                .building
                .is_some_and(|record| record.inside.contains(&Some(thing.id)))
        })
        .map(|other| other.id);
    let Some(building) = building else {
        return;
    };
    if person.order() == Some(Order::Enter(building)) {
        return;
    }
    leave(world, thing, building);
    if let Some(person) = thing.person.as_mut() {
        person.new_order = false;
    }
}

/// A person comes out of a building (`0x407490`): it is back on the map
/// where it stood, and is to rest beyond the building's yard, where the
/// hut calls its braves in from, facing there.
pub(crate) fn leave(world: &mut World, thing: &mut Thing, building: ThingId) {
    let Some(record) = world
        .things
        .get_mut(building)
        .and_then(|target| target.building.as_mut())
    else {
        return;
    };
    let Some(place) = record
        .inside
        .iter_mut()
        .find(|place| **place == Some(thing.id))
    else {
        return;
    };
    *place = None;
    // A hut that is to grow looks for wood again.
    record.no_wood = false;
    if let Some(motion) = thing.motion.as_mut() {
        motion.held = false;
    }
    if let Some(person) = thing.person.as_mut() {
        person.inside = false;
    }
    thing.height = world.land.height_at(thing.pos);
    world.things.enter_cell(thing.id);
    let Some(yard) = building_yard(world, building) else {
        return;
    };
    let beyond = beyond_the_yard(world, building, yard);
    if let Some(person) = thing.person.as_mut() {
        person.rest = cell_middle(beyond);
        person.spot_slot = 0;
        person.spot_sharers = 0;
        person.new_order = true;
    }
    // It faces the place itself, not the middle of its cell.
    turn_to(thing, beyond);
    smoke(world, building);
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
    if let Some((at, height)) = perch(world, building) {
        // One going up a guard tower stays on the map, on watch at the
        // top (`0x40a3f0`, `0x4ee580`).
        thing.pos = at;
        if let Some(person) = thing.person.as_mut() {
            person.perch = height;
        }
    } else {
        world.things.leave_cell(thing.id);
    }
    smoke(world, building);
}

/// Where one on watch in a building stands, and how high above the
/// ground, if the building is a guard tower.
fn perch(world: &World, building: ThingId) -> Option<(WorldPos, i16)> {
    let target = world.things.get(building)?;
    let ThingClass::Building(kind @ BuildingKind::GuardTower) = target.class else {
        return None;
    };
    let corner = target.building.as_ref()?.corner;
    let tribe = target.tribe?;
    world
        .shapes
        .place_on(kind, tribe.index(), target.look, corner, target.angle, 1)
}

/// How often a building looks whether its smoke is right, besides as
/// one goes in or comes out.
const SMOKES_EVERY: u8 = 32;

/// Puts up, changes or takes away the smoke of a building of the
/// player's (`0x40c4e0`): [`effect::SMOKE_FULL`] when it is full, and
/// [`effect::SMOKE`] when it has people in but room for more, at the
/// place on it its row says. The original smokes for the tribe played
/// at this computer; here that is the tribe a human plays.
pub(crate) fn smoke(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (ThingClass::Building(kind), Some(tribe), Some(record)) =
        (thing.class, thing.tribe, thing.building)
    else {
        return;
    };
    let Some(place) = kind.chimney() else {
        return;
    };
    if world.tribes[tribe.index()].player != train::HUMAN {
        return;
    }
    let (look, angle) = (thing.look, thing.angle);
    let room = room(kind);
    let count = record.people_inside();
    let mut smoke = record.smoke;
    if let Some(shown) = smoke {
        let wrong = match world.things.get(shown).map(|shown| shown.class) {
            Some(ThingClass::Marker(7, effect::SMOKE_FULL)) => count != room,
            Some(ThingClass::Marker(7, effect::SMOKE)) => count >= room || count == 0,
            Some(_) => true,
            None => {
                smoke = None;
                false
            }
        };
        if wrong {
            world.things.remove(shown);
            smoke = None;
        }
    }
    if smoke.is_none() && count > 0 {
        let model = if count >= room {
            effect::SMOKE_FULL
        } else {
            effect::SMOKE
        };
        smoke = world
            .shapes
            .place_on(kind, tribe.index(), look, record.corner, angle, place)
            .and_then(|(at, height)| {
                let height = world.land.height_at(at) + height;
                effects::smoke(world, model, tribe, at, height)
            });
    }
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    {
        record.smoke = smoke;
    }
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
