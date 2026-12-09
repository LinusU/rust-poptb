//! A task of kind 5 (`0x4c8070`): those of a computer player's people
//! who are to go back (flag `0x40000` of `0x10`, see `ideas`) are
//! gathered and sent to walk to the middle of the tribe's land.

use pop_world::{Order, State, Tribe, World};

use crate::{people, tasks, to_build};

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

fn task_mut(world: &mut World, tribe: Tribe, index: usize) -> &mut pop_world::computer::Task {
    &mut world.tribes[tribe.index()].computer.tasks[index]
}

/// A step of the task. It waits for the flag to gather people with
/// (`0x4f63a0`); with it, every one of the tribe's people to go back is
/// no longer to, and, unless past saving, waits for the task (state 14).
/// Twenty turns on those waiting walk to the middle of the land and are
/// let go, and the task ends.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    match task.stage {
        stage::BEGIN | stage::WAITING => {
            let computer = &mut world.tribes[tribe.index()].computer;
            computer.tasks[index].stage = stage::WAITING;
            if tasks::gather(computer, index) {
                computer.tasks[index].stage = stage::GATHERING;
            }
        }
        stage::GATHERING => {
            for id in tasks::people_of(world, tribe) {
                let Some(mut thing) = world.things.get(id).cloned() else {
                    continue;
                };
                let Some(person) = thing.person.as_mut() else {
                    continue;
                };
                if !person.go_back {
                    continue;
                }
                person.go_back = false;
                if !people::past_saving(person.state) {
                    people::enter(world, &mut thing, State::TO_TASK);
                }
                world.things.put_back(thing);
            }
            task_mut(world, tribe, index).stage = stage::GATHERED;
            world.tribes[tribe.index()].computer.gathered_wait = AFTER_GATHERING;
        }
        stage::GATHERED => task_mut(world, tribe, index).stage = stage::SENDING,
        stage::SENDING => {
            let middle = to_build::middle(&world.tribes[tribe.index()].computer);
            tasks::send(world, tribe, &[Order::Walk(tasks::place(middle))], None);
            tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
            tasks::let_go(world, tribe, None);
            task_mut(world, tribe, index).stage = stage::DONE;
        }
        stage::DONE => {
            tasks::let_go_task(world, tribe, index);
            tasks::end(task_mut(world, tribe, index));
        }
        _ => {}
    }
}
