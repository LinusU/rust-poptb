//! A computer player's task of kind `0x12` (`0x4ca320`): one of its
//! people is sent to take a vehicle lying idle away from the tribe's
//! land, carried there by one of its boats or balloons if anything lies
//! between. Taken, the task looks for another; it is over once there is
//! none.

use pop_world::computer::Task;
use pop_world::{Order, ThingClass, ThingId, Tribe, VehicleKind, World, WorldPos};

use crate::to_fetch::{field as fetch, half_cell, thing_at};
use crate::{tasks, to_sail};

/// The kind of task.
pub(crate) const KIND: u8 = 0x12;

mod stage {
    pub const BEGIN: u16 = 0;
    pub const PLANNING: u16 = 2;
    pub const LOOKING: u16 = 3;
    pub const FERRY: u16 = 4;
    pub const WAITING: u16 = 5;
    pub const GATHERING: u16 = 6;
    pub const GATHERED: u16 = 7;
    pub const SENDING: u16 = 8;
    pub const GOING: u16 = 9;
    pub const DONE: u16 = 10;
}

mod field {
    /// Where the person stood, and the cell found free near the vehicle
    /// to take.
    pub const AT: usize = 0x10;
    pub const NEAR: usize = 0x12;
    /// The vehicle to carry the person, the person, and the half cell
    /// the vehicle was in.
    pub const FERRY: usize = 0x16;
    pub const PERSON: usize = 0x18;
    pub const FERRY_AT: usize = 0x1a;
    /// How long the person has been on its way.
    pub const TIME: usize = 0x1c;
}

/// Bit 2 of a task's flags: it is to be given up.
const GIVEN_UP: u32 = 2;

/// How long the player waits after a task has gathered its people.
const AFTER_GATHERING: u8 = 20;

/// The attributes that say how many boats and balloons the player keeps
/// by it.
const KEPT_BOATS: usize = 0x25;
const KEPT_BALLOONS: usize = 0x26;

/// How long the person may be on its way, by the tasks in use each
/// step.
const TIME_TO_TAKE: i16 = 600;

fn task_mut(world: &mut World, tribe: Tribe, index: usize) -> &mut Task {
    &mut world.tribes[tribe.index()].computer.tasks[index]
}

/// The bit of a vehicle's flags (`0x92`) that the tribe has tried to take
/// it.
fn tried(tribe: Tribe) -> u32 {
    1 << (tribe.index() + 10)
}

fn mark_tried(world: &mut World, tribe: Tribe, vehicle: Option<ThingId>) {
    if let Some(record) = vehicle
        .and_then(|id| world.things.get_mut(id))
        .and_then(|thing| thing.vehicle.as_mut())
    {
        record.flags |= tried(tribe);
    }
}

/// The vehicle to take (`0x68`, the first of `made_with`).
fn target(world: &World, task: &Task) -> Option<ThingId> {
    thing_at(world, task.made_with[0] as i16)
}

/// The task's step. With the vehicle it was taking gone, or the task
/// given up, it ends.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let gone = task.made_with[0] != 0 && target(world, &task).is_none();
    if gone || task.flags & GIVEN_UP != 0 {
        tasks::let_go_task(world, tribe, index);
        tasks::end(task_mut(world, tribe, index));
        return;
    }
    match task.stage {
        stage::BEGIN | stage::LOOKING => look(world, tribe, index),
        stage::FERRY => ferry(world, tribe, index),
        stage::WAITING => {
            let computer = &mut world.tribes[tribe.index()].computer;
            if tasks::gather(computer, index) {
                computer.tasks[index].stage = stage::GATHERING;
            }
        }
        stage::GATHERING => gathering(world, tribe, index),
        stage::PLANNING => plan(world, tribe, index),
        stage::GATHERED => task_mut(world, tribe, index).stage = stage::SENDING,
        stage::SENDING => send(world, tribe, index),
        stage::GOING => going(world, tribe, index),
        stage::DONE => {
            crate::to_fetch::let_go_vehicles(world, tribe, index);
            let held = index as u8 + 1;
            for id in tasks::people_of(world, tribe) {
                if let Some(person) = world
                    .things
                    .get_mut(id)
                    .and_then(|thing| thing.person.as_mut())
                    && person.held == held
                {
                    person.held = 0;
                }
            }
            for id in world.things.turn_order() {
                if let Some(record) = world
                    .things
                    .get_mut(id)
                    .and_then(|thing| thing.vehicle.as_mut())
                {
                    record.flags &= !tried(tribe);
                }
            }
            tasks::let_go_task(world, tribe, index);
            tasks::end(task_mut(world, tribe, index));
        }
        _ => {}
    }
}

/// A vehicle for the tribe to take (`0x4f9180`), by the list of vehicles:
/// one never got into (flag 2 of `0x92`), or a boat while fewer boats
/// are driven by its people at ease than the player keeps by it, or a
/// balloon likewise; held by no task, nobody aboard, last got into or
/// out of by one of the tribe or of a tribe not allied with it, not yet
/// tried, at rest, not by the tribe's own land, and no task of this kind
/// made with it.
pub(crate) fn to_take(world: &World, tribe: Tribe) -> Option<ThingId> {
    let attributes = world.tribes[tribe.index()].computer.attributes;
    let (boats, balloons) = driven(world, tribe);
    let taking = |id: ThingId| {
        world.tribes[tribe.index()]
            .computer
            .tasks
            .iter()
            .any(|task| task.in_use() && task.kind == KIND && task.made_with[0] == id.0)
    };
    world.things.turn_order().into_iter().find(|&id| {
        let Some(thing) = world.things.get(id) else {
            return false;
        };
        let (ThingClass::Vehicle(kind), Some(record)) = (thing.class, thing.vehicle) else {
            return false;
        };
        let wanted = match kind {
            VehicleKind::Boat => boats < attributes[KEPT_BOATS] as i32,
            VehicleKind::Balloon => balloons < attributes[KEPT_BALLOONS] as i32,
        } || record.flags & pop_world::vehicle::flag::GOT_IN == 0;
        wanted
            && record.task == 0
            && record.got_in == 0
            && record
                .last_in
                .is_some_and(|last| last == tribe || !world.allied(tribe, Some(last)))
            && record.flags & tried(tribe) == 0
            && crate::drive::at_rest(world, id)
            && !to_sail::home(world, tribe, id)
            && !taking(id)
    })
}

/// How many boats and how many balloons have someone aboard driven by
/// one of the tribe's people at ease (`0x4f7870`).
fn driven(world: &World, tribe: Tribe) -> (i32, i32) {
    let mut counts = (0, 0);
    for id in world.things.turn_order() {
        let Some(thing) = world.things.get(id) else {
            continue;
        };
        let (ThingClass::Vehicle(kind), Some(record)) = (thing.class, thing.vehicle) else {
            continue;
        };
        let Some(driver) = record.aboard[0].and_then(|driver| world.things.get(driver)) else {
            continue;
        };
        let at_ease = driver.person.is_some_and(|person| person.state.looks_up());
        if record.got_in == 0 || driver.tribe != Some(tribe) || !at_ease {
            continue;
        }
        match kind {
            VehicleKind::Boat => counts.0 += 1,
            VehicleKind::Balloon => counts.1 += 1,
        }
    }
    counts
}

/// Stages 0 and 3: a vehicle to take. None, it is over. Found, it is no
/// longer taken to be sent home, and a vehicle of any model is looked
/// for to carry one there, as kind `0x11` looks; stage 4.
fn look(world: &mut World, tribe: Tribe, index: usize) {
    {
        let task = task_mut(world, tribe, index);
        task.set_i16(field::PERSON, 0);
        task.set_i16(field::FERRY, 0);
    }
    let Some(vehicle) = to_take(world, tribe) else {
        task_mut(world, tribe, index).stage = stage::DONE;
        return;
    };
    if let Some(record) = world
        .things
        .get_mut(vehicle)
        .and_then(|thing| thing.vehicle.as_mut())
    {
        record.flags &= !pop_world::vehicle::flag::SENT;
    }
    let site = crate::to_fetch::site(world, tribe);
    let task = task_mut(world, tribe, index);
    task.made_with[0] = vehicle.0;
    crate::to_fetch::look_about(task, site, 0x1e, tribe);
    task.set_u8(fetch::MODEL, 0xff);
    task.stage = stage::FERRY;
}

/// Stage 4: a vehicle to carry one there ([`crate::to_fetch::ferry`]).
/// None, it is over. Found, it and its driver are held; stage 5.
fn ferry(world: &mut World, tribe: Tribe, index: usize) {
    let Some(found) = crate::to_fetch::ferry(world, tribe, index) else {
        let task = task_mut(world, tribe, index);
        task.set_i16(field::FERRY, 0);
        task.stage = stage::DONE;
        return;
    };
    let held = index as u8 + 1;
    let driver = world
        .things
        .get(found)
        .and_then(|thing| thing.vehicle)
        .and_then(|record| record.aboard[0]);
    if let Some(person) = driver
        .and_then(|driver| world.things.get_mut(driver))
        .and_then(|thing| thing.person.as_mut())
    {
        person.held = held;
        person.stays_aboard = false;
    }
    if let Some(record) = world
        .things
        .get_mut(found)
        .and_then(|thing| thing.vehicle.as_mut())
    {
        record.task = held;
    }
    let task = task_mut(world, tribe, index);
    let at = task.i16_at(fetch::FOUND_AT);
    task.set_i16(field::FERRY, found.0 as i16);
    task.set_i16(field::FERRY_AT, at);
    task.stage = stage::WAITING;
}

/// Stage 6: one of the tribe's people picked near its reincarnation
/// site (`0x4f7dc0`) waits for the task; stage 2. With none it is over.
fn gathering(world: &mut World, tribe: Tribe, index: usize) {
    let site = crate::to_fetch::site(world, tribe);
    let Some(person) = tasks::pick_one(world, tribe, None, None, site, 0) else {
        task_mut(world, tribe, index).stage = stage::DONE;
        return;
    };
    task_mut(world, tribe, index).set_i16(field::PERSON, person.0 as i16);
    crate::to_war::to_wait(world, person);
    let computer = &mut world.tribes[tribe.index()].computer;
    computer.tasks[index].stage = stage::PLANNING;
    computer.gathered_wait = AFTER_GATHERING;
}

/// Stage 2: with the person gone it looks for a vehicle again (stage 3).
/// Otherwise the first cell free to rest in (`0x518200`) of rings 8 to
/// 23 about the vehicle to take, or its own, is where the person makes
/// for; with nothing between (`0x421da0`) it walks, stage 7. With
/// something between it is carried, stage 7, but without a vehicle to
/// carry it this one is tried no more, and it looks again (stage 3).
fn plan(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let person = thing_at(world, task.i16_at(field::PERSON));
    let Some(person) = person.and_then(|id| world.things.get(id)).cloned() else {
        tasks::let_go_task(world, tribe, index);
        task_mut(world, tribe, index).stage = stage::LOOKING;
        return;
    };
    let target = target(world, &task);
    let at = half_cell(person.pos);
    task_mut(world, tribe, index).set_i16(field::AT, at as i16);
    let about = target
        .and_then(|id| world.things.get(id))
        .map(|thing| half_cell(thing.pos))
        .unwrap_or(0);
    let near = (8..0x18)
        .map(|index| crate::shaman_spells::ring(about, index))
        .find(|&cell| {
            let middle = WorldPos::new(((cell & 0xfe) + 1) << 8, (((cell >> 8) & 0xfe) + 1) << 8);
            crate::followers::free_to_rest(world, middle)
        })
        .unwrap_or(about);
    task_mut(world, tribe, index).set_i16(field::NEAR, near as i16);
    world.walker = Some(person.id);
    if crate::routes::what_lies_between(world, &person, at, near) == 0 {
        let task = task_mut(world, tribe, index);
        task.set_i16(field::FERRY, 0);
        task.stage = stage::GATHERED;
        return;
    }
    if task.i16_at(field::FERRY) == 0 {
        tasks::let_go_task(world, tribe, index);
        task_mut(world, tribe, index).stage = stage::LOOKING;
        mark_tried(world, tribe, target);
        return;
    }
    task_mut(world, tribe, index).stage = stage::GATHERED;
}

/// Stage 8: the person is sent into the vehicle carrying it, if any,
/// then to the first cell of the sea about the vehicle to take
/// (`0x4f2d40`), if any, and into that vehicle; those waiting are let go
/// to do it. Stage 9.
fn send(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let mut orders = Vec::new();
    if let Some(ferry) = thing_at(world, task.i16_at(field::FERRY)) {
        orders.push(Order::Board(ferry, task.i16_at(field::FERRY_AT) as u16));
    }
    if let Some(target) = target(world, &task) {
        let at = world
            .things
            .get(target)
            .map(|thing| half_cell(thing.pos))
            .unwrap_or(0);
        if let Some(sea) = to_sail::sea_near(world, at, 2) {
            orders.push(Order::Walk(tasks::place(sea)));
        }
        orders.push(Order::Board(target, at));
    }
    tasks::send(world, tribe, &orders, None);
    tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
    tasks::let_go(world, tribe, None);
    let task = task_mut(world, tribe, index);
    task.stage = stage::GOING;
    task.set_i16(field::TIME, 0);
}

/// Stage 9: with the person gone the vehicles held are let go. The time
/// goes on by the tasks in use; past [`TIME_TO_TAKE`], unless it drives
/// a vehicle, the person lets go of its orders and rests where it stands
/// in its default state. Either way, or once it is at ease, the vehicles
/// held are let go and it looks for another (stage 3), this one tried.
fn going(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let target = target(world, &task);
    let Some(person) = thing_at(world, task.i16_at(field::PERSON)) else {
        crate::to_fetch::let_go_vehicles(world, tribe, index);
        task_mut(world, tribe, index).stage = stage::LOOKING;
        mark_tried(world, tribe, target);
        return;
    };
    let time = task.i16_at(field::TIME) + crate::to_war::in_use(world, tribe) as i16;
    task_mut(world, tribe, index).set_i16(field::TIME, time);
    if time > TIME_TO_TAKE {
        let driving = world
            .things
            .get(person)
            .and_then(|thing| thing.person)
            .and_then(|record| record.vehicle)
            .and_then(|vehicle| world.things.get(vehicle))
            .and_then(|vehicle| vehicle.vehicle)
            .is_some_and(|record| record.aboard[0] == Some(person));
        if !driving {
            crate::to_war::let_go(world, person, None, person, true);
        }
        task_mut(world, tribe, index).stage = stage::LOOKING;
        mark_tried(world, tribe, target);
    }
    let at_ease = world
        .things
        .get(person)
        .and_then(|thing| thing.person)
        .is_some_and(|record| record.state.looks_up());
    if at_ease {
        crate::to_fetch::let_go_vehicles(world, tribe, index);
        task_mut(world, tribe, index).stage = stage::LOOKING;
        mark_tried(world, tribe, target);
    }
}
