//! The order to follow a thing (kind 4, `0x433800`).

use pop_world::{Thing, ThingId, World, WorldPos};

use crate::build::go_straight;
use crate::people::go_to;

/// How near one following is to keep to its route, rather than head
/// straight for the thing.
const NEAR: i32 = 0x438;

/// How near where it is going one following into a building watches
/// for enemies, and how near it is done.
const WATCHES_WITHIN: i32 = 0x1b7;
const DONE_WITHIN: i32 = 0x137;

/// What `0x89` holds as it sets off, and once it goes to a building's
/// yard; otherwise the half cell of the thing as it last went after it.
const SET_OFF: u32 = 1;
const TO_YARD: u32 = 3;

/// A turn of following a thing (kept at `0x72`). Whether it is done:
/// once the thing is gone, or it has come to the yard of a building the
/// thing went into.
///
/// Newly at it, it walks. Then on that turn and every fourth: the thing
/// among a building's cells, it is sent to the building's yard once, and
/// within [`WATCHES_WITHIN`] of where it is going it watches for enemies
/// there and then, and within [`DONE_WITHIN`] it is done. Otherwise, the
/// thing gone to another half cell, [`NEAR`] or more from it along either
/// axis it is sent there anew on every sixteenth turn, and nearer heads
/// straight for it; in the same half cell, it is sent there anew on every
/// eighth turn. (On watching it also sets flag `0x800` of `0x14`, and
/// setting off clears flag `0x20_0000` of `0x0c`: meanings not found.)
pub(crate) fn turn(world: &mut World, thing: &mut Thing, target: ThingId) -> bool {
    let Some(at) = world.things.get(target).cloned() else {
        return true;
    };
    let Some(person) = thing.person else {
        return true;
    };
    let now = person.entered;
    if now {
        let person = thing.person.as_mut().unwrap();
        person.entered = false;
        crate::fights::walk(world, thing);
        thing.person.as_mut().unwrap().work = Some(ThingId(SET_OFF));
    }
    if !now && thing.age & 3 != 0 {
        return false;
    }
    let (cx, cz) = at.pos.cell();
    if let Some(built) = world.land.built(cx as i32, cz as i32) {
        if thing.person.unwrap().work == Some(ThingId(SET_OFF)) {
            thing.person.as_mut().unwrap().work = Some(ThingId(TO_YARD));
            if let Some(yard) = crate::build::building_yard(world, built.building) {
                go_to(world, thing, yard);
            }
        }
        let goal = thing.person.unwrap().goal;
        if within(goal, thing.pos, WATCHES_WITHIN) {
            crate::fights::watch(world, thing);
            let goal = thing.person.unwrap().goal;
            return within(goal, thing.pos, DONE_WITHIN);
        }
        return false;
    }
    let key = ((at.pos.z >> 8) as u32 & 0xfe) << 8 | (at.pos.x >> 8) as u32 & 0xfe;
    if thing.person.unwrap().work != Some(ThingId(key)) {
        thing.person.as_mut().unwrap().work = Some(ThingId(key));
        if !within(at.pos, thing.pos, NEAR) {
            if now || thing.age & 0xf == 0 {
                go_to(world, thing, at.pos);
            }
        } else {
            go_straight(world, thing, at.pos);
        }
    } else if now || thing.age & 7 == 0 {
        go_to(world, thing, at.pos);
    }
    false
}

/// Whether two places are within a reach of each other along both axes,
/// the reach itself counting.
fn within(a: WorldPos, b: WorldPos, reach: i32) -> bool {
    let along = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
    along(a.x, b.x) <= reach && along(a.z, b.z) <= reach
}
