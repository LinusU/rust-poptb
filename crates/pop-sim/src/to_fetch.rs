//! A computer player's task of kind `0x11` (`0x4c9bf0`): one of its
//! people done fighting, with water or something else between it and
//! where it was going, is fetched by one of its boats or balloons.

use pop_world::computer::Task;
use pop_world::{Order, ThingClass, ThingId, Tribe, VehicleKind, World, WorldPos};

use crate::{people, routes, tasks};

mod stage {
    pub const BEGIN: u16 = 0;
    pub const LOOK: u16 = 2;
    pub const BALLOON: u16 = 3;
    pub const BOAT: u16 = 4;
    pub const FIND: u16 = 5;
    pub const WAITING: u16 = 6;
    pub const GATHERING: u16 = 7;
    pub const GATHERED: u16 = 8;
    pub const SENDING: u16 = 9;
    pub const GOING: u16 = 10;
    pub const DONE: u16 = 0xb;
}

pub(crate) mod field {
    /// The reincarnation site, about which vehicles are looked for.
    pub const SITE: usize = 0x00;
    /// The half cell of the vehicle found.
    pub const FOUND_AT: usize = 0x02;
    pub const TIME: usize = 0x04;
    /// The vehicle found.
    pub const FOUND: usize = 0x08;
    pub const REACH: usize = 0x0a;
    /// What type of thing is looked for (4, a vehicle), and whose.
    pub const THING_TYPE: usize = 0x0c;
    pub const TRIBE: usize = 0x0d;
    /// The models looked for.
    pub const MODEL: usize = 0x0e;
    pub const OR_MODEL: usize = 0x0f;
    /// Where the person stands; then where the vehicle is to go.
    pub const AT: usize = 0x10;
    /// Where the person was going.
    pub const GOING_TO: usize = 0x12;
    /// The vehicle held, its driver, and the half cell it was in.
    pub const VEHICLE: usize = 0x16;
    pub const DRIVER: usize = 0x18;
    pub const VEHICLE_AT: usize = 0x1a;
    /// What lies between: 0 nothing, 1 water, 2 something else.
    pub const BETWEEN: usize = 0x22;
}

/// Bit 2 of a task's flags: it is to be given up.
const GIVEN_UP: u32 = 2;

/// How long the player waits after a task has gathered its people.
const AFTER_GATHERING: u8 = 20;

/// The models of boats and balloons, as the task keeps them.
const BOAT: u8 = 1;
const BALLOON: u8 = 3;

fn task_mut(world: &mut World, tribe: Tribe, index: usize) -> &mut Task {
    &mut world.tribes[tribe.index()].computer.tasks[index]
}

/// A thing by its number, if it is still there.
pub(crate) fn thing_at(world: &World, id: i16) -> Option<ThingId> {
    (id != 0)
        .then_some(ThingId(id as u16 as u32))
        .filter(|&id| world.things.get(id).is_some())
}

/// The half cell a place is in, made even.
pub(crate) fn half_cell(pos: WorldPos) -> u16 {
    ((pos.z & 0xff00) | pos.x >> 8) & 0xfefe
}

fn model(kind: VehicleKind) -> u8 {
    match kind {
        VehicleKind::Boat => BOAT,
        VehicleKind::Balloon => BALLOON,
    }
}

/// The half cell of the tribe's reincarnation site (`0x911`).
pub(crate) fn site(world: &World, tribe: Tribe) -> u16 {
    half_cell(world.tribes[tribe.index()].site)
}

/// Every 16 turns (when twice the tribe's index and the turn, less 5,
/// make a multiple of 16, in `0x4615f0`), each of the tribe's people done
/// fighting (`0x4f39f0`) that guards or preaches (`0x4f39d0`, `0x4df0e0`)
/// lets go of its orders and rests where it stands in its default state.
/// With a task free from before, the first other, held by no task of
/// this kind (`0x4f7920`), gets one made with it, if one is wanted.
pub(crate) fn now_and_then(world: &mut World, tribe: Tribe) {
    if (tribe.index() as u64 * 2 + world.tick).wrapping_sub(5) & 0xf != 0 {
        return;
    }
    let mut free = crate::ideas::free_task(&world.tribes[tribe.index()].computer);
    for id in tasks::people_of(world, tribe) {
        let Some(thing) = world.things.get(id) else {
            continue;
        };
        let Some(person) = thing.person else {
            continue;
        };
        if !crate::to_attack::done_fighting(&person) {
            continue;
        }
        if tasks::guarding(person) || crate::preach::preaching(thing) {
            crate::to_war::let_go(world, id, None, id, true);
            continue;
        }
        let Some(slot) = free else {
            continue;
        };
        if fetching(world, tribe, id) || !crate::ideas::wants(world, tribe, 0x11) {
            continue;
        }
        tasks::begin(
            task_mut(world, tribe, slot),
            0x11,
            [id.0 as u32, 0, 0],
            stage::BEGIN,
        );
        free = None;
    }
}

/// Whether a task of this kind is made with one (`0x4f7920`).
pub(crate) fn fetching(world: &World, tribe: Tribe, id: ThingId) -> bool {
    world.tribes[tribe.index()]
        .computer
        .tasks
        .iter()
        .any(|task| task.in_use() && task.kind == 0x11 && task.made_with[0] == id.0 as u32)
}

/// How many vehicles of a model the tribe has (`0x4f6af0`).
fn vehicles(world: &World, tribe: Tribe, wanted: u8) -> i32 {
    world
        .things
        .iter()
        .filter(|thing| {
            thing.tribe == Some(tribe)
                && matches!(thing.class, ThingClass::Vehicle(kind) if model(kind) == wanted)
        })
        .count() as i32
}

/// The task's step. With the person gone, or the task given up, it ends.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let person = thing_at(world, task.made_with[0] as i16);
    let Some(person) = person.filter(|_| task.flags & GIVEN_UP == 0) else {
        tasks::let_go_task(world, tribe, index);
        tasks::end(task_mut(world, tribe, index));
        return;
    };
    match task.stage {
        stage::BEGIN | stage::LOOK => look(world, tribe, index, person),
        stage::BALLOON => ask_for(world, tribe, index, BALLOON, 4),
        stage::BOAT => ask_for(world, tribe, index, BOAT, 2),
        stage::FIND => find(world, tribe, index, person),
        stage::WAITING => {
            let computer = &mut world.tribes[tribe.index()].computer;
            if tasks::gather(computer, index) {
                computer.tasks[index].stage = stage::GATHERING;
            }
        }
        stage::GATHERING => gathering(world, tribe, index, person),
        stage::GATHERED => task_mut(world, tribe, index).stage = stage::SENDING,
        stage::SENDING => send(world, tribe, index, person),
        stage::GOING => going(world, tribe, index, person),
        stage::DONE => {
            let_go_vehicles(world, tribe, index);
            tasks::let_go_task(world, tribe, index);
            tasks::end(task_mut(world, tribe, index));
        }
        _ => {}
    }
}

/// The tribe's vehicles held by a task are let go (`0x4f24d0`).
pub(crate) fn let_go_vehicles(world: &mut World, tribe: Tribe, index: usize) {
    let held = index as u8 + 1;
    for vehicle in world.things.turn_order() {
        if let Some(thing) = world.things.get_mut(vehicle)
            && thing.tribe == Some(tribe)
            && let Some(record) = thing.vehicle.as_mut()
            && record.task == held
        {
            record.task = 0;
        }
    }
}

/// Stages 0 and 2: what lies on the line between the person and where
/// it was going (`0x421da0`). Water, with balloons, balloons are asked
/// for, else with boats boats; with something else as well; with
/// nothing, or no vehicles, it is over.
fn look(world: &mut World, tribe: Tribe, index: usize, person: ThingId) {
    let Some(thing) = world.things.get(person).cloned() else {
        return;
    };
    let at = half_cell(thing.pos);
    let going_to = thing
        .person
        .map(|record| half_cell(record.goal))
        .unwrap_or(0);
    world.walker = Some(person);
    let between = match routes::what_lies_between(world, &thing, at, going_to) {
        0 => 0,
        4 => 1,
        _ => 2,
    };
    let stage = if between == 0 {
        None
    } else if vehicles(world, tribe, BALLOON) != 0 {
        Some(stage::BALLOON)
    } else if vehicles(world, tribe, BOAT) != 0 {
        Some(stage::BOAT)
    } else {
        None
    };
    if stage.is_none() {
        has_a_way(world, person);
    }
    let site = site(world, tribe);
    let task = task_mut(world, tribe, index);
    task.set_i16(field::AT, at as i16);
    task.set_i16(field::GOING_TO, going_to as i16);
    task.set_u8(field::BETWEEN, between);
    task.stage = stage.unwrap_or(stage::DONE);
    look_about(task, site, 0x3c, tribe);
}

/// Where vehicles are looked for, and how.
pub(crate) fn look_about(task: &mut Task, site: u16, reach: i16, tribe: Tribe) {
    task.set_i16(field::SITE, site as i16);
    task.set_i32(field::TIME, 2000);
    task.set_i16(field::REACH, reach);
    task.set_u8(field::THING_TYPE, 4);
    task.set_u8(field::TRIBE, tribe.index() as u8);
}

/// The person is no longer taken to have found no way (flag `0x10000000`
/// of `0x10` cleared).
fn has_a_way(world: &mut World, person: ThingId) {
    if let Some(motion) = world
        .things
        .get_mut(person)
        .and_then(|thing| thing.motion.as_mut())
    {
        motion.no_way = false;
    }
}

/// Stages 3 and 4: the models to look for.
fn ask_for(world: &mut World, tribe: Tribe, index: usize, model: u8, or_model: u8) {
    let task = task_mut(world, tribe, index);
    task.set_u8(field::MODEL, model);
    task.set_u8(field::OR_MODEL, or_model);
    task.stage = stage::FIND;
}

/// A vehicle to carry one for a task (`0x4f9050`): by the list of
/// vehicles, the first of the models the task asks for (`0xff` any)
/// with someone aboard, held by no task, nor kept (`0xa3`), whose driver
/// is of the tribe, at ease and not held, with a seat free. Found, the
/// task keeps it and its half cell.
pub(crate) fn ferry(world: &mut World, tribe: Tribe, index: usize) -> Option<ThingId> {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let (wanted, or_wanted) = (task.u8_at(field::MODEL), task.u8_at(field::OR_MODEL));
    let found = world.things.turn_order().into_iter().find(|&id| {
        let Some(thing) = world.things.get(id) else {
            return false;
        };
        let (ThingClass::Vehicle(kind), Some(record)) = (thing.class, thing.vehicle) else {
            return false;
        };
        if (wanted != 0xff && model(kind) != wanted && model(kind) != or_wanted)
            || record.got_in == 0
            || record.task != 0
            || record.kept != 0
        {
            return false;
        }
        let Some(driver) = record.aboard[0].and_then(|driver| world.things.get(driver)) else {
            return false;
        };
        driver.tribe == Some(tribe)
            && crate::ideas::at_ease(driver)
            && driver.person.is_some_and(|person| person.held == 0)
            && (record.got_in as usize) < pop_world::vehicle::seats(kind)
    })?;
    let at = world
        .things
        .get(found)
        .map(|thing| half_cell(thing.pos))
        .unwrap_or(0);
    let task = task_mut(world, tribe, index);
    task.set_i16(field::FOUND_AT, at as i16);
    task.set_i16(field::FOUND, found.0 as i16);
    Some(found)
}

/// Stage 5: a vehicle to carry the person ([`ferry`]). Found, it is
/// held, stage 6. None: balloons asked for, with water between and
/// boats, boats are asked for instead; else it is over.
fn find(world: &mut World, tribe: Tribe, index: usize, person: ThingId) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let wanted = task.u8_at(field::MODEL);
    let Some(found) = ferry(world, tribe, index) else {
        if wanted == BALLOON && task.u8_at(field::BETWEEN) == 1 && vehicles(world, tribe, BOAT) != 0
        {
            let site = site(world, tribe);
            let task = task_mut(world, tribe, index);
            task.stage = stage::BOAT;
            look_about(task, site, 0x1e, tribe);
            return;
        }
        has_a_way(world, person);
        task_mut(world, tribe, index).stage = stage::DONE;
        return;
    };
    let at = task_mut(world, tribe, index).i16_at(field::FOUND_AT) as u16;
    if let Some(record) = world
        .things
        .get_mut(found)
        .and_then(|thing| thing.vehicle.as_mut())
    {
        record.task = index as u8 + 1;
    }
    let task = task_mut(world, tribe, index);
    task.set_i16(field::VEHICLE, found.0 as i16);
    task.set_i16(field::VEHICLE_AT, at as i16);
    task.stage = stage::WAITING;
}

/// Stage 7: the vehicle's driver, or with the vehicle gone one of the
/// tribe's people picked near its reincarnation site (`0x4f7dc0`), waits
/// for the task; with neither it is over.
fn gathering(world: &mut World, tribe: Tribe, index: usize, person: ThingId) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let driver = match thing_at(world, task.i16_at(field::VEHICLE)) {
        Some(vehicle) => world
            .things
            .get(vehicle)
            .and_then(|thing| thing.vehicle)
            .and_then(|record| record.aboard[0])
            .filter(|&driver| world.things.get(driver).is_some()),
        None => {
            let site = site(world, tribe);
            tasks::pick_one(world, tribe, None, None, site, 0)
        }
    };
    let Some(driver) = driver else {
        has_a_way(world, person);
        task_mut(world, tribe, index).stage = stage::DONE;
        return;
    };
    task_mut(world, tribe, index).set_i16(field::DRIVER, driver.0 as i16);
    crate::to_war::to_wait(world, driver);
    let computer = &mut world.tribes[tribe.index()].computer;
    computer.tasks[index].stage = stage::GATHERED;
    computer.gathered_wait = AFTER_GATHERING;
}

/// Stage 9: the driver gets into the vehicle, if not in it, and takes it
/// to the person: a balloon straight there; a boat by a way there from
/// where it was, to the place after the last over water on it, by a cell
/// of the sea near that first if there is one. With no such way those
/// waiting are let go (`0x4f65e0`) and it is over. Those waiting are let
/// go to do it; stage 10.
fn send(world: &mut World, tribe: Tribe, index: usize, person: ThingId) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    if let Some(driver) = thing_at(world, task.i16_at(field::DRIVER)) {
        let vehicle = thing_at(world, task.i16_at(field::VEHICLE));
        let aboard = world
            .things
            .get(driver)
            .and_then(|thing| thing.person)
            .and_then(|record| record.vehicle);
        let mut orders = Vec::new();
        if let Some(vehicle) = vehicle
            && aboard != Some(vehicle)
        {
            orders.push(Order::Board(vehicle, task.i16_at(field::VEHICLE_AT) as u16));
        }
        let mut to = task.i16_at(field::AT) as u16;
        if task.u8_at(field::BETWEEN) == 1 {
            let Some(mut thing) = world.things.get(driver).cloned() else {
                return;
            };
            let found = routes::try_way_from(
                world,
                &mut thing,
                tasks::middle_of(task.i16_at(field::VEHICLE_AT) as u16),
                tasks::middle_of(to),
            );
            world.things.put_back(thing);
            let after = found
                .then(|| crate::to_sail::after_last_afloat(world))
                .flatten();
            let Some(after) = after else {
                for id in tasks::gathered(world, tribe) {
                    crate::to_war::let_go(world, id, None, id, true);
                }
                tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
                task_mut(world, tribe, index).stage = stage::DONE;
                return;
            };
            to = after;
            task_mut(world, tribe, index).set_i16(field::AT, to as i16);
            if let Some(sea) = crate::to_sail::sea_near(world, to, 2) {
                orders.push(Order::Walk(tasks::place(sea)));
            }
        }
        orders.push(Order::Walk(tasks::place(to)));
        tasks::send(world, tribe, &orders, None);
    } else {
        has_a_way(world, person);
    }
    tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
    tasks::let_go(world, tribe, None);
    task_mut(world, tribe, index).stage = stage::GOING;
}

/// Stage 10: once the driver is at ease and the vehicle at rest
/// (`0x465650`), the vehicle is let go and the person, its knowledge of
/// going round things gone, is in its default state; it is over. With
/// either gone, it is over. Meanwhile the vehicle is kept (`0xa3`
/// `0xff`).
fn going(world: &mut World, tribe: Tribe, index: usize, person: ThingId) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let driver = thing_at(world, task.i16_at(field::DRIVER));
    let vehicle = thing_at(world, task.i16_at(field::VEHICLE));
    let (Some(driver), Some(vehicle)) = (driver, vehicle) else {
        task_mut(world, tribe, index).stage = stage::DONE;
        return;
    };
    if let Some(record) = world
        .things
        .get_mut(vehicle)
        .and_then(|thing| thing.vehicle.as_mut())
    {
        record.kept = 0xff;
    }
    let at_ease = world.things.get(driver).is_some_and(crate::ideas::at_ease);
    if !at_ease || !crate::drive::at_rest(world, vehicle) {
        return;
    }
    task_mut(world, tribe, index).stage = stage::DONE;
    if let Some(record) = world
        .things
        .get_mut(vehicle)
        .and_then(|thing| thing.vehicle.as_mut())
    {
        record.task = 0;
    }
    let Some(mut thing) = world.things.get(person).cloned() else {
        return;
    };
    if let Some(motion) = thing.motion.as_mut() {
        people::settle(motion);
    }
    if let (ThingClass::Person(kind), Some(record)) = (thing.class, thing.person)
        && !people::past_saving(record.state)
    {
        let state = people::default_state(world, kind);
        people::enter(world, &mut thing, state);
    }
    world.things.put_back(thing);
}
