//! A task of kind 7 (`0x4c8910`): someone is sent into one of the
//! tribe's guard towers. It was made with the tower and the kind of
//! person to put there, or 0 for a firewarrior or a preacher; its record
//! keeps the two kinds it takes (`0x04`, `0x08`).

use pop_world::{Order, State, ThingId, Tribe, World};

use crate::{huts, ideas, people, tasks};

mod stage {
    pub const BEGIN: u16 = 0;
    pub const WAITING: u16 = 2;
    pub const GATHERING: u16 = 3;
    pub const GATHERED: u16 = 4;
    pub const SENDING: u16 = 5;
    pub const SENT: u16 = 6;
    pub const DONE: u16 = 7;
}

mod field {
    pub const GATHERED: usize = 0x00;
    pub const KIND: usize = 0x04;
    pub const OR_KIND: usize = 0x08;
}

/// The kind of task.
const TOWER: u8 = 7;

/// Bit 2 of a task's flags: it is to be given up.
const GIVEN_UP: u32 = 2;

/// How long the player waits once it has its person.
const AFTER_GATHERING: u8 = 20;

/// The kinds a tower is given without the task saying.
const FIREWARRIOR: i32 = 6;
const PREACHER: i32 = 4;
/// The shaman's model.
const SHAMAN: i32 = 7;

/// Has a computer player send one of a kind into its guard tower about
/// a half cell (script command `0x45`, `0x4e67b0`): the first of the
/// tribe's towers that is not under way in the cells of the square of
/// three about it (`0x4f33d0`), unless someone of that kind, or the
/// shaman, is inside already. It takes a free task, wanted or not.
pub(crate) fn send_to(world: &mut World, tribe: Tribe, kind: i32, at: u16) {
    let Some(slot) = ideas::free_task(&world.tribes[tribe.index()].computer) else {
        return;
    };
    let Some(tower) = tower_about(world, tribe, at) else {
        return;
    };
    let there = inside(world, tower)
        .iter()
        .any(|&(_, model)| model == kind || model == SHAMAN);
    if there {
        return;
    }
    let task = &mut world.tribes[tribe.index()].computer.tasks[slot];
    tasks::begin(task, TOWER, [tower.0, kind as u32, 0], 0);
}

/// The first of a tribe's guard towers, not under way, in the cells of
/// the square of three about a half cell, each cell's things the latest
/// first.
fn tower_about(world: &World, tribe: Tribe, at: u16) -> Option<ThingId> {
    let (x0, z0) = (
        (at as u8).wrapping_sub(2),
        ((at >> 8) as u8).wrapping_sub(2),
    );
    for dz in 0..3u8 {
        for dx in 0..3u8 {
            let x = x0.wrapping_add(dx * 2) >> 1;
            let z = z0.wrapping_add(dz * 2) >> 1;
            let found = world.things.in_cell(x as usize, z as usize).find(|&id| {
                world.things.get(id).is_some_and(|thing| {
                    thing.tribe == Some(tribe)
                        && thing.class
                            == pop_world::ThingClass::Building(pop_world::BuildingKind::GuardTower)
                        && thing.building.is_some_and(|record| !record.under_way)
                })
            });
            if found.is_some() {
                return found;
            }
        }
    }
    None
}

/// Those inside a building, in its one place a tower has, and their
/// models.
fn inside(world: &World, building: ThingId) -> Vec<(ThingId, i32)> {
    let Some(record) = world.things.get(building).and_then(|thing| thing.building) else {
        return Vec::new();
    };
    record.inside[..1]
        .iter()
        .flatten()
        .filter_map(|&id| {
            let thing = world.things.get(id)?;
            match thing.class {
                pop_world::ThingClass::Person(kind) => Some((id, kind as i32 + 1)),
                _ => None,
            }
        })
        .collect()
}

/// Puts those inside the tower out who are not of the kinds it takes,
/// nor the shaman (`0x407490`).
fn put_out_others(world: &mut World, tower: ThingId, kinds: [i32; 2]) {
    for (id, model) in inside(world, tower) {
        if kinds.contains(&model) || model == SHAMAN {
            continue;
        }
        let Some(mut thing) = world.things.get(id).cloned() else {
            continue;
        };
        huts::leave(world, &mut thing, tower);
        world.things.put_back(thing);
    }
}

fn task_mut(world: &mut World, tribe: Tribe, index: usize) -> &mut pop_world::computer::Task {
    &mut world.tribes[tribe.index()].computer.tasks[index]
}

/// A step of the task.
///
/// * With its tower gone, or given up, it lets go of those it has and is
///   over.
/// * Begun, it takes the kinds: those it was made with, else a
///   firewarrior or a preacher. With one of them, or the shaman, inside
///   already, it is done; anyone else inside is put out. Then it waits
///   for the flag to gather people with.
/// * Gathering, it picks the nearest it may take of those kinds to the
///   tower (`0x4f7dc0` with flags `0x4a`, none in the tower already); it
///   waits for the task (state 14), and the player waits
///   [`AFTER_GATHERING`]. With nobody, it gives the flag up and is done.
/// * Sending, with the tower no longer the tribe's, or under way, those
///   it gathered are let go; else they are kept to it, told to go in, and
///   let go, and anyone else inside is put out.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let tower = ThingId(task.made_with[0] as u16 as u32);
    let standing = tower.0 != 0 && world.things.get(tower).is_some();
    if !standing || task.flags & GIVEN_UP != 0 {
        tasks::let_go_task(world, tribe, index);
        tasks::end(task_mut(world, tribe, index));
        return;
    }
    let kinds = [task.i32_at(field::KIND), task.i32_at(field::OR_KIND)];
    match task.stage {
        stage::BEGIN => {
            let kinds = match task.made_with[1] as i32 {
                0 => [FIREWARRIOR, PREACHER],
                kind => [kind, kind],
            };
            let task = task_mut(world, tribe, index);
            task.set_i32(field::GATHERED, 0);
            task.stage = stage::WAITING;
            task.set_i32(field::KIND, kinds[0]);
            task.set_i32(field::OR_KIND, kinds[1]);
            for (id, model) in inside(world, tower) {
                if kinds.contains(&model) || model == SHAMAN {
                    task_mut(world, tribe, index).stage = stage::DONE;
                    return;
                }
                let Some(mut thing) = world.things.get(id).cloned() else {
                    continue;
                };
                huts::leave(world, &mut thing, tower);
                world.things.put_back(thing);
            }
            wait_to_gather(world, tribe, index);
        }
        stage::WAITING => wait_to_gather(world, tribe, index),
        stage::GATHERING => {
            let Some(at) = world
                .things
                .get(tower)
                .map(|thing| (thing.pos.z & 0xfe00) | ((thing.pos.x >> 8) & 0xfe))
            else {
                return;
            };
            let wanted =
                kinds.map(
                    |model| match pop_world::ThingClass::from_numbers(1, model as u8) {
                        Some(pop_world::ThingClass::Person(kind)) => Some(kind),
                        _ => None,
                    },
                );
            let picked = match wanted {
                [Some(a), Some(b)] => {
                    tasks::pick_one(world, tribe, Some([a, b]), Some(tower), at, 0x4a)
                }
                _ => None,
            };
            let Some(id) = picked else {
                tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
                task_mut(world, tribe, index).stage = stage::DONE;
                return;
            };
            if let Some(mut thing) = world.things.get(id).cloned() {
                // (Not one with bit `0x10` of `0x0e`: not ported.)
                people::enter(world, &mut thing, State::TO_TASK);
                world.things.put_back(thing);
            }
            let computer = &mut world.tribes[tribe.index()].computer;
            computer.tasks[index].stage = stage::GATHERED;
            computer.gathered_wait = AFTER_GATHERING;
        }
        stage::GATHERED => task_mut(world, tribe, index).stage = stage::SENDING,
        stage::SENDING => {
            let ours = world.things.get(tower).is_some_and(|thing| {
                thing.tribe == Some(tribe) && !thing.building.is_some_and(|record| record.under_way)
            });
            if !ours {
                tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
                tasks::let_go(world, tribe, None);
                task_mut(world, tribe, index).stage = stage::DONE;
                return;
            }
            for id in tasks::gathered(world, tribe) {
                if let Some(person) = world
                    .things
                    .get_mut(id)
                    .and_then(|thing| thing.person.as_mut())
                {
                    person.kept = true;
                }
            }
            tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
            tasks::send(world, tribe, &[Order::Enter(tower)], None);
            tasks::let_go(world, tribe, None);
            task_mut(world, tribe, index).stage = stage::SENT;
            put_out_others(world, tower, kinds);
        }
        stage::SENT => task_mut(world, tribe, index).stage = stage::DONE,
        stage::DONE => {
            tasks::let_go_task(world, tribe, index);
            tasks::end(task_mut(world, tribe, index));
        }
        _ => {}
    }
}

/// Waits for the flag to gather people with.
fn wait_to_gather(world: &mut World, tribe: Tribe, index: usize) {
    let computer = &mut world.tribes[tribe.index()].computer;
    if tasks::gather(computer, index) {
        computer.tasks[index].stage = stage::GATHERING;
    }
}
