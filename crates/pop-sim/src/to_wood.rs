//! A task of kind 1 (`0x4c7a60`): a computer player brings wood to a
//! building it has under way that has waited long for it. Its task of
//! kind 0 makes it with the half cell of the building, where in the
//! square rings round that to begin looking (`0x30`) and where to stop
//! (`0x3fff`).
//!
//! Looking a few cells a turn, it either finds wood (a tree or a pile)
//! and gathers two braves who can get to it, to fetch it and lay it down
//! at the building's yard; or one of its people at ease who already
//! carries wood, who is sent straight there.

use pop_world::computer::Task;
use pop_world::thing::scenery;
use pop_world::{Order, PersonKind, State, ThingClass, ThingId, Tribe, World};

use crate::{busy, fetch, ideas, people, tasks};

mod stage {
    pub const BEGIN: u16 = 0;
    pub const LOOKING: u16 = 2;
    pub const DONE: u16 = 3;
    pub const WAITING: u16 = 4;
    pub const CARRIER: u16 = 5;
    pub const GATHERED: u16 = 6;
    pub const FETCHERS: u16 = 7;
    pub const SEND_FETCHERS: u16 = 8;
    pub const SEND_CARRIER: u16 = 9;
}

/// Where in its record the task keeps what it is at.
mod field {
    /// The half cell it looks about, and then the one where wood is.
    pub const AT: usize = 0x00;
    /// The next cell of the rings to look at.
    pub const NEXT: usize = 0x02;
    /// The last cell of the rings to look at.
    pub const LAST: usize = 0x04;
    /// The one who carries wood.
    pub const CARRIER: usize = 0x06;
    /// How many cells it looks at a turn.
    pub const A_TURN: usize = 0x0a;
    /// How many it has gathered to fetch wood.
    pub const GATHERED: usize = 0x0b;
    /// Set, the wood goes to the middle of the tribe's land rather than
    /// to the building.
    pub const TO_MIDDLE: usize = 0x0c;
}

/// Bit 2 of a task's flags: it is to be given up.
const GIVEN_UP: u32 = 2;

/// How many cells it looks at a turn.
const A_TURN: u8 = 40;

/// How many it gathers to fetch wood, and how many it tries a turn.
const FETCHERS: u8 = 2;
const TRIES_A_TURN: usize = 2;

/// How long the player waits once it has its people.
const AFTER_GATHERING: u8 = 20;

/// A shape is helped from among its workers only with at least so many.
const ENOUGH_WORKERS: u8 = 3;

/// Within so many half cells each way, one is picked at once.
const NEAR_ENOUGH: i32 = 0x12;

/// What looking comes to (`0x4f89d0`).
enum Look {
    NotYet,
    /// Looked at all it was to.
    Done,
    /// Wood to fetch, at the half cell now kept.
    Wood,
    /// One who carries wood, now kept.
    Carrier,
}

fn task_mut(world: &mut World, tribe: Tribe, index: usize) -> &mut Task {
    &mut world.tribes[tribe.index()].computer.tasks[index]
}

/// A step of the task.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    if task.flags & GIVEN_UP != 0 {
        tasks::let_go_task(world, tribe, index);
        tasks::end(task_mut(world, tribe, index));
        return;
    }
    let mut stage = task.stage;
    if stage == stage::BEGIN {
        let task = task_mut(world, tribe, index);
        task.stage = stage::LOOKING;
        task.set_i16(field::AT, task.made_with[0] as i16);
        task.set_i16(field::NEXT, task.made_with[1] as i16);
        task.set_i16(field::LAST, task.made_with[2] as i16);
        task.set_u8(field::A_TURN, A_TURN);
        stage = stage::LOOKING;
    }
    match stage {
        stage::LOOKING => match look(world, tribe, index) {
            Look::Done => task_mut(world, tribe, index).stage = stage::DONE,
            Look::Wood => {
                let task = task_mut(world, tribe, index);
                task.set_u8(field::GATHERED, 0);
                task.stage = stage::WAITING;
                task.then = stage::FETCHERS;
            }
            Look::Carrier => {
                let task = task_mut(world, tribe, index);
                task.stage = stage::WAITING;
                task.then = stage::CARRIER;
            }
            Look::NotYet => {}
        },
        stage::DONE => {
            tasks::let_go_task(world, tribe, index);
            tasks::end(task_mut(world, tribe, index));
        }
        stage::WAITING => {
            let computer = &mut world.tribes[tribe.index()].computer;
            if tasks::gather(computer, index) {
                let task = &mut computer.tasks[index];
                task.stage = task.then;
            }
        }
        stage::CARRIER => {
            let carrier = ThingId(task.i16_at(field::CARRIER) as u16 as u32);
            let Some(mut thing) = world.things.get(carrier).cloned() else {
                task_mut(world, tribe, index).stage = stage::DONE;
                return;
            };
            let task = task_mut(world, tribe, index);
            task.stage = stage::GATHERED;
            task.then = stage::SEND_CARRIER;
            world.tribes[tribe.index()].computer.gathered_wait = AFTER_GATHERING;
            to_task(world, &mut thing);
            world.things.put_back(thing);
        }
        stage::GATHERED => {
            let task = task_mut(world, tribe, index);
            task.stage = task.then;
        }
        stage::FETCHERS => fetchers(world, tribe, index),
        stage::SEND_FETCHERS | stage::SEND_CARRIER => {
            let at = task.i16_at(field::AT) as u16;
            let mut orders = Vec::new();
            if stage == stage::SEND_FETCHERS {
                orders.push(Order::Fetch(tasks::place(at), None));
            }
            let to = to(world, tribe, index);
            orders.push(Order::Walk(tasks::place(to)));
            orders.push(Order::LayWood(tasks::place(to)));
            let computer = &mut world.tribes[tribe.index()].computer;
            tasks::done_gathering(computer, index);
            tasks::send(world, tribe, &orders, None);
            task_mut(world, tribe, index).stage = stage::DONE;
        }
        _ => {}
    }
}

/// Puts one into state 14, unless it is past saving.
fn to_task(world: &mut World, thing: &mut pop_world::Thing) {
    if !thing
        .person
        .is_some_and(|person| people::past_saving(person.state))
    {
        people::enter(world, thing, State::TO_TASK);
    }
}

/// Where the wood goes: the half cell of the yard of the building or
/// shape on the cell it was made for (or on the middle of the tribe's
/// land), which the task keeps as what it was made with.
fn to(world: &mut World, tribe: Tribe, index: usize) -> u16 {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let mut at = task.made_with[0];
    if task.u8_at(field::TO_MIDDLE) != 0 {
        at = crate::to_build::middle(&world.tribes[tribe.index()].computer) as u32;
    }
    if let Some(yard) =
        crate::to_build::on(world, at as u16).and_then(|id| fetch::point_of(world, id))
    {
        at = (((yard.z & 0xfe00) | ((yard.x >> 8) & 0xfe)) as u32) & 0xfefe;
    }
    task_mut(world, tribe, index).made_with[0] = at;
    at as u16
}

/// Looks at the next cells of the rings round the half cell for wood or
/// for one at ease of the tribe's who carries some (`0x4f89d0`), in
/// cells that are land all over.
fn look(world: &mut World, tribe: Tribe, index: usize) -> Look {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let (next, last) = (
        task.i16_at(field::NEXT) as u16,
        task.i16_at(field::LAST) as u16,
    );
    if last < next {
        return Look::Done;
    }
    let about = task.i16_at(field::AT) as u16;
    for _ in 0..task.u8_at(field::A_TURN) {
        let task = task_mut(world, tribe, index);
        let next = task.i16_at(field::NEXT) as u16;
        task.set_i16(field::NEXT, next.wrapping_add(1) as i16);
        let (dx, dz) = crate::rings::square(next as u32);
        let x = (about as u8).wrapping_add((dx * 2) as u8);
        let z = ((about >> 8) as u8).wrapping_add((dz * 2) as u8);
        let cell = (z as u16) << 8 | x as u16;
        let (cx, cz) = ((x >> 1) as i32, (z >> 1) as i32);
        if !world.land.is_all_land(cx, cz) {
            continue;
        }
        let found = world
            .things
            .in_cell(cx as usize, cz as usize)
            .find_map(|id| {
                let thing = world.things.get(id)?;
                match thing.class {
                    ThingClass::Scenery(kind)
                        if world.rules.scenery_flags(kind) & scenery::LYING_WOOD != 0
                            && crate::followers::free_to_rest(world, thing.pos) =>
                    {
                        Some((Look::Wood, None))
                    }
                    ThingClass::Person(_)
                        if thing.tribe == Some(tribe)
                            && thing.person.is_some_and(|person| person.wood != 0)
                            && ideas::at_ease(thing) =>
                    {
                        Some((Look::Carrier, Some(id)))
                    }
                    _ => None,
                }
            });
        if let Some((look, carrier)) = found {
            let task = task_mut(world, tribe, index);
            task.set_i16(field::AT, cell as i16);
            if let Some(id) = carrier {
                task.set_i16(field::CARRIER, id.0 as i16);
            }
            return look;
        }
    }
    Look::NotYet
}

/// Gathers braves to fetch the wood, two a turn at most: the nearest to
/// the building who can get to the wood, or else, with none, one of the
/// workers on its shape who can. With two it is gathered; with none
/// left to try, it is gathered with one, or else it gives up.
fn fetchers(world: &mut World, tribe: Tribe, index: usize) {
    let wood = world.tribes[tribe.index()].computer.tasks[index].i16_at(field::AT) as u16;
    for _ in 0..TRIES_A_TURN {
        let task = world.tribes[tribe.index()].computer.tasks[index];
        if task.stage != stage::FETCHERS {
            break;
        }
        let gathered = task.u8_at(field::GATHERED);
        if gathered >= FETCHERS {
            gathered_them(world, tribe, index);
            continue;
        }
        let building = task.made_with[0] as u16;
        if let Some(id) = pick_one(world, tribe, building) {
            if tasks::way_to(world, id, wood) {
                take(world, tribe, index, id);
            }
            continue;
        }
        let worker = crate::to_build::shape_on(world, building)
            .and_then(|id| world.things.get(id))
            .and_then(|thing| thing.shape.as_ref())
            .filter(|shape| shape.worker_count >= ENOUGH_WORKERS)
            .map(|shape| shape.workers)
            .and_then(|workers| {
                workers.into_iter().flatten().find(|&id| {
                    world.things.get(id).is_some_and(|thing| {
                        thing
                            .person
                            .is_some_and(|person| person.state != State::TO_TASK)
                    }) && tasks::way_to(world, id, wood)
                })
            });
        match worker {
            Some(id) => take(world, tribe, index, id),
            None if gathered >= 1 => gathered_them(world, tribe, index),
            None => {
                let computer = &mut world.tribes[tribe.index()].computer;
                tasks::done_gathering(computer, index);
                computer.tasks[index].stage = stage::DONE;
            }
        }
    }
    let computer = &mut world.tribes[tribe.index()].computer;
    if computer.tasks[index].u8_at(field::GATHERED) == 0 {
        tasks::done_gathering(computer, index);
        computer.tasks[index].stage = stage::DONE;
    }
}

/// One more is gathered to fetch the wood.
fn take(world: &mut World, tribe: Tribe, index: usize, id: ThingId) {
    let task = task_mut(world, tribe, index);
    let gathered = task.u8_at(field::GATHERED) + 1;
    task.set_u8(field::GATHERED, gathered);
    if let Some(mut thing) = world.things.get(id).cloned() {
        to_task(world, &mut thing);
        world.things.put_back(thing);
    }
}

/// It has those it gathers.
fn gathered_them(world: &mut World, tribe: Tribe, index: usize) {
    let computer = &mut world.tribes[tribe.index()].computer;
    let task = &mut computer.tasks[index];
    task.stage = stage::GATHERED;
    task.then = stage::SEND_FETCHERS;
    computer.gathered_wait = AFTER_GATHERING;
}

/// Picks a brave of the tribe's to send from about a half cell
/// (`0x4f7dc0`, as this task asks): of the least busy, but those busy
/// in the ways 2 to 5, one at ease and not held, or kept, not a ghost,
/// not in a vehicle, not building; the first within `0x12` half cells
/// each way, the short way round, or else the nearest by both added.
/// The one picked is no longer kept. (Nor one with bit 4 or `0x800` of
/// `0x76`, nor one in a full boat or balloon hut, `0x4f61f0`: not
/// ported.)
fn pick_one(world: &mut World, tribe: Tribe, at: u16) -> Option<ThingId> {
    let list = tasks::people_of(world, tribe);
    let mut nearest = None;
    let mut best = 0x10000;
    'busy: for busy in [busy::FREE, busy::BUILDING, busy::OTHERWISE] {
        for &id in &list {
            let Some(thing) = world.things.get(id) else {
                continue;
            };
            let Some(person) = thing.person else {
                continue;
            };
            if person.busy != busy
                || thing.class != ThingClass::Person(PersonKind::Brave)
                || person.ghost
                || tasks::with_vehicle(world, thing)
                || tasks::building(person)
                || !(ideas::at_ease(thing) || person.kept)
            {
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
