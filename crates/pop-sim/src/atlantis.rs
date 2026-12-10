//! Atlantis set (effect model 89, state 74): a level's sunken island.
//!
//! Made, the effect goes into state 74 (`0x478c00`), and on its turn
//! (`0x478c60`) it sinks the land about it: the points of the 25 by 25
//! cells about its own are lowered to the sea, and the things in those
//! cells are gone. (It keeps a record of the heights, up to 254, and of
//! up to 50 of the things, to raise the island again: not ported.) The
//! land about it is then set up anew (`0x44ddf0` with 13), and the effect
//! is gone. Level 10's is so before its first turn.

use pop_world::{ThingClass, ThingId, World};

/// The effect's model.
const ATLANTIS_SET: u8 = 89;
/// How many cells the square goes out from the effect's own each way.
const REACH: i32 = 12;
/// How far about the effect the land is set up anew.
const SET_UP: i32 = 13;

/// Sinks the island of every Atlantis set in the world.
pub fn sink_loaded(world: &mut World) {
    let sets: Vec<ThingId> = world
        .things
        .iter()
        .filter(|thing| !thing.dormant && thing.class == ThingClass::Marker(7, ATLANTIS_SET))
        .map(|thing| thing.id)
        .collect();
    for id in sets {
        sink(world, id);
    }
}

fn sink(world: &mut World, id: ThingId) {
    let Some(set) = world.things.get(id) else {
        return;
    };
    let (cx, cz) = set.pos.cell();
    let (cx, cz) = (cx as i32, cz as i32);
    for z in cz - REACH..=cz + REACH {
        for x in cx - REACH..=cx + REACH {
            let (x, z) = (
                x.rem_euclid(pop_world::MAP_SIZE as i32),
                z.rem_euclid(pop_world::MAP_SIZE as i32),
            );
            world.land.write_height(x, z, 0);
            let there: Vec<ThingId> = world.things.in_cell(x as usize, z as usize).collect();
            // The set itself goes last (`0x4edcf0`).
            for thing in there.into_iter().filter(|&thing| thing != id) {
                world.things.remove(thing);
            }
        }
    }
    world.land.set_up_around(cx, cz, SET_UP);
    world.things.remove(id);
}
