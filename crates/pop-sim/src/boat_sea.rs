//! Whether a computer player's boat hut has sea enough before it (in
//! `0x4615f0`).
//!
//! On turns when twice the tribe's index, the turn and `0x11` make a
//! multiple of 256, the first of its boat huts (oldest first) has the
//! cells of sea counted that can be reached from six half cells before
//! it, up to 100 (`0x4f6fd0`). With fewer, the player's attribute `0x2d`
//! is set: the hut is on a lake. With attribute `0x2c` set the hut is
//! first set to be dismantled (`0x40a0c0`).

use std::collections::HashSet;

use pop_world::{BuildingKind, ThingClass, Tribe, World};

/// The player's attribute that says its boat hut is on a lake.
const ON_A_LAKE: usize = 0x2d;

/// The player's attribute that has such a hut dismantled.
const DISMANTLES: usize = 0x2c;

/// How many cells of sea are enough.
const ENOUGH: i32 = 100;

/// How far before the hut, in half cells, the sea is looked for.
const BEFORE: u8 = 6;

/// How many half cells the original's list of cells to look from holds:
/// one written past it ends the count at [`LIST_FULL`].
const LIST: usize = 99;
const LIST_FULL: i32 = 0x65;

pub(crate) fn now_and_then(world: &mut World, tribe: Tribe) {
    if (tribe.index() as u64 * 2 + world.tick + 0x11) & 0xff != 0 {
        return;
    }
    let Some((hut, corner, angle)) = crate::ideas::buildings_of(world, tribe)
        .into_iter()
        .find(|thing| thing.class == ThingClass::Building(BuildingKind::BoatHut))
        .and_then(|thing| Some((thing.id, thing.building?.corner, thing.angle)))
    else {
        return;
    };
    let mut x = (corner.x >> 8) as u8 & 0xfe;
    let mut z = (corner.z >> 8) as u8 & 0xfe;
    match (angle as i16 as i32 / 0x200) & 3 {
        0 => z = z.wrapping_add(BEFORE),
        1 => x = x.wrapping_add(BEFORE),
        2 => z = z.wrapping_sub(BEFORE),
        _ => x = x.wrapping_sub(BEFORE),
    }
    if sea_from(world, (x, z), ENOUGH) < ENOUGH {
        if world.tribes[tribe.index()].computer.attributes[DISMANTLES] != 0 {
            crate::dismantle::set(world, hut, true);
        }
        world.tribes[tribe.index()].computer.attributes[ON_A_LAKE] = 1;
    }
}

/// How many cells of sea all over can be reached from a half cell, up
/// to `most` (`0x4f6fd0`), row by row along x. If the half cell is not
/// sea, the first of those two half cells along x, back along x, along z
/// and back along z that is is begun from; with none, -1.
fn sea_from(world: &World, (x, z): (u8, u8), most: i32) -> i32 {
    let sea = |(x, z): (u8, u8)| world.land.is_set_up_sea((x >> 1) as i32, (z >> 1) as i32);
    let start = if sea((x, z)) {
        (x, z)
    } else {
        let beside = [
            (x.wrapping_add(2), z),
            (x.wrapping_sub(2), z),
            (x, z.wrapping_add(2)),
            (x, z.wrapping_sub(2)),
        ];
        match beside.into_iter().find(|&cell| sea(cell)) {
            Some(cell) => cell,
            None => return -1,
        }
    };
    let mut seen = HashSet::new();
    let key = |(x, z): (u8, u8)| (x >> 1, z >> 1);
    let mut list = vec![start];
    let mut next = 0;
    let mut count = 0;
    while next < list.len() {
        if count >= most {
            return count;
        }
        let (x, z) = list[next];
        next += 1;
        if sea((x, z)) && seen.insert(key((x, z))) {
            count += 1;
        }
        // Along the row each way, while sea not yet counted, each with
        // the cells beside it along z to look from later.
        for step in [0u8.wrapping_sub(2), 2] {
            let mut at = (x.wrapping_add(step), z);
            while sea(at) && !seen.contains(&key(at)) && count < most {
                count += 1;
                seen.insert(key(at));
                for side in [(at.0, at.1.wrapping_add(2)), (at.0, at.1.wrapping_sub(2))] {
                    if sea(side) && !seen.contains(&key(side)) {
                        if list.len() == LIST {
                            return LIST_FULL;
                        }
                        list.push(side);
                    }
                }
                at = (at.0.wrapping_add(step), at.1);
            }
        }
    }
    count
}
