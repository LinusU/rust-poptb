//! A task of kind `0xf` (`0x4c8fe0`), made by watching the land: one of
//! the tribe's warriors or firewarriors is sent to guard a place about the
//! middle of its land, while fewer than half of those it has are guarding
//! already. It keeps the one it sends (made with, first) and the place,
//! as a half cell (made with, second).

use pop_world::{Order, PersonKind, State, ThingClass, ThingId, Tribe, World};

use crate::{people, tasks};

mod stage {
    pub const PLACING: u16 = 2;
    pub const PICKING: u16 = 3;
    pub const WAITING: u16 = 4;
    pub const GATHERED: u16 = 5;
    pub const SENDING: u16 = 6;
    pub const DONE: u16 = 7;
}

/// Bit 2 of a task's flags: it is to be given up.
const GIVEN_UP: u32 = 2;

/// How long the player waits once it has the flag to gather with.
const AFTER_GATHERING: u8 = 20;

/// How far about the place the one sent guards, along each axis, in half
/// cells.
const GUARD_REACH: u8 = 6;

/// How the one sent is picked (`0x4f7dc0`): see [`tasks::pick_one`].
const PICKED_AS: u32 = 0x44;

/// The span of places about the middle of the land, when the land reaches
/// no further than attribute `0xe` says.
const SPAN: i32 = 0xc;

/// How many of the tribe's warriors and firewarriors are guarding, or
/// patrolling (`0x4f3ff0`, `0x4df1c0`): under orders, or in state 33,
/// with such an order, not cancelled.
fn guarding(world: &World, tribe: Tribe) -> i32 {
    tasks::people_of(world, tribe)
        .into_iter()
        .filter_map(|id| world.things.get(id))
        .filter(|thing| {
            matches!(
                thing.class,
                ThingClass::Person(PersonKind::Warrior | PersonKind::Firewarrior)
            ) && thing.person.is_some_and(|person| {
                matches!(person.state, State::UNDER_ORDERS | State(33))
                    && matches!(person.order(), Some(Order::Guard { .. } | Order::Patrol(_)))
                    && !person.order_cancelled()
            })
        })
        .count() as i32
}

/// The task's step.
///
/// * 2: a place about the middle of the land
///   ([`crate::watch::place_about`]), and stage 4; with none, tried again
///   the next step.
/// * 4: once it has the flag to gather with, stage 3 and the player waits
///   [`AFTER_GATHERING`].
/// * 3: with half its warriors and firewarriors (`0xa2d`, `0xa33`) no
///   more than those guarding already, or none to pick, stage 7; else the
///   one picked goes into state 14 (unless past saving), and stage 5.
/// * 5, 6: with the one sent gone, or given up, it is over; 5 goes on to
///   6, which tells the one sent to guard about the place, lets go and
///   goes on to 7, which is over.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    if task.stage >= stage::GATHERED {
        let id = ThingId(task.made_with[0] as u16 as u32);
        let sent = world.things.get(id).filter(|_| id.0 != 0).is_some();
        if !sent || task.flags & GIVEN_UP != 0 {
            over(world, tribe, index);
            return;
        }
    }
    match task.stage {
        stage::PLACING => {
            if let Some(at) = crate::watch::place_about(world, tribe, SPAN) {
                let task = task_mut(world, tribe, index);
                task.made_with[1] = at as u32;
                task.stage = stage::WAITING;
            }
        }
        stage::PICKING => {
            let state = &world.tribes[tribe.index()];
            let half = (state.people[PersonKind::Firewarrior as usize] as i32
                + state.people[PersonKind::Warrior as usize] as i32)
                >> 1;
            let already = if half != 0 { guarding(world, tribe) } else { 0 };
            if half <= already {
                task_mut(world, tribe, index).stage = stage::DONE;
                return;
            }
            let found = tasks::pick_one(
                world,
                tribe,
                Some([PersonKind::Firewarrior, PersonKind::Warrior]),
                None,
                task.made_with[1] as u16,
                PICKED_AS,
            );
            let Some(found) = found else {
                task_mut(world, tribe, index).stage = stage::DONE;
                return;
            };
            let task = task_mut(world, tribe, index);
            task.stage = stage::GATHERED;
            task.made_with[0] = found.0;
            if let Some(mut thing) = world.things.get(found).cloned() {
                if !thing
                    .person
                    .is_some_and(|person| people::past_saving(person.state))
                {
                    people::enter(world, &mut thing, State::TO_TASK);
                }
                world.things.put_back(thing);
            }
        }
        stage::WAITING => {
            let computer = &mut world.tribes[tribe.index()].computer;
            if tasks::gather(computer, index) {
                computer.tasks[index].stage = stage::PICKING;
                computer.gathered_wait = AFTER_GATHERING;
            }
        }
        stage::GATHERED => task_mut(world, tribe, index).stage = stage::SENDING,
        stage::SENDING => {
            let at = task.made_with[1] as u16;
            let guard = Order::Guard {
                cell: (at as u8, (at >> 8) as u8),
                reach: (GUARD_REACH, GUARD_REACH),
                post: None,
            };
            tasks::send(world, tribe, &[guard], None);
            tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
            tasks::let_go(world, tribe, None);
            task_mut(world, tribe, index).stage = stage::DONE;
        }
        stage::DONE => over(world, tribe, index),
        // Any other stage does nothing.
        _ => {}
    }
}

fn task_mut(world: &mut World, tribe: Tribe, index: usize) -> &mut pop_world::computer::Task {
    &mut world.tribes[tribe.index()].computer.tasks[index]
}

fn over(world: &mut World, tribe: Tribe, index: usize) {
    tasks::let_go_task(world, tribe, index);
    tasks::end(&mut world.tribes[tribe.index()].computer.tasks[index]);
}
