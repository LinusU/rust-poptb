//! A task of kind `0x1c` (`0x4d04c0`), which a computer player's script
//! makes (command `0x4a`): some of its people are gathered and told to
//! follow its shaman.

use pop_world::{Order, PersonKind, State, ThingId, Tribe, World, WorldPos};

use crate::{people, tasks, to_build};

pub(crate) const KIND: u8 = 0x1c;

mod stage {
    pub const BEGIN: u16 = 0;
    pub const WAITING: u16 = 2;
    pub const GATHERING: u16 = 3;
    pub const GATHERED: u16 = 4;
    pub const SENDING: u16 = 5;
    pub const DONE: u16 = 6;
}

mod field {
    /// How many it has gathered.
    pub const GATHERED: usize = 0x00;
    /// How many of each kind of [`super::KINDS`] it wants, in turn.
    pub const WANTED: usize = 0x04;
    /// How many kinds it has gone through.
    pub const TRIED: usize = 0x0e;
}

/// Where in the task's record each kind's share is kept.
const SHARES: usize = 2;

/// The kinds it gathers, in the order it goes through them, each with the
/// attribute that gives its share of those wanted, in a hundred.
const KINDS: [(PersonKind, usize); 5] = [
    (PersonKind::Brave, 0x0b),
    (PersonKind::Warrior, 0x0c),
    (PersonKind::Firewarrior, 0x11),
    (PersonKind::Preacher, 0x0d),
    (PersonKind::Spy, 0x10),
];

/// The order in which those following already count against the kinds.
const ALREADY: [usize; 5] = [0, 4, 3, 2, 1];

/// How long the player waits once it has them.
const AFTER_GATHERING: u8 = 20;

/// Has some of a tribe's people follow its shaman, `count` of them with
/// those following already (`0x4e68e0`): unless it is at it already, has
/// no task free or no shaman.
pub(crate) fn make(world: &mut World, tribe: Tribe, count: i32) {
    if crate::spells::shaman(world, tribe).is_none() {
        return;
    }
    let computer = &mut world.tribes[tribe.index()].computer;
    if computer
        .tasks
        .iter()
        .any(|task| task.in_use() && task.kind == KIND)
    {
        return;
    }
    if let Some(task) = computer.tasks.iter_mut().find(|task| !task.in_use()) {
        tasks::begin(task, KIND, [count as u32, 0, 0], stage::BEGIN);
        // The shares are as they were when it was made.
        for (kind, (_, attribute)) in KINDS.into_iter().enumerate() {
            task.more[SHARES + kind] = computer.attributes[attribute];
        }
    }
}

/// Those of a tribe's people following its shaman (`0x4f3350`): under
/// orders, or stuck, with the order to follow her.
fn following(world: &World, tribe: Tribe) -> Vec<ThingId> {
    tasks::people_of(world, tribe)
        .into_iter()
        .filter(|&id| {
            world
                .things
                .get(id)
                .and_then(|thing| thing.person)
                .is_some_and(|person| {
                    matches!(person.state, State::UNDER_ORDERS | State(33))
                        && matches!(person.order(), Some(Order::Escort(_)))
                        && !person.order_cancelled()
                })
        })
        .collect()
}

/// Sends those following the shaman back to the middle of the tribe's
/// land (command `0x4b`, `0x4f3280`).
pub(crate) fn recall(world: &mut World, tribe: Tribe) {
    let middle = to_build::middle(&world.tribes[tribe.index()].computer);
    // The corner of its cell, not the middle as other walks have it.
    let corner = WorldPos::new((middle & 0xfe) << 8, middle & 0xfe00);
    for id in following(world, tribe) {
        // Their orders are swapped for it, and they turn to it when
        // their turns come (`0x43b2a0`).
        let Some(had) = world.things.get(id).cloned() else {
            continue;
        };
        crate::escort::dropped(world, &had);
        let Some(thing) = world.things.get_mut(id) else {
            continue;
        };
        crate::groups::leave(thing, &world.rules, &mut world.random);
        if let Some(person) = thing.person.as_mut() {
            person.give(Order::Walk(corner));
            person.new_order = true;
        }
    }
}

/// A step of the task. The wanted count, less those following already,
/// is shared between the kinds. With the flag to gather people with, a
/// kind a step, the nearest of each to the middle of the land wait for
/// the task (state 14), and then any others still wanted; twenty turns
/// on they are told to follow the shaman, and are let go.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    match task.stage {
        stage::BEGIN => share_out(world, tribe, index),
        stage::WAITING => wait_to_gather(world, tribe, index),
        stage::GATHERING => gather(world, tribe, index),
        stage::GATHERED => {
            world.tribes[tribe.index()].computer.tasks[index].stage = stage::SENDING;
        }
        stage::SENDING => {
            if let Some(shaman) = crate::spells::shaman(world, tribe) {
                tasks::send(world, tribe, &[Order::Escort(shaman)], None);
                tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
                tasks::let_go(world, tribe, None);
            }
            world.tribes[tribe.index()].computer.tasks[index].stage = stage::DONE;
        }
        stage::DONE => {
            tasks::let_go_task(world, tribe, index);
            tasks::end(&mut world.tribes[tribe.index()].computer.tasks[index]);
        }
        _ => {}
    }
}

fn share_out(world: &mut World, tribe: Tribe, index: usize) {
    let mut already = following(world, tribe).len() as i32;
    let computer = &mut world.tribes[tribe.index()].computer;
    let task = &mut computer.tasks[index];
    let shares: [i32; KINDS.len()] = std::array::from_fn(|kind| task.more[SHARES + kind] as i32);
    task.set_i32(field::GATHERED, 0);
    task.set_u8(field::TRIED, 0);
    task.stage = stage::WAITING;
    let count = task.made_with[0] as i32;
    let mut wanted = shares.map(|share| (share * count / 100) as i16);
    if count <= already {
        task.stage = stage::DONE;
        return;
    }
    task.made_with[0] = (count - already) as u32;
    for kind in ALREADY {
        while already > 0 && wanted[kind] > 0 {
            already -= 1;
            wanted[kind] -= 1;
        }
    }
    for (kind, wanted) in wanted.into_iter().enumerate() {
        task.set_i16(field::WANTED + 2 * kind, wanted);
    }
    wait_to_gather(world, tribe, index);
}

fn wait_to_gather(world: &mut World, tribe: Tribe, index: usize) {
    let computer = &mut world.tribes[tribe.index()].computer;
    if tasks::gather(computer, index) {
        computer.tasks[index].stage = stage::GATHERING;
    }
}

/// Picks up to `count` near the middle of the land, of a kind or any but
/// the shaman, and has them wait for the task.
fn take(world: &mut World, tribe: Tribe, index: usize, kind: Option<PersonKind>, count: i32) {
    let middle = to_build::middle(&world.tribes[tribe.index()].computer);
    let count = count.clamp(0, u8::MAX as i32) as u8;
    let picked = tasks::pick_of(world, tribe, kind, middle, count, 0, None);
    let task = &mut world.tribes[tribe.index()].computer.tasks[index];
    let gathered = task.i32_at(field::GATHERED) + picked.len() as i32;
    task.set_i32(field::GATHERED, gathered);
    for id in picked {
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
}

fn gather(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let mut tried = task.u8_at(field::TRIED) as usize;
    let mut next = None;
    while next.is_none() && tried < 6 {
        tried += 1;
        if let Some(&(kind, _)) = KINDS.get(tried - 1) {
            let count = task.i16_at(field::WANTED + 2 * (tried - 1));
            next = (count != 0).then_some((kind, count as i32));
        }
    }
    world.tribes[tribe.index()].computer.tasks[index].set_u8(field::TRIED, tried as u8);
    if let Some((kind, count)) = next {
        take(world, tribe, index, Some(kind), count);
    }
    if tried != 6 {
        return;
    }
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let short = task.made_with[0] as i32 - task.i32_at(field::GATHERED);
    if short >= 1 {
        take(world, tribe, index, None, short);
    }
    let computer = &mut world.tribes[tribe.index()].computer;
    if computer.tasks[index].i32_at(field::GATHERED) == 0 {
        computer.tasks[index].stage = stage::DONE;
        return;
    }
    computer.tasks[index].stage = stage::GATHERED;
    computer.gathered_wait = AFTER_GATHERING;
}
