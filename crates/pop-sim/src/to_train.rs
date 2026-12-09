//! A task of kind 6 (`0x4c8490`): braves are sent into one of the
//! tribe's trainers (the temple, or the spies', warriors' or
//! firewarriors' trainer) to come out trained. It was made with the
//! building and how many to train, or 0 for as many as the player's
//! attributes say. Its record keeps how many it has gathered (`0x04`),
//! how many are still to go (`0x08`) and how long it has waited for them
//! to go in (`0x0c`).

use pop_world::{BuildingKind, Order, PersonKind, State, ThingClass, ThingId, Tribe, World};

use crate::tasks::{self, picking};
use crate::{census, huts, people};

mod stage {
    pub const BEGIN: u16 = 0;
    pub const COUNTING: u16 = 2;
    pub const WAITING: u16 = 3;
    pub const GATHERING: u16 = 4;
    pub const GATHERED: u16 = 5;
    pub const SENDING: u16 = 6;
    pub const GOING_IN: u16 = 7;
    pub const DONE: u16 = 8;
}

mod field {
    pub const GATHERED: usize = 0x04;
    pub const LEFT: usize = 0x08;
    pub const WAITED: usize = 0x0c;
}

/// Bit 2 of a task's flags: it is to be given up.
const GIVEN_UP: u32 = 2;

/// How many a task at stage 0 or 2 is reckoned to train.
const AT_FIRST: i32 = 5;

/// How many it picks at most at a time.
const AT_MOST: i32 = 100;

/// How long it waits for those it sent to go in, counted up by the tasks
/// under way.
const WAITS: i32 = 300;

/// How long the player waits once it has its people.
const AFTER_GATHERING: u8 = 20;

/// The attribute that says how many in a hundred of the tribe are to be
/// of the kind a trainer trains.
fn share(kind: BuildingKind) -> Option<(PersonKind, usize)> {
    match kind {
        BuildingKind::Temple => Some((PersonKind::Preacher, 6)),
        BuildingKind::SpyTrainer => Some((PersonKind::Spy, 5)),
        BuildingKind::WarriorTrainer => Some((PersonKind::Warrior, 7)),
        BuildingKind::FirewarriorTrainer => Some((PersonKind::Firewarrior, 8)),
        _ => None,
    }
}

/// The most it trains at a time, unless it was told how many.
const MOST: usize = 0x21;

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

/// How many the player's other tasks of this kind are to train at
/// buildings of a kind, and how many of its people are on their way
/// into one (`0x4f2ac0`).
pub(crate) fn being_trained(world: &World, tribe: Tribe, kind: BuildingKind, index: usize) -> i32 {
    let of_kind = |id: u32| {
        world
            .things
            .get(ThingId(id as u16 as u32))
            .is_some_and(|thing| thing.class == ThingClass::Building(kind))
    };
    let computer = &world.tribes[tribe.index()].computer;
    let tasks: i32 = computer
        .tasks
        .iter()
        .enumerate()
        .filter(|&(at, task)| {
            task.in_use() && task.kind == 6 && at != index && of_kind(task.made_with[0])
        })
        .map(|(_, task)| match task.stage {
            0 | 2 => AT_FIRST,
            3 | 4 => task.i32_at(field::LEFT),
            5 | 6 => task.i32_at(field::GATHERED),
            _ => 0,
        })
        .sum();
    let going = tasks::people_of(world, tribe)
        .into_iter()
        .filter_map(|id| world.things.get(id)?.person)
        .filter(|person| {
            matches!(person.state, State::UNDER_ORDERS | State(33))
                && !person.order_cancelled()
                && matches!(person.order(), Some(Order::Enter(to)) if of_kind(to.0))
        })
        .count() as i32;
    tasks + going
}

/// A step of the task.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let Some(id) = building(world, tribe, index).filter(|_| task.flags & GIVEN_UP == 0) else {
        tasks::let_go_task(world, tribe, index);
        tasks::end(task_mut(world, tribe, index));
        return;
    };
    let thing = world.things.get(id).expect("just found");
    let ThingClass::Building(kind) = thing.class else {
        return;
    };
    let ours = thing.tribe == Some(tribe);
    let finished = thing.building.is_some_and(|record| !record.under_way);
    let at = (thing.pos.z & 0xfe00) | ((thing.pos.x >> 8) & 0xfe);
    match task.stage {
        stage::BEGIN | stage::COUNTING => count(world, tribe, index, id, kind),
        stage::WAITING => {
            let computer = &mut world.tribes[tribe.index()].computer;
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
                tasks::let_go(world, tribe, None);
                let task = task_mut(world, tribe, index);
                task.stage = stage::GOING_IN;
                task.set_i32(field::WAITED, 0);
            } else {
                // (`0x4f65e0` also has them rest where they stand, not
                // ported.)
                tasks::let_go(world, tribe, None);
                task_mut(world, tribe, index).stage = stage::DONE;
            }
        }
        stage::GOING_IN => {
            let computer = &mut world.tribes[tribe.index()].computer;
            let under_way = computer.tasks.iter().filter(|task| task.in_use()).count() as i32;
            let task = &mut computer.tasks[index];
            let waited = task.i32_at(field::WAITED) + under_way;
            task.set_i32(field::WAITED, waited);
            if full(world, id) || waited > WAITS {
                task_mut(world, tribe, index).stage = stage::DONE;
            }
        }
        stage::DONE => {
            tasks::let_go_task(world, tribe, index);
            tasks::end(task_mut(world, tribe, index));
        }
        _ => {}
    }
}

/// How many the building holds (`0x5a7248`, as the game has it).
fn holds(world: &World, id: ThingId) -> usize {
    match world.things.get(id).map(|thing| thing.class) {
        Some(ThingClass::Building(kind)) => huts::room(kind),
        _ => 0,
    }
}

/// Whether the building has as many inside as it holds.
fn full(world: &World, id: ThingId) -> bool {
    world
        .things
        .get(id)
        .and_then(|thing| thing.building)
        .is_some_and(|record| record.inside.iter().flatten().count() == holds(world, id))
}

/// Works out how many to train, and has those inside who are not braves
/// come out (and the last brave of a full one).
fn count(world: &mut World, tribe: Tribe, index: usize, id: ThingId, kind: BuildingKind) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let mut left = task.made_with[1] as i32;
    if left == 0 {
        let (person, attribute) = share(kind).unwrap_or((PersonKind::Brave, 0));
        let state = &world.tribes[tribe.index()];
        let wanted =
            state.computer.attributes[attribute] as i32 * census::everyone(world, tribe) / 100;
        let most = state.computer.attributes[MOST] as i32;
        let have = state.people[person as usize] as i32;
        left = (wanted - have - being_trained(world, tribe, kind, index)).max(0);
        left = left.min(most);
    }
    let inside = world
        .things
        .get(id)
        .and_then(|thing| thing.building)
        .map(|record| record.inside)
        .unwrap_or_default();
    let mut last = None;
    for person in inside.into_iter().take(holds(world, id)) {
        last = person;
        let Some(person) = person else {
            continue;
        };
        let Some(mut thing) = world.things.get(person).cloned() else {
            continue;
        };
        if thing.class != ThingClass::Person(PersonKind::Brave) {
            huts::leave(world, &mut thing, id);
            world.things.put_back(thing);
        }
    }
    if full(world, id)
        && let Some(person) = last
        && let Some(mut thing) = world.things.get(person).cloned()
    {
        huts::leave(world, &mut thing, id);
        world.things.put_back(thing);
    }
    let task = task_mut(world, tribe, index);
    task.set_i32(field::LEFT, left);
    task.set_i32(field::GATHERED, 0);
    task.stage = if left != 0 {
        stage::WAITING
    } else {
        stage::DONE
    };
}

/// Picks braves about the building, not those inside it, to go into
/// state 14 for the task.
fn gather(world: &mut World, tribe: Tribe, index: usize, id: ThingId, at: u16) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let count = task.i32_at(field::LEFT).min(AT_MOST);
    let picked = if count >= 1 {
        let how = picking::GUARDING | picking::BUILDING;
        tasks::pick(
            world,
            tribe,
            PersonKind::Brave,
            at,
            count as u8,
            how,
            Some(id),
        )
    } else {
        Vec::new()
    };
    if picked.is_empty() {
        if task.i32_at(field::GATHERED) != 0 {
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
    let task = task_mut(world, tribe, index);
    let gathered = task.i32_at(field::GATHERED) + picked.len() as i32;
    task.set_i32(field::GATHERED, gathered);
    let left = task.i32_at(field::LEFT) - picked.len() as i32;
    task.set_i32(field::LEFT, left);
    if left <= 0 {
        let computer = &mut world.tribes[tribe.index()].computer;
        computer.tasks[index].stage = stage::GATHERED;
        computer.gathered_wait = AFTER_GATHERING;
    }
}
