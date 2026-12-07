//! Fetching wood under orders (order kind 7, `0x4340a0`): what a hut
//! that is to grow sends one of those inside it to do. It goes to near
//! where it was told, looks round there for wood, and takes what it can
//! carry; with more orders after this one, the next sees to the rest.
//! See "A hut growing" under "Building" in `docs/original-engine.md`.

use pop_world::thing::scenery;
use pop_world::{SceneryKind, Thing, ThingClass, ThingId, World, WorldPos};

use crate::build::{A_BREATH, A_FELLING, THERE, near, set_off};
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
    /// With the wood, and no order after this one to bring it in.
    pub const LOADED: u8 = 4;
}

/// It looks for wood once within this of where it was told, on both
/// axes.
const NEAR_ENOUGH: i32 = 0x837;
/// How many rings of cells round there it looks in.
const SIGHT: usize = 8;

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
            }
            let person = thing.person.as_mut().unwrap();
            person.countdown -= 1;
            if person.countdown > 0 {
                return false;
            }
            wood::take(world, thing, wood);
            if more_to_follow(thing) {
                return true;
            }
            // (Bringing the wood in itself, to the building nearest, is
            // not ported.)
            let person = thing.person.as_mut().unwrap();
            person.stage = stage::LOADED;
            person.entered = true;
            false
        }
        _ => false,
    }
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
                    kind.flags() & (scenery::GROWS | scenery::LYING_WOOD) != 0
                }
                _ => false,
            })
        })
    })?;
    let to = world.things.get(found)?.pos;
    routes::try_way(world, thing, to);
    Some(found)
}
