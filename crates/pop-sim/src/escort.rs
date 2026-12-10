//! Those who follow a tribe's shaman, looked over after the things'
//! turns (`0x4f0460`).
//!
//! The tribe counts those told to follow her (order kind `0x1e`), and
//! as well every preacher told to preach from a building (kind `0x1f`),
//! as the order is begun (`0x432df0`). Once the count has changed, the
//! tribe's people are counted anew, those following her only; finding
//! none, the shaman draws a new speed for walking. Those
//! following her keep near her ([`keep_up`]).

use pop_world::{Order, PersonKind, State, Thing, ThingClass, ThingId, Tribe, World, WorldPos};

use pop_world::Aim;

use crate::angel::along;
use crate::followers::free_to_rest;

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
        .filter(|order| matches!(order, Order::Escort(_)))
        .count() as i16;
    if had != 0 {
        let state = &mut world.tribes[tribe.index()];
        state.followers = (state.followers - had).max(0);
        state.followers_changed = true;
        if state.followers != 0 {
            return;
        }
        // With none left, a shaman on her way draws her speed anew.
        if let Some(shaman) = crate::spells::shaman(world, tribe) {
            redraw(world, shaman);
        }
    }
}

/// Whether two places are within a reach of each other along both axes.
fn within(a: WorldPos, b: WorldPos, reach: i32) -> bool {
    let along = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    along(a.x, b.x) <= reach && along(a.z, b.z) <= reach
}

/// The cells about a place that those following the shaman are looked
/// for in, in turn, in half cells from it.
const ABOUT: [(i8, i8); 9] = [
    (-2, 2),
    (0, 2),
    (2, 2),
    (2, 0),
    (2, -2),
    (0, -2),
    (-2, -2),
    (-2, 0),
    (0, 0),
];

/// How far from her the ring of her followers is, and how far it turns a
/// turn while she stands.
const RING: i32 = 200;
const RING_TURNS: u16 = 0x38;

/// Bits of [`pop_world::TribeState::escort_marks`].
const IN_AN_ENEMYS: u8 = 1;
const NO_ROOM: u8 = 2;
const HAS_WALKED: u8 = 4;

/// The slowest she is slowed to by her followers.
const SLOWEST: i32 = 0x10;

/// A turn of each shaman with followers (`0x4f0460`). The followers are
/// counted anew when one has come or gone, each given its place. Those
/// within a cell of her are put on a ring about her, evenly spaced, which
/// turns while she stands; walking, she goes no faster than seven eighths
/// of the slowest of them. With her in an enemy's building they are
/// told to fight there instead, but for preachers.
pub(crate) fn turn(world: &mut World) {
    for index in 0..world.tribes.len() {
        let tribe = Tribe::ALL[index];
        let state = &world.tribes[index];
        if !state.in_play {
            continue;
        }
        let Some(id) = state.shaman else {
            continue;
        };
        let Some(shaman) = world.things.get(id).cloned() else {
            continue;
        };
        let (Some(person), Some(motion)) = (shaman.person, shaman.motion) else {
            continue;
        };
        let state = &mut world.tribes[index];
        if motion.speed != 0 {
            state.escort_marks |= HAS_WALKED;
        }
        let was_in_an_enemys = state.escort_marks & IN_AN_ENEMYS != 0;
        state.escort_marks &= !IN_AN_ENEMYS;
        if state.followers == 0 {
            continue;
        }
        if state.followers_changed {
            state.followers_changed = false;
            let mut following = 0;
            for id in crate::tasks::people_of(world, tribe) {
                let Some(thing) = world.things.get_mut(id) else {
                    continue;
                };
                if follows(thing)
                    && let Some(person) = thing.person.as_mut()
                {
                    person.rank = following as u8;
                    following += 1;
                }
            }
            world.tribes[index].followers = following;
            if following == 0 {
                redraw(world, id);
                continue;
            }
        }

        // Where the ring is about: her, or the yard of the building she
        // is in, or before the head she worships at.
        let (cx, cz) = shaman.pos.cell();
        let building = world
            .land
            .built(cx as i32, cz as i32)
            .and_then(|built| world.things.get(built.building))
            .map(|building| (building.id, building.tribe));
        let mut about = shaman.pos;
        let mut enemys = false;
        if let Some((building, owner)) = building {
            if let Some(yard) = crate::build::building_yard(world, building) {
                about = WorldPos::new((yard.x & 0xfe00) + 0x100, (yard.z & 0xfe00) + 0x100);
            }
            if owner != Some(tribe) {
                enemys = true;
                world.tribes[index].escort_marks |= IN_AN_ENEMYS;
            }
        } else if let Some(Order::Worship(head)) = person.order()
            && matches!(person.state, State::UNDER_ORDERS | State(33))
            && !person.order_cancelled()
            && person.stage != 0
            && let Some(head) = world.things.get(head)
        {
            about = crate::heads::before(head);
        }
        // Out of it again, they stop what they fought there for.
        if was_in_an_enemys && !enemys {
            for id in crate::tasks::people_of(world, tribe) {
                if let Some(thing) = world.things.get_mut(id)
                    && let Some(person) = thing.person.as_mut()
                    && person.over.is_some()
                    && matches!(person.orders[person.at as usize], Some(Order::Escort(_)))
                {
                    person.over = None;
                    person.new_order = true;
                }
            }
        }

        // Stopping, she looks whether there is room all round.
        if motion.speed != 0 {
            world.tribes[index].escort_marks &= !NO_ROOM;
        } else if world.tribes[index].escort_marks & HAS_WALKED != 0 {
            world.tribes[index].escort_marks &= !(HAS_WALKED | NO_ROOM);
            if (0..8).any(|way| !free_to_rest(world, along(about, way * 0x100, RING))) {
                world.tribes[index].escort_marks |= NO_ROOM;
            }
        }
        if world.tribes[index].escort_marks & NO_ROOM != 0 {
            about = WorldPos::new((about.x & 0xfe00) + 0x100, (about.z & 0xfe00) + 0x100);
        }
        let state = &mut world.tribes[index];
        if motion.speed == 0 || building.is_some() {
            state.escort_ring = state.escort_ring.wrapping_add(RING_TURNS) & 0x7ff;
        }
        let (ring, apart) = (state.escort_ring as i32, 0x800 / state.followers.max(1) as i32);

        let (x, z) = ((about.x >> 8) as u8 & 0xfe, (about.z >> 8) as u8 & 0xfe);
        let mut slowest = None::<i32>;
        for (dx, dz) in ABOUT {
            let cell = (
                (x.wrapping_add(dx as u8) >> 1) as usize,
                (z.wrapping_add(dz as u8) >> 1) as usize,
            );
            let there: Vec<ThingId> = world.things.in_cell(cell.0, cell.1).collect();
            for other in there {
                let Some(thing) = world.things.get_mut(other) else {
                    continue;
                };
                if thing.tribe != Some(tribe) || !follows(thing) {
                    continue;
                }
                if let Some(motion) = thing.motion {
                    let speed = motion.speed as i32;
                    slowest = Some(slowest.map_or(speed, |slowest| slowest.min(speed)));
                }
                let preacher = thing.class == ThingClass::Person(PersonKind::Preacher);
                let Some(person) = thing.person.as_mut() else {
                    continue;
                };
                if enemys && !preacher {
                    person.give_over(Order::Fight {
                        cell: ((shaman.pos.x >> 8) as u8 & 0xfe, (shaman.pos.z >> 8) as u8 & 0xfe),
                        reach: 0,
                        buildings: false,
                        building: true,
                    });
                    continue;
                }
                let to = along(about, person.rank as i32 * apart + ring, RING);
                crate::routes::give_up(&mut world.routes, thing);
                if let (Some(person), Some(motion)) = (thing.person.as_mut(), thing.motion.as_mut()) {
                    person.goal = to;
                    motion.waypoint = to;
                    motion.aim = Aim::Point(to);
                    motion.re_aim = true;
                    motion.turns_at_once = true;
                }
            }
        }
        if motion.speed != 0
            && let Some(slowest) = slowest.filter(|&slowest| slowest > 0)
            && let Some(motion) = world.things.get_mut(id).and_then(|it| it.motion.as_mut())
        {
            motion.speed = (slowest - slowest * 4 / 32).max(SLOWEST);
        }
    }
}

/// Whether one is carrying out an order to follow the shaman.
fn follows(thing: &Thing) -> bool {
    thing.person.is_some_and(|person| {
        matches!(person.state, State::UNDER_ORDERS | State(33))
            && matches!(person.order(), Some(Order::Escort(_)))
            && !person.order_cancelled()
    })
}

/// Has a shaman on her way draw her speed anew.
fn redraw(world: &mut World, shaman: ThingId) {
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
