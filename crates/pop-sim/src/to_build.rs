//! A task of kind 0 (`0x4c6da0`): a computer player lays out a building
//! of a model about a place, gathers braves to build it, and sends them.
//! It was made with the model, the place as a half cell, and a third
//! number that keeps a guard tower from going where the script said
//! ([`flags::PLACE`]).
//!
//! The place is looked for in the square rings round the half cell
//! (`0x49c890`), a few a turn, on the side of it the script wants
//! ([`Computer::side`]): the first where the building may stand
//! ([`build::may_stand`]) and that can be got to from the middle of the
//! tribe's land is laid out. The first building so laid out gives the
//! tribe its middle. Boat and balloon huts, which look round each cell
//! four ways and at the water, are not ported.

use pop_world::computer::{Computer, flags};
use pop_world::{BuildingKind, Order, PersonKind, State, ThingId, Tribe, World, WorldPos};

use crate::{build, ideas, people, routes, tasks};

mod stage {
    pub const BEGIN: u16 = 0;
    pub const LOOKING: u16 = 2;
    pub const LAID_OUT: u16 = 3;
    pub const WAITING: u16 = 4;
    pub const GATHERING: u16 = 5;
    pub const GATHERED: u16 = 6;
    pub const SENDING: u16 = 7;
    pub const BUILDING: u16 = 8;
    pub const DONE: u16 = 9;
}

/// Where in its record the task keeps what it is at.
mod field {
    /// The half cell it builds about, and then the one it laid out on.
    pub const AT: usize = 0x00;
    /// How many cells it looks at at most.
    pub const LAST: usize = 0x02;
    /// The next cell of the rings to look at.
    pub const NEXT: usize = 0x04;
    /// Counts up while the building waits on its builders.
    pub const WAITED: usize = 0x06;
    /// How far the building had come when last looked at.
    pub const PROGRESS: usize = 0x08;
    /// The model of building.
    pub const MODEL: usize = 0x09;
    /// How many cells it looks at a turn.
    pub const A_TURN: usize = 0x0a;
    /// Set once the building stands finished.
    pub const FINISHED: usize = 0x0b;
    /// How many it gathered.
    pub const GATHERED: usize = 0x0c;
    /// Turns it has seen the building short of builders.
    pub const SHORT: usize = 0x0d;
    /// The way the building is to face.
    pub const FACING: usize = 0x0e;
    /// Whether it is a boat or balloon hut.
    pub const BY_WATER: usize = 0x0f;
    /// How the rings are turned.
    pub const TURNED: usize = 0x10;
}

/// How many cells it looks at at most, and a turn; for boat and balloon
/// huts fewer a turn, and more in all.
const LAST: i16 = 2000;
const A_TURN: u8 = 40;
const LAST_BY_WATER: i16 = 0xdac;
const A_TURN_BY_WATER: u8 = 10;

/// At most this many cells where the building may stand are tried a turn
/// for a way there.
const TRIED_A_TURN: u32 = 5;

/// How many braves it gathers to build (`0x4f5d20`).
const BUILDERS: u8 = 2;

/// How long the player waits once it has its people.
const AFTER_GATHERING: u8 = 20;

/// Turns it waits on a building short of builders before it gathers
/// more.
const SHORT_FOR: u8 = 0xf;

/// What the waits add up to before it makes a task of kind 1.
const WAITED_FOR: u16 = 0xc9;

/// The attribute that has the rings turned a way drawn at random.
const ATTRIBUTE_TURN: usize = 0x1e;

/// A guard tower, which may go where the script said.
const TOWER: u8 = 4;

/// What looking comes to (`0x4f7aa0`).
enum Look {
    /// Not found yet.
    NotYet,
    /// Laid out.
    Found,
    /// Looked everywhere, or nobody to try the way with.
    Never,
}

fn task_mut(world: &mut World, tribe: Tribe, index: usize) -> &mut pop_world::computer::Task {
    &mut world.tribes[tribe.index()].computer.tasks[index]
}

/// The middle of the tribe's land (`0x4f6020`).
pub(crate) fn middle(computer: &Computer) -> u16 {
    computer.middle.unwrap_or(computer.shaman_start)
}

/// How far one half cell is from another, each way the short way round.
fn towards(from: u16, to: u16) -> (i32, i32) {
    let short = |d: i32| {
        if d < -0x80 {
            d + 0x100
        } else if d > 0x80 {
            d - 0x100
        } else {
            d
        }
    };
    (
        short((to & 0xff) as i32 - (from & 0xff) as i32),
        short((to >> 8) as i32 - (from >> 8) as i32),
    )
}

/// Whether a half cell is on the side of the place the player wants
/// (`0x4f3dc0`): 0 any; 1 on or beyond it along z, 2 on or before it, 3
/// on or beyond it along x, 4 on or before it; 5 to 8 a half of the
/// land cut slantwise. Anything else, none.
fn on_side(side: u8, about: u16, cell: u16) -> bool {
    let (x, z) = towards(about, cell);
    match side {
        0 => true,
        1 => z >= 0,
        2 => z <= 0,
        3 => x >= 0,
        4 => x <= 0,
        5 => x <= z,
        6 => -x == z || -z < x,
        7 => x <= -z,
        8 => z <= x,
        _ => false,
    }
}

/// The middle of a cell given as a half cell.
fn cell_middle(at: u16) -> WorldPos {
    WorldPos::new(
        (((at & 0xfe) + 1) << 8) as u16,
        ((((at >> 8) & 0xfe) + 1) << 8) as u16,
    )
}

/// Looks at the next cells for a place to lay the building out, and lays
/// it out at the first that will do (`0x4f7aa0`).
fn look(world: &mut World, tribe: Tribe, index: usize) -> Look {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    if (task.i16_at(field::LAST) as u16) < task.i16_at(field::NEXT) as u16 {
        return Look::Never;
    }
    // Someone of the tribe's to try the way with: the first not in a
    // vehicle. (Or one in a vehicle with flag `0x2000000` of `0x10`,
    // not ported.)
    let walker = tasks::people_of(world, tribe).into_iter().find(|&id| {
        world
            .things
            .get(id)
            .and_then(|thing| thing.person)
            .is_some_and(|person| person.vehicle.is_none())
    });
    let Some(walker) = walker else {
        return Look::Never;
    };
    let model = task.u8_at(field::MODEL);
    let Some(kind) = BuildingKind::from_number(model) else {
        return Look::NotYet;
    };
    // A boat hut (models 13 and 14) is tried every way round, and the
    // first that will do is taken.
    let any_way = (13..=14).contains(&model);
    let by_water = task.u8_at(field::BY_WATER) != 0;
    let computer = &world.tribes[tribe.index()].computer;
    let (from, side) = (cell_middle(middle(computer)), computer.side);
    let about = task.i16_at(field::AT) as u16;
    let facing = task.u8_at(field::FACING);
    let mut fit = 0;
    for _ in 0..task.u8_at(field::A_TURN) {
        if fit >= TRIED_A_TURN {
            break;
        }
        let task = task_mut(world, tribe, index);
        let next = task.i16_at(field::NEXT) as u16;
        let (dx, dz) = crate::rings::square_turned(next as u32, task.u8_at(field::TURNED));
        task.set_i16(field::NEXT, next.wrapping_add(1) as i16);
        let x = (about as u8).wrapping_add((dx * 2) as u8);
        let z = ((about >> 8) as u8).wrapping_add((dz * 2) as u8);
        let cell = (z as u16) << 8 | x as u16;
        if !on_side(side, about, cell) {
            continue;
        }
        let facing = if any_way {
            let fits = |facing: u8| {
                build::may_stand(world, tribe, kind, facing, (x, z))
                    && (!by_water || sea_by(world, kind, facing, (x, z)))
            };
            match (0..4).find(|&facing| fits(facing)) {
                Some(facing) => facing,
                None => continue,
            }
        } else if build::may_stand(world, tribe, kind, facing, (x, z)) {
            facing
        } else {
            continue;
        };
        fit += 1;
        let Some(mut thing) = world.things.get(walker).cloned() else {
            return Look::Never;
        };
        let found = routes::try_way_from(world, &mut thing, from, cell_middle(cell));
        world.things.put_back(thing);
        if found {
            build::lay_out(world, tribe, kind, facing, (x, z));
            task_mut(world, tribe, index).set_i16(field::AT, cell as i16);
            return Look::Found;
        }
    }
    Look::NotYet
}

/// How many cells of sea a boat hut needs open to it.
const SEA_ENOUGH: i32 = 100;

/// Whether a boat hut laid out so would put out into enough sea (`0x4f6b50`):
/// it has a cell to put out from, and the sea there reaches at least 100
/// cells.
fn sea_by(world: &World, kind: BuildingKind, facing: u8, at: (u8, u8)) -> bool {
    build::dock(world, kind, facing, at)
        .is_some_and(|dock| sea_about(world, dock, SEA_ENOUGH) >= SEA_ENOUGH)
}

/// How many cells of sea, as last set up, there are about a cell given in
/// half cells, up to a limit (`0x4f6fd0`): from the cell, or if it is not
/// sea the first of those at +x, -x, +z and -z that is, rows are filled
/// out along x, and the cells next to them along z waiting to be looked
/// at kept, 99 at most (with more it gives 101). -1 with no sea there.
fn sea_about(world: &World, at: (u8, u8), limit: i32) -> i32 {
    const WAITING: usize = 99;
    let sea = |(x, z): (u8, u8)| world.land.is_set_up_sea((x >> 1) as i32, (z >> 1) as i32);
    let step = |(x, z): (u8, u8), dx: i8, dz: i8| {
        (
            x.wrapping_add((dx as u8).wrapping_mul(2)),
            z.wrapping_add((dz as u8).wrapping_mul(2)),
        )
    };
    let start = if sea(at) {
        at
    } else {
        match [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .into_iter()
            .map(|(dx, dz)| step(at, dx, dz))
            .find(|&next| sea(next))
        {
            Some(next) => next,
            None => return -1,
        }
    };
    let cell = |(x, z): (u8, u8)| (x >> 1, z >> 1);
    let mut seen = std::collections::HashSet::new();
    let mut waiting = vec![start];
    let mut read = 0;
    let mut count = 0;
    while read < waiting.len() {
        if count >= limit {
            return count;
        }
        let at = waiting[read];
        read += 1;
        if sea(at) && seen.insert(cell(at)) {
            count += 1;
        }
        for way in [-1, 1] {
            let mut along = step(at, way, 0);
            while sea(along) && !seen.contains(&cell(along)) && count < limit {
                count += 1;
                seen.insert(cell(along));
                for next in [step(along, 0, 1), step(along, 0, -1)] {
                    if sea(next) && !seen.contains(&cell(next)) {
                        waiting.push(next);
                        if waiting.len() > WAITING {
                            return limit + 1;
                        }
                    }
                }
                along = step(along, way, 0);
            }
        }
    }
    count
}

/// Looks for a place, and then gathers builders, or the guard tower's
/// place is first made the middle; or gives up.
fn looking(world: &mut World, tribe: Tribe, index: usize) {
    match look(world, tribe, index) {
        Look::Found => {
            let task = task_mut(world, tribe, index);
            if task.u8_at(field::MODEL) == TOWER {
                task.stage = stage::LAID_OUT;
            } else {
                task.stage = stage::WAITING;
                task.set_u8(field::GATHERED, 0);
            }
        }
        Look::Never => {
            let task = task_mut(world, tribe, index);
            task.stage = stage::DONE;
            task.set_u8(field::FINISHED, 0);
        }
        Look::NotYet => {}
    }
}

/// What stands on a half cell's cell.
pub(crate) fn on(world: &World, at: u16) -> Option<ThingId> {
    world
        .land
        .taken_by((at & 0xff) as i32 >> 1, (at >> 8) as i32 >> 1)
        .filter(|&id| world.things.get(id).is_some())
}

/// The shape a building on the half cell's cell is built from, or the
/// shape there.
pub(crate) fn shape_on(world: &World, at: u16) -> Option<ThingId> {
    let id = on(world, at)?;
    let thing = world.things.get(id)?;
    match thing.building {
        Some(record) => record
            .shape
            .filter(|&shape| world.things.get(shape).is_some()),
        None => Some(id),
    }
}

/// Counts up how long the building has waited, by how many tasks the
/// player has under way (`0x462750`); at `0xc9` it may have a task of
/// kind 1 made about it (`0x4f6320`).
fn wait(world: &mut World, tribe: Tribe, index: usize) {
    let computer = &mut world.tribes[tribe.index()].computer;
    let under_way = computer.tasks.iter().filter(|task| task.in_use()).count() as u16;
    let task = &mut computer.tasks[index];
    let waited = (task.i16_at(field::WAITED) as u16).wrapping_add(under_way);
    task.set_i16(field::WAITED, waited as i16);
    if waited < WAITED_FOR {
        return;
    }
    task.set_i16(field::WAITED, 0);
    let at = task.i16_at(field::AT) as u16 as u32;
    let Some(free) = ideas::free_task(computer) else {
        return;
    };
    if ideas::wants(world, tribe, 1) {
        let task = &mut world.tribes[tribe.index()].computer.tasks[free];
        tasks::begin(task, 1, [at, 0x30, 0x3fff], 0);
        // The wood is for the building, not the middle of the land.
        task.set_u8(0x0c, 0);
    }
}

/// A step of the task.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    match task.stage {
        stage::BEGIN => {
            let attribute = world.tribes[tribe.index()].computer.attributes[ATTRIBUTE_TURN];
            let turned = if attribute != 0 {
                (world.random.next() & 3) as u8
            } else {
                1
            };
            let computer = &world.tribes[tribe.index()].computer;
            let place = (computer.flags & flags::PLACE != 0).then_some(computer.place);
            let model = task.made_with[0] as u8;
            let task = task_mut(world, tribe, index);
            task.stage = stage::LOOKING;
            task.set_u8(field::MODEL, model);
            task.set_i16(field::AT, task.made_with[1] as u16 as i16);
            task.set_i16(field::NEXT, 0);
            task.set_u8(field::TURNED, turned);
            if (13..=14).contains(&model) {
                task.set_i16(field::LAST, LAST_BY_WATER);
                task.set_u8(field::FACING, 0);
                task.set_u8(field::A_TURN, A_TURN_BY_WATER);
                task.set_u8(field::BY_WATER, 1);
            } else {
                // A guard tower goes where the script says, if it said.
                if model == TOWER
                    && task.made_with[2] == 0
                    && let Some(place) = place
                {
                    task.set_i16(field::AT, place as i16);
                }
                task.set_i16(field::LAST, LAST);
                let facing = (world.random.next() & 3) as u8;
                let task = task_mut(world, tribe, index);
                task.set_u8(field::FACING, facing);
                task.set_u8(field::A_TURN, A_TURN);
                task.set_u8(field::BY_WATER, 0);
            }
            looking(world, tribe, index);
        }
        stage::LOOKING => looking(world, tribe, index),
        stage::LAID_OUT => {
            // The first laid out gives the tribe its middle: the half
            // cell of the shape's yard.
            let at = task.i16_at(field::AT) as u16;
            let computer = &world.tribes[tribe.index()].computer;
            if task.made_with[2] == 0
                && computer.middle.is_none()
                && let Some(yard) = on(world, at)
                    .and_then(|id| world.things.get(id))
                    .and_then(|thing| thing.shape.as_ref())
                    .and_then(|shape| build::yard(world, shape))
            {
                let middle = ((yard.z >> 8) & 0xfe) << 8 | ((yard.x >> 8) & 0xfe);
                let computer = &mut world.tribes[tribe.index()].computer;
                computer.middle = Some(middle);
                computer.reach = 0;
            }
            let task = task_mut(world, tribe, index);
            task.stage = stage::WAITING;
            task.set_u8(field::GATHERED, 0);
        }
        stage::WAITING => {
            let computer = &mut world.tribes[tribe.index()].computer;
            if tasks::gather(computer, index) {
                computer.tasks[index].stage = stage::GATHERING;
            }
        }
        stage::GATHERING => {
            let at = task.i16_at(field::AT) as u16;
            let picked = tasks::pick(world, tribe, PersonKind::Brave, at, BUILDERS, 0, None);
            if picked.is_empty() {
                task_mut(world, tribe, index).stage = stage::DONE;
                return;
            }
            let task = task_mut(world, tribe, index);
            let gathered = task.u8_at(field::GATHERED).wrapping_add(picked.len() as u8);
            task.set_u8(field::GATHERED, gathered);
            for id in picked {
                let Some(mut thing) = world.things.get(id).cloned() else {
                    continue;
                };
                if !thing
                    .person
                    .is_some_and(|person| people::past_saving(person.state))
                {
                    people::enter(world, &mut thing, State::TO_TASK);
                }
                world.things.put_back(thing);
            }
            let computer = &mut world.tribes[tribe.index()].computer;
            computer.tasks[index].stage = stage::GATHERED;
            computer.gathered_wait = AFTER_GATHERING;
        }
        stage::GATHERED => task_mut(world, tribe, index).stage = stage::SENDING,
        stage::SENDING => {
            let at = task.i16_at(field::AT) as u16;
            let Some(shape) = shape_on(world, at) else {
                // Nothing to build: those gathered are let go
                // (`0x4f65e0`, which also has them rest where they stand,
                // not ported).
                tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
                tasks::let_go(world, tribe, None);
                let task = task_mut(world, tribe, index);
                task.stage = stage::DONE;
                task.set_u8(field::FINISHED, 0);
                return;
            };
            tasks::send(world, tribe, &[Order::Build(shape)], None);
            tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
            let task = task_mut(world, tribe, index);
            task.stage = stage::BUILDING;
            task.set_u8(field::SHORT, 0);
            task.set_u8(field::PROGRESS, 0);
            task.set_i16(field::WAITED, 0);
        }
        stage::BUILDING => {
            let at = task.i16_at(field::AT) as u16;
            let there = on(world, at).and_then(|id| world.things.get(id));
            let Some(there) = there.filter(|there| there.tribe == Some(tribe)) else {
                let task = task_mut(world, tribe, index);
                task.stage = stage::DONE;
                task.set_u8(field::FINISHED, 0);
                return;
            };
            let shape = match there.building {
                None => {
                    let id = there.id;
                    wait(world, tribe, index);
                    Some(id)
                }
                Some(record) if !record.under_way => {
                    let task = task_mut(world, tribe, index);
                    task.stage = stage::DONE;
                    task.set_u8(field::FINISHED, 1);
                    return;
                }
                Some(record) => {
                    let task = task_mut(world, tribe, index);
                    if task.u8_at(field::PROGRESS) != record.progress {
                        task.set_u8(field::PROGRESS, record.progress);
                        task.set_i16(field::WAITED, 0);
                    } else {
                        wait(world, tribe, index);
                    }
                    record.shape
                }
            };
            let workers = shape
                .and_then(|id| world.things.get(id))
                .and_then(|thing| thing.shape.as_ref())
                .map_or(0, |shape| shape.worker_count);
            if workers < BUILDERS {
                let task = task_mut(world, tribe, index);
                let short = task.u8_at(field::SHORT);
                if short <= SHORT_FOR {
                    task.set_u8(field::SHORT, short + 1);
                } else {
                    task.stage = stage::WAITING;
                    task.set_u8(field::GATHERED, workers);
                }
            }
        }
        stage::DONE => {
            tasks::let_go_task(world, tribe, index);
            tasks::end(task_mut(world, tribe, index));
        }
        _ => {}
    }
}
