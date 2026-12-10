//! A task of kind `0x19` (`0x4cf2e0`), which a computer player's script
//! makes (command `0x3a`): all its people are gathered and sent to a
//! marker.

use pop_world::{Order, State, Tribe, World};

use crate::{people, rings, tasks};

pub(crate) const KIND: u8 = 0x19;

mod stage {
    pub const BEGIN: u16 = 0;
    pub const WAITING: u16 = 2;
    pub const GATHERING: u16 = 3;
    pub const GATHERED: u16 = 4;
    pub const SENDING: u16 = 5;
    pub const DONE: u16 = 6;
}

/// How long the player waits once it has them.
const AFTER_GATHERING: u8 = 20;

/// How many cells about the marker are looked at for one to send them to.
const LOOKED_AT: u32 = 0x17;

/// Puts the tribe's first task not in use to send its people to a marker
/// (`0x4e6440`); with none free, nothing comes of it.
pub(crate) fn make(world: &mut World, tribe: Tribe, marker: i32) {
    let computer = &mut world.tribes[tribe.index()].computer;
    if let Some(task) = computer.tasks.iter_mut().find(|task| !task.in_use()) {
        tasks::begin(task, KIND, [marker as u32, 0, 0], stage::BEGIN);
    }
}

/// A step of the task. With the flag to gather people with, every one of
/// the tribe's people not past saving waits for the task (state 14);
/// twenty turns on they walk to the first cell about the marker that is
/// free to rest in, if there is one, and are let go.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let next = match task.stage {
        stage::BEGIN | stage::WAITING => {
            if tasks::gather(&mut world.tribes[tribe.index()].computer, index) {
                stage::GATHERING
            } else {
                stage::WAITING
            }
        }
        stage::GATHERING => {
            for id in tasks::people_of(world, tribe) {
                let Some(mut thing) = world.things.get(id).cloned() else {
                    continue;
                };
                if thing
                    .person
                    .is_some_and(|person| !people::past_saving(person.state))
                {
                    people::enter(world, &mut thing, State::TO_TASK);
                    world.things.put_back(thing);
                }
            }
            world.tribes[tribe.index()].computer.gathered_wait = AFTER_GATHERING;
            stage::GATHERED
        }
        stage::GATHERED => stage::SENDING,
        stage::SENDING => {
            if let Some(cell) = free_about(world, tasks::marker(world, task.made_with[0] as i16)) {
                tasks::send(world, tribe, &[Order::Walk(tasks::place(cell))], None);
            }
            tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
            tasks::let_go(world, tribe, None);
            stage::DONE
        }
        stage::DONE => {
            tasks::let_go_task(world, tribe, index);
            tasks::end(&mut world.tribes[tribe.index()].computer.tasks[index]);
            return;
        }
        _ => return,
    };
    world.tribes[tribe.index()].computer.tasks[index].stage = next;
}

fn free_about(world: &World, at: u16) -> Option<u16> {
    (0..LOOKED_AT)
        .map(|index| {
            let (dx, dz) = rings::square(index);
            let x = (at as u8).wrapping_add((dx * 2) as u8);
            let z = ((at >> 8) as u8).wrapping_add((dz * 2) as u8);
            (z as u16) << 8 | x as u16
        })
        .find(|&cell| crate::followers::free_to_rest(world, tasks::middle_of(cell)))
}
