//! A task of kind 11 (`0x4c8c50`): a preacher is sent to preach at a
//! place. It was made with the preacher and the place, as a half cell;
//! or, by watching the land, with neither, and it picks them. Its record
//! keeps whether those it sends are to fight there first (`0x00`).

use pop_world::{Order, PersonKind, State, ThingClass, ThingId, Tribe, World};

use crate::{ideas, people, tasks};

mod stage {
    pub const BEGIN: u16 = 0;
    pub const PLACING: u16 = 2;
    pub const PICKING: u16 = 3;
    pub const GATHERING: u16 = 4;
    pub const GATHERED: u16 = 5;
    pub const SENDING: u16 = 6;
    pub const DONE: u16 = 7;
}

mod field {
    pub const FIGHT_FIRST: usize = 0x00;
}

/// The kind of task.
const PREACH: u8 = 0xb;

/// Bit 2 of a task's flags: it is to be given up.
const GIVEN_UP: u32 = 2;

/// How long the player waits once it has its people.
const AFTER_GATHERING: u8 = 20;

/// Has a computer player send a preacher to preach at a marker (script
/// command `0x2e`, `0x4f4520`), unless one of its preachers preaches in
/// the marker's cell, or was told to preach at it, already. The
/// preacher is the nearest, as a task sends one (`0x4f7dc0`).
pub(crate) fn preach_at(world: &mut World, tribe: Tribe, marker: i16) {
    let at = tasks::marker(world, marker);
    if preaching_at(world, tribe, at) {
        return;
    }
    let Some(preacher) = pick(world, tribe, at, 0x47) else {
        return;
    };
    let Some(slot) = ideas::free_task(&world.tribes[tribe.index()].computer) else {
        return;
    };
    if !ideas::wants(world, tribe, PREACH) {
        return;
    }
    let task = &mut world.tribes[tribe.index()].computer.tasks[slot];
    tasks::begin(task, PREACH, [preacher.0, at as u32, 0], stage::GATHERING);
    task.set_i32(field::FIGHT_FIRST, 0);
}

/// Whether one of a tribe's preachers preaches in a half cell's cell, or
/// was told to preach at it (`0x4f5680`). That is asked as the original
/// does, of the order's x (as a whole number) against the half cell (as
/// two bytes), so it hardly ever is.
fn preaching_at(world: &World, tribe: Tribe, at: u16) -> bool {
    let (cx, cz) = ((at & 0xff) as usize >> 1, (at >> 8) as usize >> 1);
    let here = world.things.in_cell(cx, cz).any(|id| {
        world.things.get(id).is_some_and(|thing| {
            matches!(thing.class, ThingClass::Person(_))
                && thing.tribe == Some(tribe)
                && crate::preach::preaching(thing)
        })
    });
    here || tasks::people_of(world, tribe).into_iter().any(|id| {
        world.things.get(id).is_some_and(|thing| {
            thing.class == ThingClass::Person(PersonKind::Preacher)
                && crate::preach::preaching(thing)
                && thing
                    .person
                    .and_then(|person| person.order())
                    .is_some_and(|order| matches!(order, Order::Preach(place) if place.x == at))
        })
    })
}

/// Picks a preacher of the tribe's to send to a half cell (`0x4f7dc0`, as
/// this task asks): see [`tasks::pick_one`], with flags `0x47`, or `0x44`
/// as watching the land asks.
fn pick(world: &mut World, tribe: Tribe, at: u16, flags: u32) -> Option<ThingId> {
    tasks::pick_one(
        world,
        tribe,
        Some([PersonKind::Preacher; 2]),
        None,
        at,
        flags,
    )
}

/// A step of the task.
///
/// * Made by watching the land, it first picks a place (stage 2, see
///   [`crate::watch::place_about`]; tried again the next step if none will do), then a
///   preacher for it, who is not to fight there first; with none the
///   task is over.
/// * Otherwise with its preacher gone, or given up, it lets go of those
///   it has and is over.
/// * Gathering, once it has the flag, its preacher waits for it (state
///   14), and the player waits [`AFTER_GATHERING`].
/// * Then the preacher is told to preach at the place (to fight about it
///   first, if the task says so), and is let go.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let id = ThingId(task.made_with[0] as u16 as u32);
    let preacher = world.things.get(id).filter(|_| id.0 != 0).map(|it| it.id);
    if !matches!(task.stage, stage::PLACING | stage::PICKING)
        && (preacher.is_none() || task.flags & GIVEN_UP != 0)
    {
        over(world, tribe, index);
        return;
    }
    match task.stage {
        stage::PLACING => {
            world.tribes[tribe.index()].computer.tasks[index].made_with[0] = 1;
            if let Some(at) = crate::watch::place_about(world, tribe, 0x18) {
                let task = &mut world.tribes[tribe.index()].computer.tasks[index];
                task.made_with[1] = at as u32;
                task.stage = stage::PICKING;
            }
        }
        stage::PICKING => {
            let flags = if task.made_with[2] == 0 { 0x47 } else { 0x44 };
            let found = pick(world, tribe, task.made_with[1] as u16, flags);
            let task = &mut world.tribes[tribe.index()].computer.tasks[index];
            task.set_i32(field::FIGHT_FIRST, (task.made_with[0] == 0) as i32);
            match found {
                Some(preacher) => {
                    task.stage = stage::GATHERING;
                    task.made_with[0] = preacher.0;
                }
                None => task.stage = stage::DONE,
            }
        }
        stage::BEGIN | stage::GATHERING => {
            let computer = &mut world.tribes[tribe.index()].computer;
            if task.stage == stage::BEGIN {
                computer.tasks[index].set_i32(field::FIGHT_FIRST, 0);
                computer.tasks[index].stage = stage::GATHERING;
            }
            if !tasks::gather(computer, index) {
                return;
            }
            computer.tasks[index].stage = stage::GATHERED;
            computer.gathered_wait = AFTER_GATHERING;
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
        stage::GATHERED => {
            world.tribes[tribe.index()].computer.tasks[index].stage = stage::SENDING;
        }
        stage::SENDING => {
            let at = task.made_with[1] as u16;
            let preach = Order::Preach(tasks::place(at));
            if task.i32_at(field::FIGHT_FIRST) != 0 {
                let cell = (at as u8, (at >> 8) as u8);
                let attack = Order::Attack {
                    cell,
                    reach: (2, 2),
                };
                tasks::send(world, tribe, &[attack, preach], None);
            } else {
                tasks::send(world, tribe, &[preach], None);
            }
            tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
            tasks::let_go(world, tribe, None);
            world.tribes[tribe.index()].computer.tasks[index].stage = stage::DONE;
        }
        stage::DONE => over(world, tribe, index),
        // Any other stage does nothing.
        _ => {}
    }
}

fn over(world: &mut World, tribe: Tribe, index: usize) {
    tasks::let_go_task(world, tribe, index);
    tasks::end(&mut world.tribes[tribe.index()].computer.tasks[index]);
}
