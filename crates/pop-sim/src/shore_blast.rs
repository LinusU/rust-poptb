//! A computer player's shaman blasting enemies into the sea (`0x4c6a20`).
//!
//! Every 32 turns, with mana to spare, she looks round her (rings 0x18 to
//! 0x4e of [`crate::rings::square`]) for a cell at the water's edge where
//! more of the other tribes' people stand than of anyone else's: a shore
//! cell beside one all sea, or one all land beside a shore cell. There
//! she casts Blast at the cell on the far side, so the blast throws them
//! towards the water. She goes on looking after she has cast, but must
//! then wait as her player does.

use pop_world::{PersonKind, State, ThingClass, Tribe, World};

use crate::{census, spells};

/// The spell she casts: Blast.
const BLAST: u8 = 2;

/// The rings she looks in, from the first to before the last.
const RINGS: std::ops::Range<u32> = 0x18..0x4f;

/// Mana she keeps over the spell's cost while her tribe is small.
const KEPT_WHILE_FEW: i32 = 50_000;

/// How few her tribe's people are for her to keep that.
const FEW: i32 = 9;

/// How a cell was last set up, by the first byte of its kind's row at
/// `0x5aa328`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lie {
    /// Land all over (1).
    Land,
    /// Sea all over (2).
    Sea,
    /// Part land and part sea (`0x3c`).
    Shore,
}

fn lie(world: &World, cx: i32, cz: i32) -> Lie {
    match world.land.land_corners(cx, cz) {
        4 => Lie::Land,
        0 => Lie::Sea,
        _ => Lie::Shore,
    }
}

/// Her turn at it, on a computer player's turn.
pub(crate) fn turn(world: &mut World, tribe: Tribe) {
    if (world.tick + tribe.index() as u64 + 7) & 0x1f != 0 {
        return;
    }
    let Some(shaman) = spells::shaman(world, tribe) else {
        return;
    };
    if !mana_to_spare(world, tribe) {
        return;
    }
    let Some(me) = world.things.get(shaman) else {
        return;
    };
    let x = (me.pos.x >> 8) as u8 & 0xfe;
    let z = (me.pos.z >> 8) as u8 & 0xfe;
    for index in RINGS {
        let (dx, dz) = crate::rings::square(index);
        let x = x.wrapping_add((dx * 2) as u8);
        let z = z.wrapping_add((dz * 2) as u8);
        let (cx, cz) = ((x >> 1) as i32, (z >> 1) as i32);
        // The cells along z, back along z, along x and back along x, the
        // first that lies as looked for.
        let beside = [(0, 1), (0, -1), (1, 0), (-1, 0)];
        let wanted = match lie(world, cx, cz) {
            Lie::Shore => Lie::Sea,
            Lie::Land => Lie::Shore,
            Lie::Sea => continue,
        };
        let Some(side) = beside
            .iter()
            .position(|&(sx, sz)| lie(world, cx + sx, cz + sz) == wanted)
        else {
            continue;
        };
        if foes_in(world, tribe, cx, cz) < 1 {
            continue;
        }
        // The far side, away from the water.
        let (sx, sz) = beside[side];
        let at_x = x.wrapping_sub((sx * 2) as u8);
        let at_z = z.wrapping_sub((sz * 2) as u8);
        let may = world
            .things
            .get(shaman)
            .is_some_and(|me| spells::may_cast(world, tribe, me))
            && spells::may_cast_more(world, tribe, BLAST);
        if may {
            spells::computer_cast(world, tribe, BLAST, (at_z as u16) << 8 | at_x as u16);
        }
    }
}

/// Whether the tribe has mana enough for Blast (`0x4f4d40`): more than its
/// cost, and while it has no more than nine people [`KEPT_WHILE_FEW`]
/// besides. (With its shaman held to a task of kind `0x14`, the costs of
/// the spells that task is to cast would count too: not ported.)
fn mana_to_spare(world: &World, tribe: Tribe) -> bool {
    let kept = if census::everyone(world, tribe) <= FEW {
        KEPT_WHILE_FEW
    } else {
        0
    };
    kept + world.rules.spells[BLAST as usize].cost < world.tribes[tribe.index()].mana_pool
}

/// How many more of the other tribes' people stand in a cell than of
/// anyone else's (`0x4f45c0`): one of another tribe counts for, unless it
/// is a wild man, an angel of death, listening to a preacher (state
/// 23) or invisible; any
/// other of a tribe against. (Nor would one count with flag `0x10000` of
/// `0x0c`, nor a spy disguised as one of the tribe: not ported. There are
/// no alliances.)
fn foes_in(world: &World, tribe: Tribe, cx: i32, cz: i32) -> i32 {
    world
        .things
        .in_cell(cx as u8 as usize, cz as u8 as usize)
        .filter_map(|id| world.things.get(id))
        .filter_map(|thing| match (thing.class, thing.tribe, thing.person) {
            (ThingClass::Person(kind), Some(theirs), Some(person)) => {
                let foe = !matches!(kind, PersonKind::Wild | PersonKind::AngelOfDeath)
                    && person.state != State(23)
                    && person.invisible == 0
                    && theirs != tribe;
                Some(if foe { 1 } else { -1 })
            }
            _ => None,
        })
        .sum()
}
