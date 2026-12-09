//! A computer player's task of kind 4 (`0x4ccb40`): its ghosts at ease
//! are gathered and sent to one of tribe 0's buildings, or failing that
//! one of its people. Once one of them gets near, all those on their way
//! stay there at ease, and the task is over. Only script command `0x2f`
//! makes it, which no level uses.

use pop_world::{Order, State, ThingId, Tribe, World};

use crate::{ideas, tasks, to_war};

/// The kind of task.
pub(crate) const KIND: u8 = 4;

mod stage {
    pub const BEGIN: u16 = 0;
    pub const PLANNING: u16 = 2;
    pub const GATHERING: u16 = 3;
    pub const GATHERED: u16 = 4;
    pub const SENDING: u16 = 5;
    pub const GOING: u16 = 6;
    pub const DONE: u16 = 7;
}

mod field {
    /// How many it has gathered.
    pub const COUNT: usize = 0x00;
    /// The half cell they are sent to.
    pub const AT: usize = 0x04;
}

/// How near the place, squared in whole cells, one must get.
const NEAR: i32 = 0x121;

/// How many it gathers in a step at the most.
const A_STEP: usize = 3;

/// Makes the task, with a free one, if the player wants it: to gather
/// so many ghosts (script command `0x2f`, `0x4f44d0`).
pub(crate) fn make(world: &mut World, tribe: Tribe, count: i32) {
    let Some(slot) = ideas::free_task(&world.tribes[tribe.index()].computer) else {
        return;
    };
    if !ideas::wants(world, tribe, KIND) {
        return;
    }
    let task = &mut world.tribes[tribe.index()].computer.tasks[slot];
    tasks::begin(task, KIND, [count as u32, 0, 0], stage::BEGIN);
}

/// Whether one is a ghost of the tribe in a state.
fn ghost_in(world: &World, id: ThingId, state: impl Fn(State) -> bool) -> bool {
    world
        .things
        .get(id)
        .and_then(|thing| thing.person)
        .is_some_and(|person| person.ghost && state(person.state))
}

/// A step of the task. Given up, it is over. By the stage:
///
/// * 0: its count is 0, on to 2.
/// * 2: once it has the flag to gather with, 3.
/// * 3: up to three times, the first of its ghosts at ease waits for it
///   (state 14) and is counted, until it has as many as it was made
///   with. With nobody left it goes on if it has any, else gives up the
///   flag and is over. Going on, the player waits 20 and it is 4.
/// * 4: on to 5.
/// * 5: one of tribe 0's buildings by the seed, else one of its people:
///   those waiting walk to where it stands and are let go, the flag is
///   given up, and 6. With neither, it is over.
/// * 6: once one of its ghosts on its way (state 10) is near the place,
///   all of them let go of their orders and stay where that one is, at
///   ease, and it is over.
/// * 7: those it still has waiting are let go, and it ends.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let computer = &mut world.tribes[tribe.index()].computer;
    if computer.tasks[index].flags & 2 != 0 {
        computer.tasks[index].stage = stage::DONE;
    }
    match computer.tasks[index].stage {
        stage::BEGIN => {
            let task = &mut computer.tasks[index];
            task.stage = stage::PLANNING;
            task.set_i32(field::COUNT, 0);
            to_war::gather_then(world, tribe, index, stage::GATHERING);
        }
        stage::PLANNING => to_war::gather_then(world, tribe, index, stage::GATHERING),
        stage::GATHERING => {
            for _ in 0..A_STEP {
                gather(world, tribe, index);
            }
        }
        stage::GATHERED => computer.tasks[index].stage = stage::SENDING,
        stage::SENDING => send(world, tribe, index),
        stage::GOING => going(world, tribe, index),
        stage::DONE => {
            tasks::let_go_task(world, tribe, index);
            tasks::end(&mut world.tribes[tribe.index()].computer.tasks[index]);
        }
        _ => {}
    }
}

/// One more ghost at ease waits for the task, if it is still gathering.
fn gather(world: &mut World, tribe: Tribe, index: usize) {
    let computer = &mut world.tribes[tribe.index()].computer;
    let task = &computer.tasks[index];
    if task.stage != stage::GATHERING {
        return;
    }
    let count = task.i32_at(field::COUNT);
    if task.made_with[0] as i32 <= count {
        gathered(world, tribe, index);
        return;
    }
    let found = tasks::people_of(world, tribe)
        .into_iter()
        .find(|&id| ghost_in(world, id, |state| state.looks_up()));
    match found {
        Some(id) => {
            let task = &mut world.tribes[tribe.index()].computer.tasks[index];
            task.set_i32(field::COUNT, count + 1);
            to_war::to_wait(world, id);
        }
        None if count >= 1 => gathered(world, tribe, index),
        None => {
            let computer = &mut world.tribes[tribe.index()].computer;
            tasks::done_gathering(computer, index);
            computer.tasks[index].stage = stage::DONE;
        }
    }
}

/// Done gathering: the player waits, and the task goes on.
fn gathered(world: &mut World, tribe: Tribe, index: usize) {
    let computer = &mut world.tribes[tribe.index()].computer;
    computer.tasks[index].stage = stage::GATHERED;
    computer.gathered_wait = 20;
}

/// Sends those waiting to one of tribe 0's buildings or people.
fn send(world: &mut World, tribe: Tribe, index: usize) {
    let target =
        to_war::any_building(world, Tribe::Blue).or_else(|| to_war::anyone(world, Tribe::Blue));
    let Some(pos) = target
        .and_then(|id| world.things.get(id))
        .map(|thing| thing.pos)
    else {
        world.tribes[tribe.index()].computer.tasks[index].stage = stage::DONE;
        return;
    };
    let at = to_war::half_cell(pos) & 0xfefe;
    world.tribes[tribe.index()].computer.tasks[index].set_i16(field::AT, at as i16);
    tasks::send(world, tribe, &[Order::Walk(tasks::place(at))], None);
    let computer = &mut world.tribes[tribe.index()].computer;
    tasks::done_gathering(computer, index);
    tasks::let_go(world, tribe, None);
    world.tribes[tribe.index()].computer.tasks[index].stage = stage::GOING;
}

/// Once one of those on their way is near, all of them stay there.
fn going(world: &mut World, tribe: Tribe, index: usize) {
    let at = world.tribes[tribe.index()].computer.tasks[index].i16_at(field::AT) as u16;
    let people = tasks::people_of(world, tribe);
    let on_the_way =
        |world: &World, id: ThingId| ghost_in(world, id, |state| state == State::UNDER_ORDERS);
    let Some(near) = people.iter().copied().find(|&id| {
        on_the_way(world, id)
            && world.things.get(id).is_some_and(|thing| {
                to_war::apart_squared(at, to_war::half_cell(thing.pos) & 0xfefe) <= NEAR
            })
    }) else {
        return;
    };
    for id in people {
        if on_the_way(world, id) {
            to_war::let_go(world, id, Some(State::AT_EASE), near, false);
        }
    }
    world.tribes[tribe.index()].computer.tasks[index].stage = stage::DONE;
}
