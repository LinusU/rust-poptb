//! A computer player's shaman goes to defend where its script says
//! (`0x45ff30`), each turn of the player's after its tasks. While the
//! player is to defend ([`flags::DEFEND`]), with no task of kind 2 under
//! way, its shaman, once at ease, looks for a guard tower of the
//! tribe's about the place and goes into it; with none she can get to,
//! she goes to a place about it she can get to. All starts over on every
//! 256th turn.

use pop_world::computer::{Defence, flags};
use pop_world::{BuildingKind, Order, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::{huts, ideas, routes, spells};

mod stage {
    pub const BEGIN: u8 = 0;
    pub const SET_UP: u8 = 1;
    pub const TOWER: u8 = 2;
    pub const GOING_IN: u8 = 3;
    pub const NO_TOWER: u8 = 4;
    pub const PLACE: u8 = 5;
    pub const GOING: u8 = 6;
    pub const THERE: u8 = 7;
}

/// The task kind that keeps the shaman from defending.
const STANDS_IN_THE_WAY: u8 = 2;

/// How many cells she looks at about the place for a tower (the cell and
/// the ring round it), and then for a place (out to the fourth ring).
const TOWER_CELLS: u16 = 9;
const PLACE_CELLS: u16 = 0x51;

/// At most this many ways are tried a turn.
const WAYS_A_TURN: u32 = 2;

/// How near the middle of the place's cell she must be, each way, to be
/// there.
const NEAR: i32 = 0x3ff;

/// What a look at the cells comes to.
enum Look {
    /// Found one; the half cell is kept in [`Defence::found`].
    Found,
    /// Looked at all of them.
    Done,
    /// Not yet.
    NotYet,
}

/// The cell to look at next: the half cell itself, then the square rings
/// round it a cell a step (`0x49c890`, turned a quarter).
fn next_cell(defence: &mut Defence) -> u16 {
    let at = defence.about;
    let cell = if defence.next == 0 {
        at
    } else {
        let (dx, dz) = crate::rings::square(defence.next as u32 - 1);
        let x = (at as u8).wrapping_add((dz * 2) as u8);
        let z = ((at >> 8) as u8).wrapping_add((-dx * 2) as u8);
        (z as u16) << 8 | x as u16
    };
    defence.next += 1;
    cell
}

fn defence(world: &mut World, tribe: Tribe) -> &mut Defence {
    &mut world.tribes[tribe.index()].computer.defence
}

/// Whether the shaman can get from where she is to a place, leaving the
/// route made (`0x4ea920`).
fn can_get_to(world: &mut World, shaman: ThingId, to: WorldPos) -> bool {
    let Some(mut thing) = world.things.get(shaman).cloned() else {
        return false;
    };
    let from = WorldPos::new(thing.pos.x & 0xff00, thing.pos.z & 0xff00);
    let found = routes::try_way_from(world, &mut thing, from, to);
    world.things.put_back(thing);
    found
}

/// The place a half cell's bytes stand for.
fn place(cell: u16) -> WorldPos {
    WorldPos::new((cell & 0xff) << 8, cell & 0xff00)
}

/// Looks for a finished guard tower of the tribe's she can get to, in
/// the next cells (`0x460270`): the tower and the half cell of its yard.
fn tower(world: &mut World, tribe: Tribe, shaman: ThingId) -> (Look, Option<ThingId>) {
    let mut defence = world.tribes[tribe.index()].computer.defence;
    if defence.last < defence.next {
        return (Look::Done, None);
    }
    let mut tried = 0;
    for _ in 0..defence.each_turn {
        if tried >= WAYS_A_TURN {
            break;
        }
        let cell = next_cell(&mut defence);
        let (cx, cz) = ((cell & 0xff) as usize >> 1, (cell >> 8) as usize >> 1);
        let found = world.things.in_cell(cx, cz).find(|&id| {
            world.things.get(id).is_some_and(|thing| {
                thing.class == ThingClass::Building(BuildingKind::GuardTower)
                    && thing.tribe == Some(tribe)
                    && thing.building.is_some_and(|record| !record.under_way)
            })
        });
        let Some(found) = found else {
            continue;
        };
        defence.tower = found.0 as u16;
        *self::defence(world, tribe) = defence;
        let Some(yard) = crate::build::building_yard(world, found) else {
            break;
        };
        if can_get_to(world, shaman, yard) {
            let cell = ((yard.z & 0xff00) | (yard.x >> 8)) & 0xfefe;
            self::defence(world, tribe).found = cell;
            return (Look::Found, Some(found));
        }
        defence = *self::defence(world, tribe);
        tried += 1;
    }
    *self::defence(world, tribe) = defence;
    (Look::NotYet, None)
}

/// Looks for a place about it she can get to, in the next cells
/// (`0x460420`).
fn place_about(world: &mut World, tribe: Tribe, shaman: ThingId) -> Look {
    let mut defence = world.tribes[tribe.index()].computer.defence;
    if defence.last < defence.next {
        return Look::Done;
    }
    let mut tried = 0;
    while tried < defence.each_turn as u32 && tried < WAYS_A_TURN {
        let cell = next_cell(&mut defence);
        *self::defence(world, tribe) = defence;
        if can_get_to(world, shaman, place(cell & 0xfefe)) {
            self::defence(world, tribe).found = cell;
            return Look::Found;
        }
        defence = *self::defence(world, tribe);
        tried += 1;
    }
    Look::NotYet
}

/// A turn of the shaman's defending.
pub(crate) fn turn(world: &mut World, tribe: Tribe) {
    let shaman = spells::shaman(world, tribe);
    let computer = &world.tribes[tribe.index()].computer;
    let stage = computer.defence.stage;
    let blocked = computer
        .tasks
        .iter()
        .any(|task| task.in_use() && task.kind == STANDS_IN_THE_WAY);
    let at_ease = shaman
        .and_then(|id| world.things.get(id))
        .is_some_and(ideas::at_ease);
    let go = computer.flags & flags::DEFEND != 0
        && shaman.is_some()
        && (at_ease || stage != stage::BEGIN)
        && !blocked;
    let Some(shaman) = shaman.filter(|_| go && world.tick & 0xff != 0) else {
        defence(world, tribe).stage = stage::BEGIN;
        return;
    };
    match stage {
        stage::BEGIN => defence(world, tribe).stage = stage::SET_UP,
        stage::SET_UP => {
            let about = world.tribes[tribe.index()].computer.defend_at;
            let defence = defence(world, tribe);
            defence.stage = stage::TOWER;
            defence.next = 0;
            defence.each_turn = 1;
            defence.last = TOWER_CELLS;
            defence.about = about;
        }
        stage::TOWER => match tower(world, tribe, shaman) {
            (Look::Found, Some(found)) => go_in(world, tribe, shaman, found),
            (Look::Done, _) => defence(world, tribe).stage = stage::NO_TOWER,
            _ => {}
        },
        stage::GOING_IN => {
            // (Or back to the start in state 33, not ported.)
            let inside = world
                .things
                .get(shaman)
                .and_then(|thing| thing.person)
                .is_some_and(|person| person.inside);
            if inside {
                defence(world, tribe).stage = stage::THERE;
            }
        }
        stage::NO_TOWER => {
            let defence = defence(world, tribe);
            defence.stage = stage::PLACE;
            defence.next = 0;
        }
        stage::PLACE => match place_about(world, tribe, shaman) {
            Look::Found => defence(world, tribe).stage = stage::GOING,
            Look::Done => defence(world, tribe).stage = stage::BEGIN,
            Look::NotYet => {}
        },
        stage::GOING => {
            let found = world.tribes[tribe.index()].computer.defence.found;
            let middle = WorldPos::new(
                (((found & 0xfe) + 1) << 8) as u16,
                ((((found >> 8) & 0xfe) + 1) << 8) as u16,
            );
            let Some(pos) = world.things.get(shaman).map(|thing| thing.pos) else {
                return;
            };
            let (dx, dz) = pos.delta_to(middle);
            if dx.abs() <= NEAR && dz.abs() <= NEAR {
                defence(world, tribe).stage = stage::THERE;
            } else {
                huts::tell(world, shaman, Order::Walk(middle));
            }
        }
        stage::THERE => {
            let about = world.tribes[tribe.index()].computer.defend_at;
            let defence = defence(world, tribe);
            defence.each_turn = 9;
            defence.last = PLACE_CELLS;
            defence.about = about;
        }
        _ => {}
    }
}

/// Found a tower: with it full but for her, someone comes out of it; and
/// she, at ease, is told to go in (`0x43b180`).
fn go_in(world: &mut World, tribe: Tribe, shaman: ThingId, tower: ThingId) {
    let full_without_her = world
        .things
        .get(tower)
        .and_then(|thing| thing.building)
        .filter(|record| record.people_inside() >= 1)
        .and_then(|record| record.inside[0]);
    if let Some(first) = full_without_her {
        if first == shaman {
            defence(world, tribe).stage = stage::GOING_IN;
            return;
        }
        if let Some(mut thing) = world.things.get(first).cloned() {
            huts::leave(world, &mut thing, tower);
            world.things.put_back(thing);
        }
    }
    defence(world, tribe).stage = stage::GOING_IN;
    let looks_up = world
        .things
        .get(shaman)
        .and_then(|thing| thing.person)
        .is_some_and(|person| person.state.looks_up());
    if looks_up {
        huts::tell(world, shaman, Order::Enter(tower));
    } else {
        defence(world, tribe).stage = stage::BEGIN;
    }
}
