//! A task of kind 3 (`0x4c81a0`): someone of the player's with nothing to
//! do, its idea found (see `ideas`), is sent into a hut of its tribe's
//! that has room. Its record keeps the person's half cell (`0x00`) and
//! the hut (`0x06`); it was made with the person.

use pop_world::{BuildingKind, Order, State, Thing, ThingClass, ThingId, Tribe, World};

use crate::{people, tasks};

mod stage {
    pub const BEGIN: u16 = 0;
    pub const DONE: u16 = 3;
    pub const WAITING: u16 = 4;
    pub const GATHERING: u16 = 5;
    pub const GATHERED: u16 = 6;
    pub const SENDING: u16 = 7;
}

/// Where in its record the task keeps the person's half cell, and the
/// hut.
const AT: usize = 0x00;
const HUT: usize = 0x06;

/// How far off a hut may be, as [`apart`] has it, to be thought near.
const NEAR: i32 = 100;

/// How long the player waits once it has the person.
const AFTER_GATHERING: u8 = 20;

/// Bit 2 of a task's flags: it is to be given up.
const GIVEN_UP: u32 = 2;

/// How far apart two half cells are (`0x49c720`): the squares of their
/// distances in cells along x and z, the short way round, added.
pub(crate) fn apart(a: u16, b: u16) -> i32 {
    let along = |a: u8, b: u8| {
        let d = (a as i32 - b as i32).abs();
        let d = if d >= 0x81 { 0x100 - d } else { d };
        (d >> 1) * (d >> 1)
    };
    along(a as u8, b as u8) + along((a >> 8) as u8, (b >> 8) as u8)
}

/// The half cell a thing is in, x in the low byte.
fn half_cell(thing: &Thing) -> u16 {
    (thing.pos.z & 0xfe00) | ((thing.pos.x >> 8) & 0xfe)
}

/// How many people a hut or tower holds (`0x5a7248`), for those whose
/// people count as at home in it (flag `0x20` of its row at `0x5a7270`).
fn holds(kind: BuildingKind) -> Option<usize> {
    match kind {
        BuildingKind::SmallHut => Some(3),
        BuildingKind::MediumHut => Some(4),
        BuildingKind::LargeHut => Some(5),
        BuildingKind::GuardTower => Some(1),
        _ => None,
    }
}

/// Chooses a hut for the person (`0x4f8b30`): of the tribe's finished
/// huts with room, the one with room for just one more near enough, else
/// the nearest that is near enough, but a large hut; else the last of
/// them, going through the tribe's buildings oldest first (its list at
/// `0x885`). Says whether there was one.
fn choose(world: &World, tribe: Tribe, at: u16) -> Option<ThingId> {
    let mut nearest = None;
    let mut best = NEAR;
    let mut last = None;
    let mut last_but_one_room = None;
    let mut list = world.things.turn_order();
    list.reverse();
    for id in list {
        let Some(thing) = world.things.get(id) else {
            continue;
        };
        let (ThingClass::Building(kind), Some(record)) = (thing.class, thing.building) else {
            continue;
        };
        if thing.tribe != Some(tribe) || record.under_way || kind == BuildingKind::GuardTower {
            continue;
        }
        let Some(holds) = holds(kind) else {
            continue;
        };
        let inside = record.inside.iter().flatten().count();
        if inside >= holds {
            continue;
        }
        let far = apart(half_cell(thing), at);
        let large = kind == BuildingKind::LargeHut;
        if far <= best && !large {
            best = far;
            nearest = Some(id);
        }
        last = Some(id);
        if far <= NEAR && !large && holds - inside == 1 {
            last_but_one_room = Some(id);
        }
    }
    last_but_one_room.or(nearest).or(last)
}

fn task_mut(world: &mut World, tribe: Tribe, index: usize) -> &mut pop_world::computer::Task {
    &mut world.tribes[tribe.index()].computer.tasks[index]
}

/// The person the task was made with, if it is still there.
fn person(world: &World, tribe: Tribe, index: usize) -> Option<ThingId> {
    let id = world.tribes[tribe.index()].computer.tasks[index].made_with[0] as u16;
    let id = ThingId(id as u32);
    (id.0 != 0 && world.things.get(id).is_some()).then_some(id)
}

/// A step of the task.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    if task.flags & GIVEN_UP != 0 {
        tasks::let_go_task(world, tribe, index);
        tasks::end(task_mut(world, tribe, index));
        return;
    }
    match task.stage {
        stage::BEGIN => {
            let Some(id) = person(world, tribe, index) else {
                task_mut(world, tribe, index).stage = stage::DONE;
                return;
            };
            let thing = world.things.get(id).expect("just found");
            let at = half_cell(thing);
            let inside = thing.person.is_some_and(|person| person.inside);
            let (x, z) = thing.pos.cell();
            let under = world.land.taken_by(x as i32, z as i32);
            task_mut(world, tribe, index).set_i16(AT, at as i16);
            let Some(hut) = choose(world, tribe, at) else {
                task_mut(world, tribe, index).stage = stage::DONE;
                return;
            };
            let task = task_mut(world, tribe, index);
            task.set_i16(HUT, hut.0 as i16);
            // One already in that hut has nothing to do there.
            task.stage = if inside && under == Some(hut) {
                stage::DONE
            } else {
                stage::WAITING
            };
        }
        stage::DONE => {
            tasks::let_go_task(world, tribe, index);
            tasks::end(task_mut(world, tribe, index));
        }
        stage::WAITING => {
            let computer = &mut world.tribes[tribe.index()].computer;
            if tasks::gather(computer, index) {
                computer.tasks[index].stage = stage::GATHERING;
            }
        }
        stage::GATHERING => {
            let Some(id) = person(world, tribe, index) else {
                task_mut(world, tribe, index).stage = stage::DONE;
                return;
            };
            let mut thing = world.things.get(id).cloned().expect("just found");
            // (Nor one with bit 8 of `0x77`, set going into a building
            // under some orders; nor, for going into state 14, bit `0x10`
            // of `0x0e`: neither is ported.)
            let free = thing
                .person
                .is_some_and(|person| person.state.looks_up() && person.held == 0);
            if !free {
                task_mut(world, tribe, index).stage = stage::DONE;
                return;
            }
            people::enter(world, &mut thing, State::TO_TASK);
            world.things.put_back(thing);
            let computer = &mut world.tribes[tribe.index()].computer;
            computer.tasks[index].stage = stage::GATHERED;
            computer.gathered_wait = AFTER_GATHERING;
        }
        stage::GATHERED => task_mut(world, tribe, index).stage = stage::SENDING,
        stage::SENDING => {
            let hut = ThingId(task.i16_at(HUT) as u16 as u32);
            let standing = world.things.get(hut).is_some_and(|thing| {
                matches!(thing.class, ThingClass::Building(_))
                    && thing.tribe == Some(tribe)
                    && thing.building.is_some_and(|record| !record.under_way)
            });
            if standing {
                // Those it gathered are kept for it, and go in.
                for id in tasks::gathered(world, tribe) {
                    if let Some(person) = world
                        .things
                        .get_mut(id)
                        .and_then(|thing| thing.person.as_mut())
                    {
                        person.kept = true;
                    }
                }
                tasks::send(world, tribe, &[Order::Enter(hut)], None);
                tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
                tasks::let_go(world, tribe, None);
            } else {
                // The hut gone, those it gathered are let go
                // (`0x4f65e0`, which also has them rest where they
                // stand, not ported).
                tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
                tasks::let_go(world, tribe, None);
            }
            task_mut(world, tribe, index).stage = stage::DONE;
        }
        _ => {}
    }
}
