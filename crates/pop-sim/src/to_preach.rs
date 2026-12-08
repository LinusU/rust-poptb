//! A task of kind 11 (`0x4c8c50`): a preacher is sent to preach at a
//! place. It was made with the preacher and the place, as a half cell. Its
//! record keeps whether those it sends are to fight there first (`0x00`).

use pop_world::{Order, PersonKind, State, ThingClass, ThingId, Tribe, World};

use crate::{ideas, people, tasks};

mod stage {
    pub const BEGIN: u16 = 0;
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
    let Some(preacher) = pick(world, tribe, at) else {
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
/// this task asks): of the least busy first, one at ease and not held,
/// guarding, preaching (not held, and near the middle of its tribe's
/// land), or kept; not a ghost, not in a vehicle, not in a
/// guard tower; the first within `0x12` half cells each way, the short
/// way round, or else the nearest by both added. The one picked is no
/// longer kept. (Nor one with bit 4 or `0x800` of `0x76`, nor one in a
/// full boat or balloon hut, `0x4f61f0`: not ported.)
fn pick(world: &mut World, tribe: Tribe, at: u16) -> Option<ThingId> {
    const NEAR_ENOUGH: i32 = 0x12;
    let list = tasks::people_of(world, tribe);
    let mut nearest = None;
    let mut best = 0x10000;
    'busy: for busy in 0..7 {
        for &id in &list {
            let Some(thing) = world.things.get(id) else {
                continue;
            };
            let Some(person) = thing.person else {
                continue;
            };
            let in_tower = person.inside
                && world
                    .land
                    .built((thing.pos.x >> 9) as i32, (thing.pos.z >> 9) as i32)
                    .and_then(|built| world.things.get(built.building))
                    .is_some_and(|it| {
                        it.class == ThingClass::Building(pop_world::BuildingKind::GuardTower)
                    });
            if person.busy != busy
                || thing.class != ThingClass::Person(PersonKind::Preacher)
                || person.ghost
                || thing.vehicle.is_some()
                || in_tower
            {
                continue;
            }
            let guarding = matches!(person.state, State::UNDER_ORDERS | State(33))
                && matches!(person.order(), Some(Order::Guard { .. }))
                && !person.order_cancelled();
            let may = (ideas::at_ease(thing) && person.held == 0)
                || guarding
                || (crate::preach::preaching(thing)
                    && person.held == 0
                    && near_the_middle(world, tribe, thing))
                || tasks::building(person)
                || person.kept;
            if !may {
                continue;
            }
            let apart = |a: u8, b: u8| {
                let d = (a as i32 - b as i32).abs();
                if d >= 0x81 { 0x100 - d } else { d }
            };
            let x = apart((thing.pos.x >> 8) as u8 & 0xfe, at as u8);
            let z = apart((thing.pos.z >> 8) as u8 & 0xfe, (at >> 8) as u8);
            if x <= NEAR_ENOUGH && z <= NEAR_ENOUGH {
                nearest = Some(id);
                break 'busy;
            }
            if x + z < best {
                best = x + z;
                nearest = Some(id);
            }
        }
    }
    let id = nearest?;
    if let Some(person) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.person.as_mut())
    {
        person.kept = false;
    }
    Some(id)
}

/// Whether one stands within the reach of its tribe's land from the
/// middle (`0x4f55d0`, `0x49c720`): in whole cells each way, the short
/// way round, squared and added.
fn near_the_middle(world: &World, tribe: Tribe, thing: &pop_world::Thing) -> bool {
    let computer = &world.tribes[tribe.index()].computer;
    let middle = crate::to_build::middle(computer);
    let at = ((thing.pos.x >> 8) as u16 & 0xfe) | ((thing.pos.z >> 8) as u16 & 0xfe) << 8;
    let apart = |a: u16, b: u16| {
        let d = (a as i32 - b as i32).abs();
        (if d >= 0x81 { 0x100 - d } else { d }) >> 1
    };
    let (x, z) = (apart(at & 0xff, middle & 0xff), apart(at >> 8, middle >> 8));
    let reach = computer.reach as i32;
    x * x + z * z <= reach * reach
}

/// A step of the task.
///
/// * With its preacher gone, or given up, it lets go of those it has and
///   is over.
/// * Gathering, once it has the flag, its preacher waits for it (state
///   14), and the player waits [`AFTER_GATHERING`].
/// * Then the preacher is told to preach at the place (to fight about it
///   first, if the task says so), and is let go.
/// * (Made by watching the land, it first picks a place about the middle
///   of its land, and a preacher: not ported.)
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let id = ThingId(task.made_with[0] as u16 as u32);
    let preacher = world.things.get(id).filter(|_| id.0 != 0).map(|it| it.id);
    if preacher.is_none() || task.flags & GIVEN_UP != 0 || !matches!(task.stage, 0 | 4..=7) {
        over(world, tribe, index);
        return;
    }
    match task.stage {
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
        _ => over(world, tribe, index),
    }
}

fn over(world: &mut World, tribe: Tribe, index: usize) {
    tasks::let_go_task(world, tribe, index);
    tasks::end(&mut world.tribes[tribe.index()].computer.tasks[index]);
}
