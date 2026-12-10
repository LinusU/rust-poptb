//! Fetching wood under orders (order kind 7, `0x4340a0`): what a hut
//! that is to grow sends one of those inside it to do. It goes to near
//! where it was told, looks round there for wood, and takes what it can
//! carry; with more orders after this one, the next sees to the rest.
//! With none, it asks where the wood is wanted, takes it there and lays
//! it down. See "A hut growing" under "Building" in
//! `docs/original-engine.md`.

use pop_world::thing::{scenery, unseen};
use pop_world::wood::WANTS;
use pop_world::{
    Order, Quarter, SceneryKind, Thing, ThingClass, ThingId, Want, WoodWanted, World, WorldPos,
};

use crate::build::{A_BREATH, A_FELLING, THERE, building_yard, near, set_off, yard};
use crate::motion::{cosine, sine};
use crate::people::go_to;
use crate::{rings, routes, wood};

/// What one fetching wood is at: the original's stage (`0x2d`).
mod stage {
    /// On the way to where it was told.
    pub const TOLD: u8 = 0;
    /// There, looking for wood.
    pub const LOOKING: u8 = 1;
    /// Going to the wood.
    pub const TO_WOOD: u8 = 2;
    /// At the wood, taking some.
    pub const TAKING: u8 = 3;
    /// With the wood, and no order after this one to bring it in: taking
    /// it where it is wanted.
    pub const LOADED: u8 = 4;
    /// There: it lays the wood down and steps off beyond the yard.
    pub const BRINGING: u8 = 5;
}

/// The sound of taking wood from a pile, heard every turn of it.
const FROM_A_PILE: u16 = 10;

/// It looks for wood once within this of where it was told, on both
/// axes.
const NEAR_ENOUGH: i32 = 0x837;
/// How many rings of cells round there it looks in.
const SIGHT: usize = 8;
/// What wants wood is asked of only this near the place.
const ASKED_WITHIN: u32 = 0x2800;
/// How far beyond the yard one who brought wood steps off, to the side.
const STEPS_OFF: i32 = 0x200;
/// Wood is counted in loads of this much.
const A_LOAD: i32 = 100;

/// A turn of fetching wood from near a place. Whether it is done with
/// the order: when there is no wood there, or once it has some and
/// another order is to follow.
pub(crate) fn turn(world: &mut World, thing: &mut Thing, at: WorldPos) -> bool {
    let Some(person) = thing.person else {
        return true;
    };
    if person.stage == stage::TOLD {
        // It looks whether it is near enough as soon as it is told, and
        // then every other turn.
        let told = person.entered;
        if told {
            if let Some(person) = thing.person.as_mut() {
                person.entered = false;
            }
            set_off(world, thing);
        }
        if (told || thing.age & 1 == 0) && near(at, thing.pos, NEAR_ENOUGH + 1) {
            let person = thing.person.as_mut().unwrap();
            person.stage = stage::LOOKING;
            person.entered = true;
        }
    }
    if thing
        .person
        .is_some_and(|person| person.stage == stage::LOOKING)
    {
        let found = nearest_wood(world, thing, at);
        let person = thing.person.as_mut().unwrap();
        person.target = found;
        let Some(_) = found else {
            return true;
        };
        person.entered = true;
        person.stage = stage::TO_WOOD;
    }
    let person = thing.person.unwrap();
    let target = person
        .target
        .and_then(|target| world.things.get(target))
        .map(|target| (target.id, target.pos, target.class));
    match person.stage {
        stage::TO_WOOD | stage::TAKING if target.is_none() => {
            // The wood is gone: it looks again.
            let person = thing.person.as_mut().unwrap();
            person.stage = stage::LOOKING;
            person.entered = true;
            false
        }
        stage::TO_WOOD => {
            let (_, there, _) = target.unwrap();
            if person.entered {
                thing.person.as_mut().unwrap().entered = false;
                set_off(world, thing);
                go_to(world, thing, there);
            }
            if thing.age & 1 == 0 && near(thing.person.unwrap().goal, thing.pos, THERE) {
                let person = thing.person.as_mut().unwrap();
                person.stage = stage::TAKING;
                person.entered = true;
            }
            false
        }
        stage::TAKING => {
            let (wood, _, class) = target.unwrap();
            if person.entered {
                if let Some(motion) = thing.motion.as_mut() {
                    motion.speed = 0;
                }
                let lying = class == ThingClass::Scenery(SceneryKind::WoodPile);
                let person = thing.person.as_mut().unwrap();
                person.entered = false;
                // It is not to be found in a group any more.
                person.groups = false;
                person.countdown = if lying { A_BREATH } else { A_FELLING };
                crate::sounds::with_flags(
                    world,
                    thing.pos,
                    crate::sounds::CHOPPING,
                    crate::sounds::CHOPPING_FLAGS,
                );
            }
            let person = thing.person.as_mut().unwrap();
            person.countdown -= 1;
            if person.countdown > 0 {
                // Taking from a pile is heard every turn.
                if class == ThingClass::Scenery(SceneryKind::WoodPile) {
                    crate::sounds::at(world, thing.pos, FROM_A_PILE);
                }
                return false;
            }
            wood::take(world, thing, wood);
            if more_to_follow(thing) {
                return true;
            }
            let person = thing.person.as_mut().unwrap();
            person.stage = stage::LOADED;
            person.entered = true;
            false
        }
        stage::LOADED => bring(world, thing, at),
        stage::BRINGING => {
            if person.entered {
                thing.person.as_mut().unwrap().entered = false;
                wood::lay_down(world, thing);
                if let Some((target, ..)) = target
                    && let Some(off) = stepping_off(world, target)
                {
                    go_to(world, thing, off);
                }
            }
            thing.age & 1 == 0 && near(thing.person.unwrap().goal, thing.pos, THERE)
        }
        _ => false,
    }
}

/// A turn of taking wood where it is wanted. Whether it is done with the
/// order: when nothing wants it.
fn bring(world: &mut World, thing: &mut Thing, at: WorldPos) -> bool {
    let person = thing.person.unwrap();
    if person.entered {
        thing.person.as_mut().unwrap().entered = false;
        // The order comes to know of what asks where wood is wanted, the
        // first time.
        let marker = match person.order() {
            Some(Order::Fetch(_, Some(marker))) => Some(marker),
            _ => {
                let marker = make_marker(world, thing.tribe, at);
                if let Some(person) = thing.person.as_mut() {
                    let place = person.at as usize % pop_world::person::ORDERS;
                    person.orders[place] = Some(Order::Fetch(at, marker));
                }
                marker
            }
        };
        let Some(to) = marker.and_then(|marker| pick(world, marker)) else {
            return true;
        };
        thing.person.as_mut().unwrap().target = Some(to);
        set_off(world, thing);
        if let Some(there) = point_of(world, to) {
            go_to(world, thing, there);
        }
    }
    let person = thing.person.unwrap();
    let mut ask_again = true;
    if let Some(target) = person
        .target
        .filter(|&target| world.things.get(target).is_some())
    {
        ask_again =
            thing.age & 0xf == 0 && wood_wanted(world, target).map_or(0, |want| want.left) <= 0;
        if thing.age & 1 == 0 && near(person.goal, thing.pos, THERE) {
            let person = thing.person.as_mut().unwrap();
            person.stage = stage::BRINGING;
            person.entered = true;
        }
    }
    if ask_again {
        if let Some(Order::Fetch(_, Some(marker))) = person.order()
            && let Some(wanted) = world
                .things
                .get_mut(marker)
                .and_then(|marker| marker.wants.as_mut())
        {
            wanted.look_again = true;
        }
        let person = thing.person.as_mut().unwrap();
        person.stage = stage::LOADED;
        person.entered = true;
    }
    false
}

/// Where wood for a building or shape is brought: its yard (`0x4044b0`,
/// `0x4b9fc0`).
pub(crate) fn point_of(world: &World, id: ThingId) -> Option<WorldPos> {
    let thing = world.things.get(id)?;
    match thing.shape.as_ref() {
        Some(shape) => yard(world, shape),
        None => building_yard(world, id),
    }
}

/// Where one who brought wood to a building or shape steps off to: a way
/// beyond its yard, to the side it faces (`0x409dd0`).
fn stepping_off(world: &World, id: ThingId) -> Option<WorldPos> {
    let yard = point_of(world, id)?;
    let angle = (world.things.get(id)?.angle + 0x200) & 0x7ff;
    Some(yard.offset(
        (sine(angle) * STEPS_OFF) >> 16,
        (cosine(angle) * STEPS_OFF) >> 16,
    ))
}

/// How much wood a building or shape wants, as the original works it out
/// (`0x40b4f0`).
#[derive(Debug, Clone, Copy)]
struct Wanting {
    /// All it takes.
    all: i32,
    /// What it has.
    has: i32,
    /// What lies at its yard.
    lying: i32,
    /// How much farther off it counts as: 3 for a hut that is to grow, 1
    /// for the rest.
    weight: u32,
    /// What it still wants: all it takes, less what it has and what lies
    /// there, and never below 0.
    left: i32,
}

fn wood_wanted(world: &World, id: ThingId) -> Option<Wanting> {
    let thing = world.things.get(id)?;
    let (all, has, weight) = match (thing.class, thing.shape, thing.building) {
        (ThingClass::Shape, Some(shape), _) => (world.rules.wood_for(shape.kind), shape.wood, 1),
        (ThingClass::Building(kind), _, Some(building)) if building.under_way => {
            (world.rules.wood_for(kind), 0, 1)
        }
        // A finished building wants what it takes to grow, if it grows.
        // (Some other kinds want wood too, by a flag of their row; none
        // of them is ported.)
        (ThingClass::Building(kind), _, Some(_)) => match kind.grows_into() {
            Some(next) => (world.rules.wood_for(next), 0, 3),
            None => (0, 0, 1),
        },
        _ => return None,
    };
    let lying = point_of(world, id).map_or(0, |yard| wood::lying_in(world, Quarter::of(yard)));
    let (all, has, lying) = (all as i32, has as i32, lying as i32);
    Some(Wanting {
        all,
        has,
        lying,
        weight,
        left: (all - has - lying).max(0),
    })
}

/// Makes what asks where wood fetched from about a place is wanted
/// (`0x4ed8a0` with type 10, model 18; set up at `0x500a30`).
fn make_marker(
    world: &mut World,
    tribe: Option<pop_world::Tribe>,
    at: WorldPos,
) -> Option<ThingId> {
    let marker = world
        .things
        .make(ThingClass::Marker(10, unseen::WOOD_WANTED), tribe, at)?;
    marker.wants = Some(WoodWanted::default());
    let id = marker.id;
    look_round(world, id);
    Some(id)
}

/// A turn of what asks where wood is wanted (state 17, `0x500f67`): it
/// looks again if it was told to, and forgets what is gone.
pub(crate) fn marker_turn(world: &mut World, id: ThingId) {
    if world
        .things
        .get(id)
        .and_then(|marker| marker.wants)
        .is_some_and(|wanted| wanted.look_again)
    {
        if let Some(wanted) = world
            .things
            .get_mut(id)
            .and_then(|marker| marker.wants.as_mut())
        {
            wanted.look_again = false;
        }
        look_round(world, id);
    }
    let Some(mut wanted) = world.things.get(id).and_then(|marker| marker.wants) else {
        return;
    };
    for want in &mut wanted.wants {
        if want
            .thing
            .is_some_and(|thing| world.things.get(thing).is_none())
        {
            want.thing = None;
        }
    }
    if let Some(marker) = world.things.get_mut(id) {
        marker.wants = Some(wanted);
    }
}

/// Lists the buildings and shapes of the marker's tribe within reach
/// that want wood (`0x5032a0`): shapes not yet begun first, then the
/// buildings, each as the original's lists of them run, and then put in
/// order of how far off they are, a hut that is to grow counting three
/// times as far. Those that still want some come first, with how many
/// loads; then every one that takes wood at all, with as many loads sent
/// as it has.
fn look_round(world: &mut World, id: ThingId) {
    let Some(marker) = world.things.get(id) else {
        return;
    };
    let (at, tribe) = (marker.pos, marker.tribe);
    let mut found: Vec<(ThingId, Wanting, u32)> = Vec::new();
    let shapes = world.things.iter().filter(|thing| {
        thing.class == ThingClass::Shape
            && thing.shape.is_some_and(|shape| shape.building.is_none())
    });
    let buildings = world
        .things
        .iter()
        .filter(|thing| matches!(thing.class, ThingClass::Building(_)));
    // The original's lists put the latest first.
    let candidates: Vec<ThingId> = shapes
        .map(|thing| thing.id)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .chain(
            buildings
                .map(|thing| thing.id)
                .collect::<Vec<_>>()
                .into_iter()
                .rev(),
        )
        .collect();
    for candidate in candidates {
        let Some(thing) = world.things.get(candidate) else {
            continue;
        };
        if thing.tribe != tribe {
            continue;
        }
        let (dx, dz) = at.delta_to(thing.pos);
        let apart = ((dx * dx + dz * dz) as u32).isqrt();
        if apart > ASKED_WITHIN {
            continue;
        }
        let Some(wanting) = wood_wanted(world, candidate) else {
            continue;
        };
        if wanting.all == 0 {
            continue;
        }
        found.push((candidate, wanting, wanting.weight * apart));
        if found.len() >= 0x40 {
            break;
        }
    }
    // A bubble sort: of two the same, the first stays first.
    found.sort_by_key(|&(_, _, far)| far);
    let mut wants = [Want::default(); WANTS];
    let mut filled = 0;
    let loads = |wood: i32| ((wood as i8 as i32 + A_LOAD - 1) / A_LOAD) as i8;
    for still_wanting in [true, false] {
        for &(thing, wanting, _) in &found {
            if filled >= WANTS {
                break;
            }
            let want = if still_wanting {
                if wanting.left == 0 {
                    continue;
                }
                Want {
                    thing: Some(thing),
                    loads: loads(wanting.left),
                    sent: 0,
                }
            } else {
                Want {
                    thing: Some(thing),
                    loads: 0,
                    sent: loads(wanting.has + wanting.lying),
                }
            };
            wants[filled] = want;
            filled += 1;
        }
    }
    if let Some(wanted) = world
        .things
        .get_mut(id)
        .and_then(|marker| marker.wants.as_mut())
    {
        wanted.wants = wants;
        wanted.count = found.len().min(WANTS) as i16;
    }
}

/// Where to take a load of wood (`0x5034e0`): the first place sent fewer
/// loads than it wants, or else the one sent fewest. It counts the load.
fn pick(world: &mut World, marker: ThingId) -> Option<ThingId> {
    let wanted = world.things.get_mut(marker)?.wants.as_mut()?;
    let count = (wanted.count.max(0) as usize).min(WANTS);
    let place = (0..count)
        .find(|&at| wanted.wants[at].sent < wanted.wants[at].loads)
        .or_else(|| (0..count).min_by_key(|&at| wanted.wants[at].sent))?;
    let want = &mut wanted.wants[place];
    want.sent = want.sent.wrapping_add(1);
    want.thing
}

/// Whether an order not cancelled follows the one it is at in its queue,
/// before the queue's end.
fn more_to_follow(thing: &Thing) -> bool {
    let Some(person) = thing.person else {
        return false;
    };
    let at = person.at as usize;
    (at + 1..person.orders.len())
        .any(|next| person.orders[next].is_some() && person.cancelled & 1 << next == 0)
}

/// The nearest tree or wood lying about within sight of a place
/// (`0x4a74e0`): the cells are gone through ring by ring, each ring from
/// the cell the person faces. It looks whether it can find its way to
/// what it finds.
fn nearest_wood(world: &mut World, thing: &mut Thing, at: WorldPos) -> Option<ThingId> {
    let (cx, cz) = at.cell();
    let heading = thing.motion?.heading;
    let found = rings::cells_from(heading, 0, SIGHT).find_map(|(dx, dz)| {
        let (x, z) = (
            (cx as i32 + dx).rem_euclid(pop_world::MAP_SIZE as i32) as usize,
            (cz as i32 + dz).rem_euclid(pop_world::MAP_SIZE as i32) as usize,
        );
        world.things.in_cell(x, z).find(|&id| {
            world.things.get(id).is_some_and(|other| match other.class {
                ThingClass::Scenery(kind) => {
                    world.rules.scenery_flags(kind) & (scenery::GROWS | scenery::LYING_WOOD) != 0
                }
                _ => false,
            })
        })
    })?;
    let to = world.things.get(found)?.pos;
    routes::try_way(world, thing, to);
    Some(found)
}
