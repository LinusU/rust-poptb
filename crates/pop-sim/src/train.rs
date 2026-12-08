//! What a finished trainer does: it takes in those sent to it, asks its
//! tribe for the mana to train them, and once it has it they come out as
//! the kind of person it trains. The temple and the spy's, warrior's and
//! firewarrior's trainers, the buildings with bit 1 at `0x48` of their
//! row; see "Training" in `docs/original-engine.md`.

use pop_world::{BuildingKind, PersonKind, Thing, ThingClass, ThingId, Tribe, World};

use crate::{groups, huts};

/// What those inside a trainer count for that are not yet of the kind it
/// trains, by what each kind counts for in its tribe (`0x408d20`); none
/// if that is less than one of the kind it trains counts for.
fn worth(world: &World, id: ThingId) -> i32 {
    let Some(thing) = world.things.get(id) else {
        return 0;
    };
    let (ThingClass::Building(kind), Some(record)) = (thing.class, thing.building) else {
        return 0;
    };
    let Some(trains) = kind.trains() else {
        return 0;
    };
    let counts = |kind: PersonKind| world.rules.head_count[kind as usize] as i32;
    let worth: i32 = record
        .inside
        .iter()
        .take(huts::room(kind))
        .flatten()
        .filter_map(|&person| world.things.get(person))
        .filter_map(|person| match person.class {
            ThingClass::Person(of) if of != trains => Some(counts(of)),
            _ => None,
        })
        .sum();
    if worth < counts(trains) { 0 } else { worth }
}

/// The mana it costs a tribe to train so many of a kind of person
/// (`0x41b0c0`): each at its cost for the tribe's player, taken at the
/// band for how many of the kind the tribe has. No more than `0xffff`.
fn price(world: &World, tribe: Tribe, kind: PersonKind, count: i32) -> u16 {
    let state = &world.tribes[tribe.index()];
    let has = state.people[kind as usize];
    let band = match has {
        ..4 => 0,
        4..8 => 1,
        8..12 => 2,
        12..16 => 3,
        16..21 => 4,
        _ => 5,
    };
    let player = usize::from(state.player != HUMAN);
    let cost = world.rules.train_cost[kind as usize][player];
    let price = world.rules.train_bands[band] * cost * count / 0x100;
    price.min(0xffff) as u16
}

/// Who plays a tribe that is a human (`0xc1f`).
const HUMAN: u8 = 2;

/// Works out anew whether a trainer is training and what it asks for
/// (from `0x407150` and `0x407490`, as one goes in or comes out).
fn reckon(world: &mut World, id: ThingId) {
    let worth = worth(world, id);
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (ThingClass::Building(kind), Some(tribe)) = (thing.class, thing.tribe) else {
        return;
    };
    let Some(trains) = kind.trains() else {
        return;
    };
    let price = (worth > 0).then(|| {
        let count = worth / world.rules.head_count[trains as usize] as i32;
        price(world, tribe, trains, count)
    });
    let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.building.as_mut())
    else {
        return;
    };
    record.nearly_paid = false;
    record.training = price.is_some();
    if let Some(price) = price {
        record.price = price;
    }
}

/// One sent into a trainer goes in at its door (`0x407150`): it takes the
/// first free place there and is inside, but stays where it stands and
/// keeps its order. The trainer works out anew what it is to train.
pub(crate) fn take_in(world: &mut World, thing: &mut Thing, building: ThingId) {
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
    if let Some(person) = thing.person.as_mut() {
        person.inside = true;
    }
    reckon(world, building);
}

/// A trainer's turn (`0x405b80`). Training, every sixteenth turn of its
/// own or with no price yet it works out what it asks for again.
pub(crate) fn turn(world: &mut World, id: ThingId, kind: BuildingKind) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (Some(record), Some(tribe)) = (thing.building, thing.tribe) else {
        return;
    };
    let Some(trains) = kind.trains() else {
        return;
    };
    if !record.training {
        return;
    }
    if record.price == 0 || thing.age & 0xf == 0 {
        let worth = worth(world, id);
        let count = worth / world.rules.head_count[trains as usize] as i32;
        let price = price(world, tribe, trains, count);
        if let Some(record) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.building.as_mut())
        {
            record.price = price;
        }
    }
}

/// Before a tribe's mana goes to its spells, its trainers have theirs
/// (`0x41a590`). One that is not training gives back what it was given,
/// up to 100 a turn; those training share half of what has come in, each
/// taking no more than a 32nd of its price, nor more than it still
/// wants.
pub(crate) fn share_mana(world: &mut World, tribe: Tribe) {
    // The tribe's buildings, newest first.
    let mut trainers: Vec<ThingId> = world
        .things()
        .filter(|thing| {
            thing.tribe == Some(tribe)
                && matches!(thing.class, ThingClass::Building(kind) if kind.trains().is_some())
        })
        .map(|thing| thing.id)
        .collect();
    trainers.sort_by_key(|id| std::cmp::Reverse(id.0));
    let mut training = Vec::new();
    for &id in &trainers {
        let Some(record) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.building.as_mut())
        else {
            continue;
        };
        record.nearly_paid = false;
        if record.training {
            training.push(id);
        } else if record.paid > 0 {
            let back = record.paid.min(100);
            record.paid -= back;
            world.tribes[tribe.index()].mana_in += back as i32;
        }
    }
    if training.is_empty() {
        return;
    }
    let share = world.tribes[tribe.index()].mana_in * 0x80 / 0x100 / training.len() as i32;
    if share == 0 {
        return;
    }
    // They are given theirs the other way round.
    for &id in training.iter().rev() {
        let Some(record) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.building.as_mut())
        else {
            continue;
        };
        let given = if share >= 1 {
            let wanted = record.price as i32 - record.paid as i32;
            let most = share.min((record.price >> 5) as i32);
            if most <= wanted {
                if most <= 0x20 {
                    record.nearly_paid = true;
                }
                most
            } else {
                wanted
            }
        } else {
            share.max(-(record.paid as i32))
        };
        record.paid = (record.paid as i32 + given) as u16;
        world.tribes[tribe.index()].mana_in -= given;
    }
}
