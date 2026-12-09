//! A task of kind `0x10` (`0x4c9920`): braves are sent into one of the
//! tribe's boat or balloon huts, as many as it has room for, to come out
//! with a boat or a balloon. It was made with the building. Its record
//! keeps how many it has gathered (`0x00`).

use pop_world::{Order, PersonKind, State, ThingClass, ThingId, Tribe, World};

use crate::tasks;
use crate::{huts, people};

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
}

/// Bit 2 of a task's flags: it is to be given up.
const GIVEN_UP: u32 = 2;

/// How many it picks at most at a time.
const AT_MOST: i32 = 100;

/// How long the player waits after a task has gathered its people.
const AFTER_GATHERING: u8 = 20;

fn task_mut(world: &mut World, tribe: Tribe, index: usize) -> &mut pop_world::computer::Task {
    &mut world.tribes[tribe.index()].computer.tasks[index]
}

/// The building the task was made with, if it is still there.
fn building(world: &World, tribe: Tribe, index: usize) -> Option<ThingId> {
    let id = world.tribes[tribe.index()].computer.tasks[index].made_with[0] as u16;
    let id = ThingId(id as u32);
    let thing = world.things.get(id).filter(|_| id.0 != 0)?;
    matches!(thing.class, ThingClass::Building(_)).then_some(id)
}

/// How many more the building has room for.
fn room_left(world: &World, id: ThingId) -> i32 {
    let Some(thing) = world.things.get(id) else {
        return 0;
    };
    let ThingClass::Building(kind) = thing.class else {
        return 0;
    };
    let inside = thing
        .building
        .map_or(0, |record| record.inside.iter().flatten().count());
    huts::room(kind) as i32 - inside as i32
}

/// The task's step.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let Some(id) = building(world, tribe, index).filter(|_| task.flags & GIVEN_UP == 0) else {
        tasks::let_go_task(world, tribe, index);
        tasks::end(task_mut(world, tribe, index));
        return;
    };
    let thing = world.things.get(id).expect("just found");
    let ours = thing.tribe == Some(tribe);
    let finished = thing.building.is_some_and(|record| !record.under_way);
    let at = (thing.pos.z & 0xfe00) | ((thing.pos.x >> 8) & 0xfe);
    match task.stage {
        stage::BEGIN | stage::WAITING => {
            let computer = &mut world.tribes[tribe.index()].computer;
            let task = &mut computer.tasks[index];
            if task.stage == stage::BEGIN {
                task.set_i32(field::GATHERED, 0);
                task.stage = stage::WAITING;
            }
            if tasks::gather(computer, index) {
                computer.tasks[index].stage = stage::GATHERING;
            }
        }
        stage::GATHERING => gather(world, tribe, index, id, at),
        stage::GATHERED => task_mut(world, tribe, index).stage = stage::SENDING,
        stage::SENDING => {
            tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
            if ours && finished {
                tasks::send(world, tribe, &[Order::Enter(id)], None);
            }
            // (`0x4f65e0` also has them rest where they stand, not
            // ported.)
            tasks::let_go(world, tribe, None);
            task_mut(world, tribe, index).stage = stage::DONE;
        }
        stage::SENT => task_mut(world, tribe, index).stage = stage::DONE,
        stage::DONE => {
            tasks::let_go_task(world, tribe, index);
            tasks::end(task_mut(world, tribe, index));
        }
        _ => {}
    }
}

/// Picks braves about the building, not those inside it, as many as it
/// has room for, to go into state 14 for the task.
fn gather(world: &mut World, tribe: Tribe, index: usize, id: ThingId, at: u16) {
    let gathered = world.tribes[tribe.index()].computer.tasks[index].i32_at(field::GATHERED);
    let count = (room_left(world, id) - gathered).min(AT_MOST);
    let picked = if count >= 1 {
        tasks::pick(
            world,
            tribe,
            PersonKind::Brave,
            at,
            count as u8,
            0,
            Some(id),
        )
    } else {
        Vec::new()
    };
    if picked.is_empty() {
        if gathered != 0 {
            let computer = &mut world.tribes[tribe.index()].computer;
            computer.tasks[index].stage = stage::GATHERED;
            computer.gathered_wait = AFTER_GATHERING;
        } else {
            tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
            tasks::let_go(world, tribe, None);
            task_mut(world, tribe, index).stage = stage::DONE;
        }
        return;
    }
    for &person in &picked {
        let Some(mut thing) = world.things.get(person).cloned() else {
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
    let gathered = gathered + picked.len() as i32;
    task_mut(world, tribe, index).set_i32(field::GATHERED, gathered);
    if room_left(world, id) <= gathered {
        let computer = &mut world.tribes[tribe.index()].computer;
        computer.tasks[index].stage = stage::GATHERED;
        computer.gathered_wait = AFTER_GATHERING;
    }
}
