//! A task of kind 9 (`0x4c5cf0`): the player watches its land for
//! enemies. Its idea made it with how far to look and where (see
//! `ideas`). One tribe after another, on each step, it goes through the
//! other tribes' people and then their buildings for one on a cell the
//! player may build on (`0x4f8e10`); then it ends, after sending others
//! after what it found, or else, as an attribute says, after making a
//! task to go about with preachers or with warriors.

use pop_world::computer::{Computer, Task, flags};
use pop_world::{Thing, ThingId, Tribe, World};

use crate::{ideas, tasks};

mod stage {
    pub const BEGIN: u16 = 0;
    pub const LOOKING: u16 = 2;
    pub const FOUND: u16 = 3;
    pub const DONE: u16 = 5;
}

/// Where in its record the task keeps what it keeps.
mod field {
    /// Where it watches about, from how it was made.
    pub const AT: usize = 0x00;
    /// How many cells it watches, from how far: `4 × (n + 1) × n - 1`.
    pub const CELLS: usize = 0x02;
    pub const CLEARED: usize = 0x04;
    /// The last enemy seen, and its half cell.
    pub const SEEN: usize = 0x06;
    pub const SEEN_AT: usize = 0x08;
    /// The first enemy seen, and its half cell.
    pub const ENEMY: usize = 0x0a;
    pub const ENEMY_AT: usize = 0x0c;
    /// A number nothing seen reads.
    pub const SET_TO_50: usize = 0x0e;
    /// Whether it is looking at people (0) or buildings (1), or done.
    pub const PASS: usize = 0x10;
    /// The tribe it looks at next.
    pub const TRIBE: usize = 0x11;
}

/// The kinds of task it makes.
const SEND_AFTER: u8 = 8;
const PREACHERS_ABOUT: u8 = 0xb;
const WARRIORS_ABOUT: u8 = 0xf;
/// The chance in a hundred that a spy passing for one of its own is
/// found out as it is seen on the land, and the turns at ease past which
/// it always is.
const FINDS_SPIES: usize = 0x28;
const PATIENCE: usize = 0x18;

/// The attributes that say whether it is to be on guard with an enemy
/// found, and whether it is to send people about without one.
const ATTRIBUTE_ON_GUARD: usize = 0xf;
const ATTRIBUTE_GO_ABOUT: usize = 0x1f;

/// What a look at one tribe comes to.
enum Look {
    /// Looked through all tribes' people and buildings.
    Done,
    /// Found an enemy.
    Found,
    /// Nothing yet.
    Nothing,
}

/// The half cell a thing is in, x in the low byte.
fn half_cell(thing: &Thing) -> u16 {
    ((thing.pos.z & 0xff00) | (thing.pos.x >> 8)) & 0xfefe
}

/// Whether the player has a task sending people after something within
/// 25 of a half cell, as `0x49c720` has it (`0x4f3f20`).
fn already_sent(computer: &Computer, at: u16) -> bool {
    computer.tasks.iter().any(|task| {
        task.in_use()
            && task.kind == SEND_AFTER
            && crate::to_hut::apart(at, task.i16_at(0x10) as u16) <= 25
    })
}

/// Looks through one other tribe's people or buildings (`0x4f8e10`).
fn look(world: &mut World, tribe: Tribe, index: usize) -> Look {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let pass = task.u8_at(field::PASS);
    if pass >= 2 {
        return Look::Done;
    }
    let players = world.info.num_players;
    let mut other = task.u8_at(field::TRIBE);
    while other < players {
        // Its own and allied tribes (`0x4f6800`) it passes over.
        if world.allied(tribe, Tribe::ALL.get(other as usize).copied()) {
            other += 1;
            continue;
        }
        let them = Tribe::ALL[other as usize];
        let things: Vec<ThingId> = if pass == 1 {
            ideas::buildings_of(world, them)
        } else {
            ideas::people_of(world, them)
        }
        .iter()
        .map(|thing| thing.id)
        .collect();
        let mut found = None;
        for id in things {
            let Some(thing) = world.things.get(id) else {
                continue;
            };
            let (cx, cz) = thing.pos.cell();
            if world.land.builders(cx as i32, cz as i32) & (1 << tribe.index()) == 0 {
                continue;
            }
            // A spy of theirs in the player's own colours is instead
            // unmasked, by chance, with those about it.
            if crate::people::looks_like(thing, tribe) {
                let idle = thing.person.map_or(0, |person| person.idle);
                let draw = world.random.next() % 100;
                let attributes = &world.tribes[tribe.index()].computer.attributes;
                if draw < attributes[FINDS_SPIES] as u32 || (attributes[PATIENCE] as u16) < idle {
                    unmask_about(world, tribe, cx, cz);
                }
                continue;
            }
            if !already_sent(&world.tribes[tribe.index()].computer, half_cell(thing)) {
                found = Some((thing.id, half_cell(thing)));
                break;
            }
        }
        other += 1;
        if let Some((id, at)) = found {
            let task = &mut world.tribes[tribe.index()].computer.tasks[index];
            task.set_u8(field::TRIBE, other);
            task.set_i16(field::SEEN, id.0 as i16);
            task.set_i16(field::SEEN_AT, at as i16);
            return Look::Found;
        }
        // One tribe a step.
        break;
    }
    let task = &mut world.tribes[tribe.index()].computer.tasks[index];
    if other >= players {
        task.set_u8(field::TRIBE, 0);
        task.set_u8(field::PASS, pass + 1);
    } else {
        task.set_u8(field::TRIBE, other);
    }
    Look::Nothing
}

fn task_mut(world: &mut World, tribe: Tribe, index: usize) -> &mut Task {
    &mut world.tribes[tribe.index()].computer.tasks[index]
}

/// A step of the task.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let stage = world.tribes[tribe.index()].computer.tasks[index].stage;
    match stage {
        stage::BEGIN => {
            let computer = &mut world.tribes[tribe.index()].computer;
            computer.flags &= !flags::ENEMY_FOUND;
            let task = &mut computer.tasks[index];
            let reach = task.made_with[0] as i32;
            let cells = (reach + 1) * reach * 4 - 1;
            task.set_i16(field::CELLS, cells as i16);
            task.set_i16(field::AT, task.made_with[1] as i16);
            task.stage = stage::LOOKING;
            task.set_u8(field::SET_TO_50, 0x32);
            task.set_i16(field::ENEMY, 0);
            task.set_u8(field::TRIBE, 0);
            task.set_i16(field::CLEARED, 0);
            task.set_u8(field::PASS, 0);
            looking(world, tribe, index);
        }
        stage::LOOKING => looking(world, tribe, index),
        stage::FOUND => found(world, tribe, index),
        stage::DONE => {
            tasks::let_go_task(world, tribe, index);
            tasks::end(task_mut(world, tribe, index));
        }
        _ => {}
    }
}

fn looking(world: &mut World, tribe: Tribe, index: usize) {
    match look(world, tribe, index) {
        Look::Done => task_mut(world, tribe, index).stage = stage::FOUND,
        Look::Found => {
            let task = task_mut(world, tribe, index);
            if task.i16_at(field::ENEMY) == 0 {
                let (seen, at) = (task.i16_at(field::SEEN), task.i16_at(field::SEEN_AT));
                task.set_i16(field::ENEMY, seen);
                task.set_i16(field::ENEMY_AT, at);
                task.stage = stage::FOUND;
            }
        }
        Look::Nothing => {}
    }
}

/// Done looking: after an enemy found, or else about the land.
fn found(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    if task.i16_at(field::ENEMY) != 0 {
        let computer = &mut world.tribes[tribe.index()].computer;
        if computer.attributes[ATTRIBUTE_ON_GUARD] != 0 {
            computer.flags |= flags::ON_GUARD;
        }
        computer.flags |= flags::ENEMY_FOUND;
        // A task to send people after it.
        let (enemy, at) = (task.i16_at(field::ENEMY), task.i16_at(field::ENEMY_AT));
        crate::to_attack::send_after(world, tribe, enemy as u16, at as u16);
    }
    let computer = &mut world.tribes[tribe.index()].computer;
    if computer.flags & flags::ENEMY_FOUND == 0 {
        computer.flags &= !flags::ON_GUARD;
        if computer.attributes[ATTRIBUTE_GO_ABOUT] != 0
            && let Some(free) = ideas::free_task(computer)
        {
            let (kind, made_with) = if world.random.next() & 1 != 0 {
                (PREACHERS_ABOUT, [0, 0, 1])
            } else {
                (WARRIORS_ABOUT, [0, 0, 0])
            };
            if ideas::wants(world, tribe, kind) {
                let task = &mut world.tribes[tribe.index()].computer.tasks[free];
                tasks::begin(task, kind, made_with, stage::LOOKING);
            }
        }
    }
    task_mut(world, tribe, index).stage = stage::DONE;
}

/// How many tries at a place a step of a task sent about the land makes.
const PLACE_TRIES: u32 = 23;

/// Picks a place about the middle of the tribe's land for a task that
/// watching it made, by the seed (kind 11, `0x4c8c50`, and `0xf`,
/// `0x4c8fe0`): a half cell up to half the span either way of it along x
/// and z, the span four times what its land reaches beyond attribute
/// `0xe`, or the task's own if that is nothing; then of the square rings
/// round that, the first of 23 cells free to rest in (`0x518200`) that
/// the tribe may build on (`0x4f3ef0`).
pub(crate) fn place_about(world: &mut World, tribe: Tribe, span: i32) -> Option<u16> {
    let computer = &world.tribes[tribe.index()].computer;
    let middle = crate::to_build::middle(computer);
    let beyond = computer.reach as i32 - computer.attributes[0xe] as i32;
    let span = if beyond != 0 { beyond * 4 } else { span };
    let (along_x, along_z) = (world.random.next(), world.random.next());
    // As the original reckons it, without a sign.
    let off = |draw: u32| (draw % span as u32) as u8 as i32 - (span >> 1);
    let x = (middle as u8).wrapping_add(off(along_x) as u8);
    let z = ((middle >> 8) as u8).wrapping_add(off(along_z) as u8);
    (0..PLACE_TRIES).find_map(|index| {
        let (dx, dz) = crate::rings::square(index);
        let x = x.wrapping_add((dx * 2) as u8);
        let z = z.wrapping_add((dz * 2) as u8);
        let (cx, cz) = ((x >> 1) as i32, (z >> 1) as i32);
        let middle =
            pop_world::WorldPos::new(((x & 0xfe) as u16 + 1) << 8, ((z & 0xfe) as u16 + 1) << 8);
        (crate::followers::free_to_rest(world, middle)
            && world.land.builders(cx, cz) & 1 << tribe.index() != 0)
            .then_some((z as u16) << 8 | x as u16)
    })
}

/// Those in the cell and the eight round it who pass for the tribe's own
/// and are not invisible are found out (`0x4f35b0` with 1).
fn unmask_about(world: &mut World, tribe: Tribe, cx: usize, cz: usize) {
    for (dx, dz) in (-1..=1).flat_map(|dz| (-1..=1).map(move |dx| (dx, dz))) {
        let x = (cx as i32 + dx).rem_euclid(128) as usize;
        let z = (cz as i32 + dz).rem_euclid(128) as usize;
        let there: Vec<ThingId> = world.things.in_cell(x, z).collect();
        for id in there {
            let found = world.things.get(id).is_some_and(|thing| {
                !world.allied(tribe, thing.tribe)
                    && thing.person.is_some_and(|person| person.invisible == 0)
                    && crate::people::looks_like(thing, tribe)
            });
            if found && let Some(thing) = world.things.get_mut(id) {
                crate::people::unmask(thing);
            }
        }
    }
}
