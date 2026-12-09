//! The land a tribe may build on: every cell its buildings reach
//! (`0x4f6cc0`), a bit for each tribe in the high four bits of the
//! cell's `0x0f`. Every 128 turns a tribe's buildings mark what they
//! reach; a building pulled down unmarks it, whatever else of the
//! tribe's still reaches it, until they next mark it.

use pop_world::thing::BuildingKind;
use pop_world::{Thing, ThingClass, Tribe, World};

/// What [`pop_world::TribeState::player`] is for a computer player.
const COMPUTER: u8 = 1;

/// How far a building reaches, by the rows of cells about it: for each
/// row, how many cells it reaches either way along x (`0x5d56b4` on).
const ROWS_5: [u8; 5] = [2, 3, 4, 4, 4];
const ROWS_7: [u8; 7] = [3, 4, 5, 6, 6, 6, 6];
const ROWS_9: [u8; 9] = [3, 5, 6, 7, 7, 8, 8, 8, 8];
const ROWS_11: [u8; 11] = [5, 6, 8, 8, 9, 10, 10, 10, 10, 10, 10];

/// How far a tribe's buildings reach: as far as its computer player
/// says (5, 7 or 9; 11 for anything else), else 11.
fn reach(world: &World, tribe: Tribe) -> u8 {
    let state = &world.tribes[tribe.index()];
    if state.player == COMPUTER {
        state.computer.limit
    } else {
        11
    }
}

/// Marks the cells a building reaches as its tribe's to build on, or
/// unmarks them (`0x4f6cc0`). The rows go from `2 × (n - 1)` half cells
/// before it along z to as many after, the middle row and the one after
/// it the widest; only cells all of land are marked.
fn mark(world: &mut World, building: &Thing, reach: u8, may: bool) {
    let Some(tribe) = building.tribe else {
        return;
    };
    let rows: &[u8] = match reach {
        5 => &ROWS_5,
        7 => &ROWS_7,
        9 => &ROWS_9,
        _ => &ROWS_11,
    };
    let n = rows.len();
    let x = (building.pos.x >> 8) as u8 & 0xfe;
    let mut z = ((building.pos.z >> 8) as u8 & 0xfe).wrapping_sub(2 * (n as u8 - 1));
    for row in (0..n).chain((1..n).rev()) {
        let across = rows[row];
        let mut x = x.wrapping_sub(2 * across);
        for _ in 0..2 * across as u32 + 1 {
            let (cx, cz) = ((x >> 1) as i32, (z >> 1) as i32);
            if world.land.is_all_land(cx, cz) {
                world.land.mark_builder(cx, cz, tribe, may);
            }
            x = x.wrapping_add(2);
        }
        z = z.wrapping_add(2);
    }
}

/// A tribe's turn at its land (`0x4f6c20`): every 128 turns, at a turn
/// of its own, each of its buildings marks what it reaches. Vaults of
/// knowledge and prisons are not among its buildings (`0x4ecf28`), so
/// mark nothing.
pub(crate) fn turn(world: &mut World, tribe: Tribe) {
    if (tribe.index() as u64 * 8 + world.tick + 0x11) & 0x7f != 0 {
        return;
    }
    let reach = reach(world, tribe);
    let buildings: Vec<Thing> = world
        .things()
        .filter(|thing| match thing.class {
            ThingClass::Building(kind) => {
                !matches!(kind, BuildingKind::VaultOfKnowledge | BuildingKind::Prison)
            }
            _ => false,
        })
        .filter(|thing| thing.tribe == Some(tribe))
        .cloned()
        .collect();
    for building in &buildings {
        mark(world, building, reach, true);
    }
}

/// A building pulled down no longer marks what it reached
/// (`0x403860`).
pub(crate) fn pulled_down(world: &mut World, building: &Thing) {
    let Some(tribe) = building.tribe else {
        return;
    };
    let reach = reach(world, tribe);
    mark(world, building, reach, false);
}
