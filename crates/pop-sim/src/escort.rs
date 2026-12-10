//! Those who follow a tribe's shaman, looked over after the things'
//! turns (`0x4f0460`).
//!
//! The tribe counts those told to follow her (order kind `0x1e`), and
//! as well every preacher told to preach from a building (kind `0x1f`),
//! as the order is begun (`0x432df0`). Once the count has changed, the
//! tribe's people are counted anew, those following her only; finding
//! none, the shaman draws a new speed for walking. Those
//! following her keep near her ([`keep_up`]).

use pop_world::{PersonKind, Thing, ThingId, World, WorldPos};

use crate::fights::walk;
use crate::people::go_to;

/// How near the shaman one following her is content to be, and how far
/// she may be from where it is going before it makes for her anew, along
/// both axes.
const NEAR: i32 = 0x337;
const ASTRAY: i32 = 0x1b8;

/// A turn of following the shaman (`0x43daa0`). Whether it is done: once
/// she is gone, or in a vehicle.
///
/// Newly at it, and then every fourth turn, it stops walking in a group,
/// finds its way, and looks to where she is, or to the yard of the
/// building she is in. Newly at it, it draws a speed and sets off there.
/// Later, within [`NEAR`] of her along both axes it finds its way no
/// more; further, it may walk in a group again, sets off anew if where it
/// is going is [`ASTRAY`] or more from her, and draws a speed if it
/// stands.
pub(crate) fn keep_up(world: &mut World, thing: &mut Thing, shaman: ThingId) -> bool {
    let Some(her) = world.things.get(shaman) else {
        return true;
    };
    if her.person.is_none_or(|person| person.vehicle.is_some()) {
        return true;
    }
    let mut to = her.pos;
    let inside = her.person.is_some_and(|person| person.inside);
    let (cx, cz) = her.pos.cell();
    if inside
        && let Some(built) = world.land.built(cx as i32, cz as i32)
        && let Some(yard) = crate::build::building_yard(world, built.building)
    {
        to = yard;
    }
    let age = thing.age;
    let Some(person) = thing.person.as_mut() else {
        return true;
    };
    let newly = person.stage == 0;
    if !newly && age & 3 != 0 {
        return false;
    }
    person.stage = 1;
    person.groups = false;
    if let Some(motion) = thing.motion.as_mut() {
        motion.finds_way = true;
    }
    if newly {
        walk(world, thing);
        go_to(world, thing, to);
        return false;
    }
    // Near her, it walks straight rather than looking for a way.
    if within(to, thing.pos, NEAR) {
        if let Some(motion) = thing.motion.as_mut() {
            motion.finds_way = false;
        }
        return false;
    }
    let goal = person.goal;
    person.groups = true;
    if !within(goal, to, ASTRAY - 1) {
        go_to(world, thing, to);
    }
    if thing.motion.is_some_and(|motion| motion.speed == 0) {
        walk(world, thing);
    }
    false
}

/// Counts out the orders to follow the shaman that a person has, as
/// they are about to be taken from it (`0x4364d0`).
pub(crate) fn dropped(world: &mut World, thing: &Thing) {
    let (Some(tribe), Some(person)) = (thing.tribe, thing.person) else {
        return;
    };
    let had = person
        .orders
        .iter()
        .flatten()
        .filter(|order| matches!(order, pop_world::Order::Escort(_)))
        .count() as i16;
    if had != 0 {
        let state = &mut world.tribes[tribe.index()];
        state.followers = (state.followers - had).max(0);
        state.followers_changed = true;
        if state.followers != 0 {
            return;
        }
        // With none left, a shaman on her way draws her speed anew.
        let Some(shaman) = crate::spells::shaman(world, tribe) else {
            return;
        };
        if let Some(shaman) = world.things.get_mut(shaman)
            && let (Some(person), Some(motion)) = (shaman.person, shaman.motion.as_mut())
            && motion.speed != 0
        {
            motion.speed = world.rules.roll_speed_for(
                PersonKind::Shaman,
                person.bloodlust != 0,
                &mut world.random,
            );
        }
    }
}

/// Whether two places are within a reach of each other along both axes.
fn within(a: WorldPos, b: WorldPos, reach: i32) -> bool {
    let along = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    along(a.x, b.x) <= reach && along(a.z, b.z) <= reach
}

pub(crate) fn turn(world: &mut World) {
    for index in 0..world.tribes.len() {
        let state = &world.tribes[index];
        if !state.in_play || state.followers == 0 || !state.followers_changed {
            continue;
        }
        let Some(shaman) = state.shaman else {
            continue;
        };
        if world.things.get(shaman).is_none() {
            continue;
        }
        let state = &mut world.tribes[index];
        state.followers_changed = false;
        let following = world
            .things()
            .filter(|thing| {
                thing.tribe.map(|tribe| tribe.index()) == Some(index)
                    && thing.person.is_some_and(|person| {
                        matches!(person.order(), Some(pop_world::Order::Escort(_)))
                            && !person.order_cancelled()
                    })
            })
            .count();
        world.tribes[index].followers = following as i16;
        if following != 0 {
            continue;
        }
        let Some(thing) = world.things.get(shaman) else {
            continue;
        };
        if thing.motion.is_none_or(|motion| motion.speed == 0) {
            continue;
        }
        let bloodlust = thing.person.is_some_and(|person| person.bloodlust != 0);
        let speed = world
            .rules
            .roll_speed_for(PersonKind::Shaman, bloodlust, &mut world.random);
        if let Some(motion) = world
            .things
            .get_mut(shaman)
            .and_then(|thing| thing.motion.as_mut())
        {
            motion.speed = speed;
        }
    }
}
