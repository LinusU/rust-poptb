//! Swamp (effect model 18, state 19; set up at `0x511340`, turn at
//! `0x511400`): it lies where it was cast and sinks whoever comes into
//! the cells round it, ten at most, and dries up where the land round it
//! is more sea or hot than not.

use pop_world::thing::effect;
use pop_world::{Effect, State, ThingClass, ThingId, Tribe, World, WorldPos};

/// How many turns a swamp lasts, how many of a tribe's there may be,
/// and how many people it takes.
const SWAMP_TURNS: i16 = 32000;
const MOST_SWAMPS: usize = 29;
const MOST_TAKEN: i16 = 10;
/// From what steepness a cell is held hot.
const HOT: u8 = 0x80;

/// Makes a swamp where the spell comes down, looking one of four ways (a
/// draw). With more than 29 of its tribe's swamps about, the one with
/// the fewest turns left goes.
pub fn make(world: &mut World, tribe: Tribe, at: WorldPos, height: i16) {
    let ground = world.land.height_at(at);
    let Some(thing) = world
        .things
        .make(ThingClass::Marker(7, effect::SWAMP), Some(tribe), at)
    else {
        return;
    };
    thing.height = height.max(ground);
    let id = thing.id;
    let look = (world.random.next() & 3) as u8;
    if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Swamp {
            turns: SWAMP_TURNS,
            taken: 0,
            look,
        });
    }
    let swamps: Vec<(ThingId, i16)> = world
        .things
        .iter()
        .filter(|thing| thing.tribe == Some(tribe))
        .filter_map(|thing| match thing.effect {
            Some(Effect::Swamp { turns, .. }) => Some((thing.id, turns)),
            _ => None,
        })
        .collect();
    if swamps.len() > MOST_SWAMPS
        && let Some(&(oldest, _)) = swamps.iter().min_by_key(|&&(_, turns)| turns)
    {
        world.things.remove(oldest);
    }
}

/// Dries up the tribe's swamp within three of a place, by the high bytes
/// of x and z, the world wrapping round (`0x49a220` over the list of
/// swamps at `0x890374`; packet `0x78`): its turns are set to none, so
/// it goes on its next turn. (The original takes the one made last; here
/// the first found.)
pub fn drain(world: &mut World, tribe: Tribe, at: (u8, u8)) {
    let near = |a: u8, b: u8| {
        let apart = a.abs_diff(b);
        apart.min(0u8.wrapping_sub(apart)) <= 3
    };
    let found = world.things.iter_mut().find(|thing| {
        thing.tribe == Some(tribe)
            && matches!(thing.effect, Some(Effect::Swamp { .. }))
            && near((thing.pos.x >> 8) as u8, at.0)
            && near((thing.pos.z >> 8) as u8, at.1)
    });
    if let Some(Effect::Swamp { turns, .. }) = found.and_then(|thing| thing.effect.as_mut()) {
        *turns = 0;
    }
}

/// The sound of a swamp.
const SWAMP_SOUND: u16 = 0xaa;

/// A turn of a swamp (`0x511400`). Its turns go down; with none left it
/// goes, else it is heard (sound `0xaa`, while it is not sounding). Every
/// fourth turn of its own it looks at the three by three
/// cells round its own, a row along x at a time: each person there on
/// its feet and not yet past saving sinks into it (state 27), and with
/// ten taken the swamp is gone. So it is if more of those cells are sea
/// or held hot (steepness `0x80` or more) than not.
///
/// The original also passes over a person in a vehicle (`0x9f`), with
/// flag 2 of `0x0c`, or of a model with bit 1 at `0x5a7ba8` (none), and
/// removes one with flag `0x800` of `0x10` outright; none of these is
/// seen. The swamp's tribe is made the killer of each it takes (`0xb0`).
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(Effect::Swamp {
        mut turns,
        mut taken,
        look,
    }) = thing.effect
    else {
        return;
    };
    turns -= 1;
    thing.effect = Some(Effect::Swamp { turns, taken, look });
    let (at, age, makers) = (thing.pos, thing.age, thing.tribe);
    if turns < 1 {
        world.things.remove(id);
        return;
    }
    if let Some(heard) = world.things.get(id).cloned() {
        crate::sounds::going_on(world, &heard, SWAMP_SOUND, 0x40);
    }
    if age & 3 != 0 {
        return;
    }
    let (cx, cz) = ((at.x >> 9) as i32, (at.z >> 9) as i32);
    let (mut bad, mut good) = (0, 0);
    'cells: for dz in -1..=1 {
        for dx in -1..=1 {
            let (x, z) = ((cx + dx).rem_euclid(128), (cz + dz).rem_euclid(128));
            if world.land.steepness(x, z) >= HOT || world.land.is_sea(x, z) {
                bad += 1;
            } else {
                good += 1;
            }
            let here: Vec<ThingId> = world.things.in_cell(x as usize, z as usize).collect();
            for other in here {
                let Some(mut person) = world.things.get(other).cloned() else {
                    continue;
                };
                let (ThingClass::Person(_), Some(state), Some(motion)) =
                    (person.class, person.person.map(|p| p.state), person.motion)
                else {
                    continue;
                };
                if motion.airborne || crate::people::past_saving(state) {
                    continue;
                }
                crate::people::enter(world, &mut person, State::SWAMPED);
                // The tribe that made the swamp is the killer (`0x4da0d0`).
                if let (Some(record), Some(_), Some(makers)) =
                    (person.person.as_mut(), person.tribe, makers)
                {
                    record.killer = Some(makers);
                }
                if let Some(motion) = person.motion.as_mut() {
                    motion.speed = 0;
                }
                world.things.put_back(person);
                taken += 1;
                if let Some(thing) = world.things.get_mut(id) {
                    thing.effect = Some(Effect::Swamp { turns, taken, look });
                }
                if taken >= MOST_TAKEN {
                    break 'cells;
                }
            }
        }
    }
    if taken >= MOST_TAKEN || bad > good {
        world.things.remove(id);
    }
}
