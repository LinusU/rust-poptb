//! A task of kind `0x1a` (`0x4cf4c0`): a computer player sends people to
//! worship the stone head by a marker, as its script asks (command
//! `0x44`, `0x4e66e0`). It is made with how many to send and the marker,
//! and with the shares of each kind (as an attack has them, from
//! attributes `0x0b`, `0x0c`, `0x0d`, `0x10` and `0x11`, in hundredths,
//! and the shaman if `0x13`).
//!
//! It counts those of its tribe already worshipping there, and sends the
//! rest: picked kind by kind about the marker, the shortfall from anyone,
//! gathered, then given the order to worship (kind 27) and let go. With
//! fewer picked than were to go it begins again for the rest.

use pop_world::computer::Task;
use pop_world::{Order, PersonKind, SceneryKind, State, ThingClass, ThingId, Tribe, World};

use crate::{people, tasks};

/// The task's kind.
pub(crate) const KIND: u8 = 0x1a;

mod stage {
    pub const BEGIN: u16 = 0;
    pub const GATHERING: u16 = 2;
    pub const PICKING: u16 = 3;
    pub const GATHERED: u16 = 4;
    pub const SENDING: u16 = 5;
    pub const OVER: u16 = 6;
}

/// Where in its record the task keeps what it is at.
mod field {
    /// How many it has picked.
    pub const PICKED: usize = 0x00;
    /// The marker.
    pub const MARKER: usize = 0x04;
    /// How many of each kind to pick.
    pub const BRAVES: usize = 0x06;
    pub const WARRIORS: usize = 0x08;
    pub const FIREWARRIORS: usize = 0x0a;
    pub const PREACHERS: usize = 0x0c;
    pub const SPIES: usize = 0x0e;
    pub const SHAMAN: usize = 0x10;
    /// Which kind it picks next.
    pub const STEP: usize = 0x12;
}

/// Where the shares of each kind begin in the task's `more`: braves,
/// warriors, preachers, spies, firewarriors and the shaman.
const SHARES: usize = 2;

/// How long the player waits once it has its people.
const AFTER_GATHERING: u8 = 20;

fn task_mut(world: &mut World, tribe: Tribe, index: usize) -> &mut Task {
    &mut world.tribes[tribe.index()].computer.tasks[index]
}

/// Makes the task (`0x4e66e0`), if the player has one free.
pub(crate) fn make(world: &mut World, tribe: Tribe, count: i32, marker: i32) {
    let computer = &mut world.tribes[tribe.index()].computer;
    let Some(index) = crate::ideas::free_task(computer) else {
        return;
    };
    let shares = [0x0b, 0x0c, 0x0d, 0x10, 0x11, 0x13].map(|at| computer.attributes[at]);
    let task = &mut computer.tasks[index];
    tasks::begin(task, KIND, [count as u32, marker as u32, 0], stage::BEGIN);
    task.more[SHARES..SHARES + 6].copy_from_slice(&shares);
}

/// The stone head about a marker (`0x4f34a0`): the first in the cells
/// of the square three cells a side about the marker's half cell.
fn head(world: &World, marker: i16) -> Option<ThingId> {
    let at = tasks::marker(world, marker);
    let (x0, z0) = (
        (at as u8).wrapping_sub(2),
        ((at >> 8) as u8).wrapping_sub(2),
    );
    for dz in 0..3u8 {
        for dx in 0..3u8 {
            let x = x0.wrapping_add(dx * 2) >> 1;
            let z = z0.wrapping_add(dz * 2) >> 1;
            let found = world.things.in_cell(x as usize, z as usize).find(|&id| {
                world
                    .things
                    .get(id)
                    .is_some_and(|thing| thing.class == ThingClass::Scenery(SceneryKind::StoneHead))
            });
            if found.is_some() {
                return found;
            }
        }
    }
    None
}

/// Puts one into state 14 to wait for the task, unless past saving.
fn to_wait(world: &mut World, id: ThingId) {
    let Some(mut thing) = world.things.get(id).cloned() else {
        return;
    };
    if !thing
        .person
        .is_some_and(|person| people::past_saving(person.state))
    {
        people::enter(world, &mut thing, State::TO_TASK);
    }
    world.things.put_back(thing);
}

/// A step of the task. By the stage:
///
/// * 0: with no stone head about the marker, or its trigger not armed
///   (`0x4f3590`), it is over. Else the shares of the count, less those of
///   the tribe the trigger counts already (`0x4f3560`), taken off the
///   shaman, the braves, spies, preachers, firewarriors and warriors in
///   turn; with those enough, it is over. Then it gathers for 3.
/// * 2: it gathers for 3 (`0x4f5c80`).
/// * 3: one kind a turn, in turn, picked about the marker (`0x4f8490`,
///   not those in guard towers) and told to wait (state 14); the shaman,
///   if she is to go and not held. After the last, the shortfall of
///   any kind but the shaman. Nobody picked, it begins again; else 4.
/// * 4: on to 5.
/// * 5: those gathered are sent to worship the head, the flag given up,
///   and they are let go. With fewer picked than the count, it begins
///   again for the rest; else 6.
/// * 6: it lets go of whoever it has and ends.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = *task_mut(world, tribe, index);
    match task.stage {
        stage::BEGIN => begin(world, tribe, index),
        stage::GATHERING => gather_then(world, tribe, index, stage::PICKING),
        stage::PICKING => picking(world, tribe, index),
        stage::GATHERED => task_mut(world, tribe, index).stage = stage::SENDING,
        stage::SENDING => {
            if let Some(head) = head(world, task.i16_at(field::MARKER)) {
                tasks::send(world, tribe, &[Order::Worship(head)], None);
                tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
                tasks::let_go(world, tribe, None);
            }
            let task = task_mut(world, tribe, index);
            let left = (task.made_with[0] as i32).wrapping_sub(task.i32_at(field::PICKED));
            if left == 0 {
                task.stage = stage::OVER;
                return;
            }
            task.made_with[0] = left as u32;
            task.stage = stage::BEGIN;
            tasks::let_go_task(world, tribe, index);
        }
        stage::OVER => {
            tasks::let_go_task(world, tribe, index);
            tasks::end(task_mut(world, tribe, index));
        }
        _ => {}
    }
}

/// Takes the flag to gather with and goes on to a stage (`0x4f5c80`).
fn gather_then(world: &mut World, tribe: Tribe, index: usize, then: u16) {
    let computer = &mut world.tribes[tribe.index()].computer;
    if tasks::gather(computer, index) {
        computer.tasks[index].stage = then;
    }
}

fn begin(world: &mut World, tribe: Tribe, index: usize) {
    let task = task_mut(world, tribe, index);
    task.set_i32(field::PICKED, 0);
    task.set_u8(field::STEP, 0);
    let marker = task.made_with[1] as i16;
    task.set_i16(field::MARKER, marker);
    task.stage = stage::GATHERING;
    let trigger = head(world, marker).and_then(|head| {
        let trigger = crate::vaults::trigger_in_cell(world, head)?;
        world.things.get(trigger)?.trigger
    });
    let Some(trigger) = trigger.filter(|trigger| trigger.flags & pop_world::trigger::ARMED != 0)
    else {
        task_mut(world, tribe, index).stage = stage::OVER;
        return;
    };
    let mut there = trigger.counts[tribe.index()] as i32;
    let task = task_mut(world, tribe, index);
    let count = task.made_with[0] as i32;
    let share = |at: usize| (task.more[SHARES + at] as i32 * count / 100) as i16;
    let shares = [
        (field::BRAVES, share(0)),
        (field::WARRIORS, share(1)),
        (field::PREACHERS, share(2)),
        (field::SPIES, share(3)),
        (field::FIREWARRIORS, share(4)),
        (field::SHAMAN, (task.more[SHARES + 5] != 0) as i16),
    ];
    for (at, value) in shares {
        task.set_i16(at, value);
    }
    if count <= there {
        task.stage = stage::OVER;
        return;
    }
    task.made_with[0] = (count - there) as u32;
    for at in [
        field::SHAMAN,
        field::BRAVES,
        field::SPIES,
        field::PREACHERS,
        field::FIREWARRIORS,
        field::WARRIORS,
    ] {
        let value = task.i16_at(at);
        let off = (value as i32).min(there).max(0);
        task.set_i16(at, value - off as i16);
        there -= off;
    }
    gather_then(world, tribe, index, stage::PICKING);
}

/// Picks one kind a turn about the marker (stage 3).
fn picking(world: &mut World, tribe: Tribe, index: usize) {
    let marker = task_mut(world, tribe, index).i16_at(field::MARKER);
    let at = tasks::marker(world, marker);
    let mut count = 0;
    let mut kind = None;
    loop {
        let task = task_mut(world, tribe, index);
        let step = task.u8_at(field::STEP);
        if count != 0 || step >= 7 {
            break;
        }
        task.set_u8(field::STEP, step + 1);
        let task = *task;
        (kind, count) = match step + 1 {
            1 => (Some(PersonKind::Brave), task.i16_at(field::BRAVES)),
            2 => (Some(PersonKind::Warrior), task.i16_at(field::WARRIORS)),
            3 => (
                Some(PersonKind::Firewarrior),
                task.i16_at(field::FIREWARRIORS),
            ),
            4 => (Some(PersonKind::Preacher), task.i16_at(field::PREACHERS)),
            5 => (Some(PersonKind::Spy), task.i16_at(field::SPIES)),
            6 => {
                if task.i16_at(field::SHAMAN) != 0
                    && let Some(shaman) = crate::spells::shaman(world, tribe)
                    && world
                        .things
                        .get(shaman)
                        .and_then(|thing| thing.person)
                        .is_some_and(|person| person.held == 0)
                {
                    to_wait(world, shaman);
                    let task = task_mut(world, tribe, index);
                    task.set_i32(field::PICKED, task.i32_at(field::PICKED).wrapping_add(1));
                }
                (Some(PersonKind::Shaman), 0)
            }
            _ => (kind, 0),
        };
    }
    let pick = |world: &mut World, kind: Option<PersonKind>, count: i32, how: u32| {
        if count < 1 {
            return;
        }
        let picked = tasks::pick_of(world, tribe, kind, at, count.min(100) as u8, how, None);
        let task = task_mut(world, tribe, index);
        task.set_i32(
            field::PICKED,
            task.i32_at(field::PICKED).wrapping_add(picked.len() as i32),
        );
        for id in picked {
            to_wait(world, id);
        }
    };
    pick(world, kind, count as i32, tasks::picking::NOT_IN_TOWERS);
    let task = *task_mut(world, tribe, index);
    if task.u8_at(field::STEP) != 7 {
        return;
    }
    let short = (task.made_with[0] as i32).wrapping_sub(task.i32_at(field::PICKED));
    pick(world, None, short, 0);
    let computer = &mut world.tribes[tribe.index()].computer;
    let task = &mut computer.tasks[index];
    if task.i32_at(field::PICKED) == 0 {
        task.stage = stage::BEGIN;
        return;
    }
    task.stage = stage::GATHERED;
    computer.gathered_wait = AFTER_GATHERING;
}
