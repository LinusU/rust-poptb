//! What shots do in a turn.
//!
//! A shot is a thing sent through the air from one place to another. It
//! flies in a straight line at the place, many small steps a turn,
//! trailing puffs, and does what it was sent to do where it lands.

use pop_world::thing::shot;
use pop_world::{Brings, Shot, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::motion::{bearing, cosine, sine};
use crate::{effects, site};

/// The steps of a turn's flight, and how far each goes.
const STEPS: usize = 20;
const STEP: i32 = 1400 / STEPS as i32;
/// Within this of where it is going, along the land both ways and in
/// height, it has landed.
const LANDED: i32 = 0x6c;

/// Sends the shot a shaman calls up a stone of her site with. Until its
/// first turn it lies where it is to land.
pub fn call(
    world: &mut World,
    tribe: Tribe,
    from: WorldPos,
    from_height: i16,
    to: WorldPos,
    brings: Brings,
) {
    let ground = world.land.height_at(to);
    let class = ThingClass::Marker(8, shot::CALL);
    let Some(thing) = world.things.make(class, Some(tribe), to) else {
        return;
    };
    thing.height = ground;
    thing.shot = Some(Shot {
        from,
        from_height,
        to,
        to_height: ground,
        flying: false,
        trail_life: 0,
        brings: Some(brings),
    });
}

/// Takes a shot through one turn.
pub fn update(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(mut shot) = thing.shot else {
        return;
    };
    let (tribe, mut at, mut height) = (thing.tribe, thing.pos, thing.height);
    if !shot.flying {
        shot.flying = true;
        (at, height) = (shot.from, shot.from_height);
    }
    // Without regard for the map going round, as the original has it.
    let apart = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    let mut landed = false;
    for _ in 0..STEPS {
        if landed {
            break;
        }
        // A puff is left a little to one side of where it is.
        let aside = |draw: u32| 8 - (draw & 0xf) as i32;
        let puff = at.offset(aside(world.random.next()), aside(world.random.next()));
        effects::puff(world, tribe, puff, height, shot.trail_life);

        let rise = shot.to_height as i32 - height as i32;
        if apart(shot.to.x, at.x) < LANDED && apart(shot.to.z, at.z) < LANDED && rise.abs() < LANDED
        {
            landed = true;
            continue;
        }
        // One step straight at where it is going. Half of the step
        // counts for the height.
        let (dx, dz) = at.delta_to(shot.to);
        let yaw = bearing(dx, dz);
        let pitch = bearing(dx.abs().max(dz.abs()), 2 * rise);
        height = height.wrapping_add(((cosine(pitch) * (STEP >> 1)) >> 16) as i16);
        let along = (sine(pitch) * STEP) >> 16;
        if along != 0 {
            at = at.offset((sine(yaw) * along) >> 16, (cosine(yaw) * along) >> 16);
        }
    }
    world.things.move_to(id, at);
    if let Some(thing) = world.things.get_mut(id) {
        thing.height = height;
        thing.shot = Some(shot);
    }
    if landed {
        land(world, tribe, shot);
        world.things.remove(id);
    }
}

/// Does what a shot was sent to do.
fn land(world: &mut World, tribe: Option<Tribe>, shot: Shot) {
    match (shot.brings, tribe) {
        (Some(Brings::Stone { index, at }), Some(tribe)) => {
            site::raise_stone(world, tribe, index as usize, at, shot.to);
        }
        _ => {}
    }
}
