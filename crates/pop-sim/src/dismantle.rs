//! Dismantling a building: the packet that sets one to be taken down or
//! keeps it (`0x40a0c0`), and the order of kind 10 its braves carry out
//! (`0x497a30`).
//!
//! While a building is to be dismantled, an order to go into it or to
//! build it is one to dismantle it. A brave under it walks to the yard,
//! in to the front, lets out those inside, steps off a drawn way and
//! chops. Each load it takes brings the building back to a shape that
//! holds that much less, and it lays the wood down at the yard. With no
//! wood left the building and its shape are gone.

use pop_world::land::Entering;
use pop_world::person::{ORDERS, State};
use pop_world::{BuildingKind, Order, PersonKind, Thing, ThingClass, ThingId, World, WorldPos};

use crate::{build, downfall, huts, people, wood};

/// The stages of one dismantling (`0x2d`).
mod stage {
    pub const TOLD: u8 = 0;
    pub const TO_YARD: u8 = 1;
    pub const TO_FRONT: u8 = 2;
    pub const CHOPPING: u8 = 3;
    pub const LEAVING: u8 = 4;
    pub const STEPPING_OFF: u8 = 5;
}

/// How near its yard, or the place it steps off to, is there.
const THERE: i32 = 0x70;
/// How near the front it is near enough to turn the others out.
const AT_FRONT: i32 = 0x238;
/// How near the yard it is done, the building gone.
const LEFT: i32 = 0x38;
/// A bout of chopping: so many turns, and a draw `& 0x1f` more.
const CHOPS: i16 = 0x20;

/// How far from the front of a building one steps off to chop at it (the
/// word at `0x22` of the building's row from `0x5a7228`).
fn stands_off(kind: BuildingKind) -> i32 {
    match kind.number() {
        4 | 10 | 12 => 0x20,
        1..=3 => 0x100,
        11 | 13.. => 0x100,
        _ => 0x200,
    }
}

/// The building an order is about, if it is one to go into or to build.
fn building_of(world: &World, order: Order) -> Option<ThingId> {
    match order {
        Order::Enter(building) => Some(building),
        Order::Build(shape) => world.things.get(shape)?.shape?.building,
        _ => None,
    }
}

/// What an order given means (`0x438730`): one to go into or to build a
/// building to be dismantled is one to dismantle it.
pub(crate) fn meant(world: &World, order: Order) -> Order {
    building_of(world, order)
        .filter(|&building| {
            world
                .things
                .get(building)
                .and_then(|thing| thing.building)
                .is_some_and(|record| record.dismantling)
        })
        .map_or(order, Order::Dismantle)
}

/// Sets a building to be dismantled, or keeps it (`0x40a0c0`). Set so,
/// every order to go into it or build it is made one to dismantle it,
/// and those inside come out with that order. Kept, the orders to
/// dismantle it are cancelled.
pub(crate) fn set(world: &mut World, building: ThingId, dismantling: bool) {
    let Some(thing) = world.things.get_mut(building) else {
        return;
    };
    let tribe = thing.tribe;
    let Some(record) = thing.building.as_mut() else {
        return;
    };
    record.dismantling = dismantling;
    let inside = record.inside;
    let everyone: Vec<ThingId> = world.things.iter().map(|thing| thing.id).collect();
    for id in everyone {
        let Some(thing) = world.things.get(id) else {
            continue;
        };
        let (own, Some(mut person)) = (thing.tribe == tribe, thing.person) else {
            continue;
        };
        let current = person.at as usize % ORDERS;
        for place in 0..ORDERS {
            let Some(order) = person.orders[place] else {
                continue;
            };
            if dismantling && building_of(world, order) == Some(building) {
                person.orders[place] = Some(Order::Dismantle(building));
                if place == current && own && person.state == State::UNDER_ORDERS {
                    person.new_order = true;
                }
            } else if !dismantling && order == Order::Dismantle(building) {
                person.cancelled |= 1 << place;
            }
        }
        if let Some(thing) = world.things.get_mut(id) {
            thing.person = Some(person);
        }
    }
    if !dismantling {
        return;
    }
    for id in inside.into_iter().flatten() {
        let Some(mut thing) = world.things.get(id).cloned() else {
            continue;
        };
        huts::leave(world, &mut thing, building);
        if let Some(person) = thing.person.as_mut() {
            person.give(Order::Dismantle(building));
        }
        if let Some(motion) = thing.motion.as_mut() {
            people::settle(motion);
        }
        if let ThingClass::Person(kind) = thing.class
            && thing
                .person
                .is_some_and(|person| !people::past_saving(person.state))
        {
            let state = people::default_state(world, kind);
            people::enter(world, &mut thing, state);
        }
        world.things.put_back(thing);
    }
}

/// A turn of dismantling (`0x497a30`). Whether it is done.
pub(crate) fn turn(world: &mut World, thing: &mut Thing, building: ThingId) -> bool {
    let (ThingClass::Person(kind), Some(person)) = (thing.class, thing.person) else {
        return true;
    };
    let Some(target) = world.things.get(building) else {
        return true;
    };
    let (ThingClass::Building(built), tribe) = (target.class, target.tribe) else {
        return true;
    };
    if person.stage == stage::TOLD {
        // Only a brave, and no ghost, of the building's tribe.
        if kind != PersonKind::Brave || person.ghost || thing.tribe != tribe {
            return true;
        }
        let Some(yard) = build::building_yard(world, building) else {
            return true;
        };
        let (cx, cz) = thing.pos.cell();
        let inside = world
            .land
            .built(cx as i32, cz as i32)
            .is_some_and(|there| there.building == building);
        let person = thing.person.as_mut().unwrap();
        person.work = Some(building);
        person.rest = people::cell_middle(yard);
        person.spot_slot = 0;
        person.spot_sharers = 0;
        person.stage = if inside && person.wood == 0 {
            stage::TO_FRONT
        } else {
            stage::TO_YARD
        };
        person.entered = true;
    }
    let person = thing.person.as_mut().unwrap();
    // As each stage begins it sets itself up.
    let (at, fresh) = (person.stage, person.entered);
    person.entered = false;
    // While it is on its way it may walk into the building.
    if let Some(motion) = thing.motion.as_mut() {
        motion.entering = if at == stage::CHOPPING {
            Entering::No
        } else {
            Entering::Its
        };
    }
    let near = |thing: &Thing, reach: i32| {
        let goal = thing.person.map_or(thing.pos, |person| person.goal);
        build::near(goal, thing.pos, reach)
    };
    match at {
        stage::TO_YARD => {
            if fresh {
                build::set_off(world, thing);
                if let Some(yard) = build::building_yard(world, building) {
                    people::go_to(world, thing, yard);
                }
            }
            if thing.age & 1 == 0 && near(thing, THERE) {
                wood::lay_down(world, thing);
                next(thing, stage::TO_FRONT);
            }
        }
        stage::TO_FRONT => {
            if fresh {
                build::set_off(world, thing);
                if let Some((front, _)) = build::building_front_and_yard(world, building) {
                    build::go_straight(world, thing, front);
                }
            }
            if thing.age & 1 == 0 && near(thing, AT_FRONT) {
                next(thing, stage::STEPPING_OFF);
            }
        }
        stage::STEPPING_OFF => {
            if fresh {
                let inside = world
                    .things
                    .get(building)
                    .and_then(|target| target.building)
                    .map_or(0, |record| record.people_inside());
                for _ in 0..inside {
                    huts::let_out(world, building);
                }
                if let Some((front, _)) = build::building_front_and_yard(world, building) {
                    let way = (world.random.next() & 0x7ff) as i32;
                    let to = crate::queue::moved(front, way, stands_off(built));
                    build::go_straight(world, thing, to);
                    build::set_off(world, thing);
                    build::turn_at_once(thing, way);
                }
            }
            if thing.age & 1 == 0 && near(thing, THERE) {
                next(thing, stage::CHOPPING);
            }
        }
        stage::CHOPPING => {
            if fresh {
                crate::siege::stand(thing);
                let turns = (world.random.next() & 0x1f) as i16 + CHOPS;
                thing.person.as_mut().unwrap().countdown = turns;
            }
            let person = thing.person.as_mut().unwrap();
            person.countdown -= 1;
            if person.countdown <= 0 {
                let then = chop(world, thing, building);
                next(thing, then);
            }
        }
        stage::LEAVING => {
            if fresh {
                build::set_off(world, thing);
                let yard: Option<WorldPos> = build::building_yard(world, building);
                if let Some(yard) = yard {
                    build::go_straight(world, thing, yard);
                    build::turn_to(thing, yard);
                }
            }
            return thing.age & 1 == 0 && near(thing, LEFT);
        }
        _ => {}
    }
    false
}

fn next(thing: &mut Thing, stage: u8) {
    if let Some(person) = thing.person.as_mut() {
        person.stage = stage;
        person.entered = true;
    }
}

/// A bout of chopping done, what a brave does next: unless the
/// building's shape lies smouldering, or it carries all it can, the
/// building is a shape again (`0x498140`), under way, and it takes what
/// wood it can from it (`0x4a7860`). With none left the building is gone.
fn chop(world: &mut World, thing: &mut Thing, building: ThingId) -> u8 {
    let shape = world
        .things
        .get(building)
        .and_then(|target| target.building)
        .and_then(|record| record.shape)
        .and_then(|shape| world.things.get(shape))
        .and_then(|shape| shape.shape);
    if shape.is_some_and(|shape| shape.smouldering >= 2) {
        return stage::TO_FRONT;
    }
    let carries = world.rules.carries[PersonKind::Brave as usize];
    if thing.person.is_none_or(|person| person.wood >= carries) {
        return stage::TO_YARD;
    }
    let under_way = world
        .things
        .get(building)
        .and_then(|target| target.building)
        .is_some_and(|record| record.under_way);
    if !under_way {
        build::begin_again(world, building);
    }
    let Some(shape) = build::reshape(world, building) else {
        return stage::TO_YARD;
    };
    take(world, thing, shape);
    let Some(site) = world.things.get(shape).and_then(|shape| shape.shape) else {
        return stage::TO_YARD;
    };
    if site.wood > 0 {
        return stage::TO_YARD;
    }
    build::take_away(world, shape, &site);
    downfall::remove(world, building);
    stage::LEAVING
}

/// Has a brave take what wood it can carry from a shape (`0x4a7860`).
fn take(world: &mut World, thing: &mut Thing, shape: ThingId) {
    let load = world.rules.carries[PersonKind::Brave as usize];
    let held = world
        .things
        .get(shape)
        .and_then(|shape| shape.shape)
        .map_or(0, |site| site.wood);
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    let taken = held.min(load).min(load - person.wood);
    if taken <= 0 {
        return;
    }
    person.wood += taken;
    build::add_wood(world, shape, -taken);
}
