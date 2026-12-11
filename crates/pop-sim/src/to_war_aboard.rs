//! An attack the script orders (task kind `0x14`) that goes in boats or
//! balloons (`0x4cceb0`). The player first takes up as many of its
//! vehicles as the count needs, picks its people by their shares as an
//! attack on foot does, has them get in, and once every vehicle is full
//! sends them at the place; the vehicles take them there, and once there
//! it keeps them at whatever enemy is about, as on foot.
//!
//! The record is that of the attack on foot (see [`crate::to_war`]),
//! with besides: the count it may take (`0x14`), the place by the
//! tribe's land its vehicles are brought back to (`0x16`), how many
//! vehicles it needs (`0x24`), how many drivers it has sent home
//! (`0x28`), the model of the vehicles (`0x29`), and whether each keeps
//! a driver aboard (`0x27`), who is not counted and stays in it.
//!
//! With spell 6 or `0x13` it goes by the middle of its land first
//! (stages 5 to 10), where those held spread out and its shaman casts the
//! spells over them. Going by a marker (stages `0xd` and `0xe`) is ported
//! only as far as the steps go.

use pop_world::{Order, PersonKind, State, ThingClass, ThingId, Tribe, VehicleKind, World};

use crate::to_war::{field, told};
use crate::{huts, tasks};

mod stage {
    pub const BEGIN: u16 = 0;
    pub const VEHICLES: u16 = 2;
    pub const GATHERING: u16 = 3;
    pub const PICKING: u16 = 4;
    pub const SOON_TO_MIDDLE: u16 = 5;
    pub const TO_MIDDLE: u16 = 6;
    pub const MARCHING: u16 = 7;
    pub const SPREADING: u16 = 8;
    pub const SPELLS: u16 = 9;
    pub const REGATHERING: u16 = 0xa;
    pub const LOADING: u16 = 0xb;
    pub const BOARDING: u16 = 0xc;
    pub const TO_MARKER: u16 = 0xd;
    pub const AT_MARKER: u16 = 0xe;
    pub const FIGHT: u16 = 0xf;
    pub const AT_IT: u16 = 0x10;
    pub const FIGHTING: u16 = 0x11;
    pub const OVER: u16 = 0x12;
}

/// Where its own things are in the record.
mod aboard {
    /// How many it may take, at most what the vehicles hold.
    pub const COUNT: usize = 0x14;
    /// The half cell its vehicles are brought back to.
    pub const HOME: usize = 0x16;
    /// How many vehicles it needs.
    pub const NEEDED: usize = 0x24;
    /// Whether each vehicle keeps a driver aboard.
    pub const KEEPS_DRIVER: usize = 0x27;
    /// How many drivers it has sent home.
    pub const SENT_HOME: usize = 0x28;
    /// The model of its vehicles.
    pub const MODEL: usize = 0x29;
    /// Whether all get out of balloons once at the marker.
    pub const ALL_OUT: usize = 0x2a;
}

/// How long it waits for them to get in before it goes on regardless.
const LONG_ENOUGH: i32 = 0x708;

/// What the script is told when it has too few vehicles.
const TOO_FEW_VEHICLES: i32 = 6;

/// How long the player waits once it has its people.
const AFTER_GATHERING: u8 = 20;

fn task_mut(world: &mut World, tribe: Tribe, index: usize) -> &mut pop_world::computer::Task {
    &mut world.tribes[tribe.index()].computer.tasks[index]
}

/// The kind of vehicle of a model.
fn kind_of(model: u8) -> Option<VehicleKind> {
    match model {
        1 | 2 => Some(VehicleKind::Boat),
        3 | 4 => Some(VehicleKind::Balloon),
        _ => None,
    }
}

/// How many a vehicle of a model seats (the row at `0x5a7940`).
pub(crate) fn seats(model: u8) -> i32 {
    kind_of(model).map_or(0, |kind| pop_world::vehicle::seats(kind) as i32)
}

/// How many seats of each vehicle those it takes have: one fewer where
/// a driver is kept aboard (`0x4f3af0`).
fn free_seats(task: &pop_world::computer::Task) -> i32 {
    let model = task.u8_at(aboard::MODEL);
    seats(model) - (task.u8_at(aboard::KEEPS_DRIVER) != 0) as i32
}

/// How many vehicles of a model the tribe has (`0xba5`).
pub(crate) fn vehicles_of(world: &World, tribe: Tribe, model: u8) -> i32 {
    let Some(kind) = kind_of(model) else {
        return 0;
    };
    world
        .things
        .iter()
        .filter(|thing| thing.class == ThingClass::Vehicle(kind) && thing.tribe == Some(tribe))
        .count() as i32
}

/// The tribe's vehicles of the task's model, in the order of the list of
/// things (`0x890324`).
pub(crate) fn vehicles(world: &World, tribe: Tribe, model: u8) -> Vec<ThingId> {
    let Some(kind) = kind_of(model) else {
        return Vec::new();
    };
    world
        .things
        .turn_order()
        .into_iter()
        .filter(|&id| {
            world.things.get(id).is_some_and(|thing| {
                thing.class == ThingClass::Vehicle(kind) && thing.tribe == Some(tribe)
            })
        })
        .collect()
}

/// The tribe's vehicles held to the task (`0xa2`, `0x4f24a0`).
pub(crate) fn held_vehicles(world: &World, tribe: Tribe, index: usize) -> Vec<ThingId> {
    let held = index as u8 + 1;
    world
        .things
        .turn_order()
        .into_iter()
        .filter(|&id| {
            world.things.get(id).is_some_and(|thing| {
                matches!(thing.class, ThingClass::Vehicle(_))
                    && thing.tribe == Some(tribe)
                    && thing.vehicle.is_some_and(|record| record.task == held)
            })
        })
        .collect()
}

/// Holds a vehicle to a task, or lets it go with 0 (`0x4f24c0`).
pub(crate) fn hold_vehicle(world: &mut World, id: ThingId, task: u8) {
    if let Some(record) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.vehicle.as_mut())
    {
        record.task = task;
    }
}

/// Holds a person to a task, or lets it go with 0; either way it no
/// longer stays aboard (`0x4f2440`).
pub(crate) fn hold(world: &mut World, id: ThingId, task: u8) {
    if let Some(person) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.person.as_mut())
    {
        person.hold(task);
        person.stays_aboard = false;
    }
}

/// Has one take no other vehicle on its way (flag `0x2000` of `0x14`).
fn shun_vehicles(world: &mut World, id: ThingId) {
    if let Some(person) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.person.as_mut())
    {
        person.shuns_vehicles = true;
    }
}

/// Who drives a vehicle (its first seat, `0x7a`).
pub(crate) fn driver(world: &World, vehicle: ThingId) -> Option<ThingId> {
    let id = world.things.get(vehicle)?.vehicle?.aboard[0]?;
    world.things.get(id).map(|thing| thing.id)
}

/// Whether a person is at ease (flag 8 of the state's row).
pub(crate) fn at_ease(world: &World, id: ThingId) -> bool {
    world
        .things
        .get(id)
        .and_then(|thing| thing.person)
        .is_some_and(|person| person.state.looks_up())
}

/// Whether one is held to the task (`0x4f2460`).
pub(crate) fn held_to(world: &World, id: ThingId, index: usize) -> bool {
    world
        .things
        .get(id)
        .and_then(|thing| thing.person)
        .is_some_and(|person| person.held == index as u8 + 1)
}

/// Whether one is under orders to get into a vehicle, the order not let
/// go (`0x4f62c0` with kind `0x16`).
fn boarding(world: &World, id: ThingId) -> bool {
    world
        .things
        .get(id)
        .and_then(|thing| thing.person)
        .is_some_and(|person| {
            matches!(person.state, State::UNDER_ORDERS | State(33))
                && matches!(person.order(), Some(Order::Board(..)))
                && !person.order_cancelled()
        })
}

/// Whether one may no longer be waited for (`0x4f39f0`): in state 33 at
/// its third stage, or at its second with `0xa8` 5 or more.
fn past_waiting(world: &World, id: ThingId) -> bool {
    world
        .things
        .get(id)
        .and_then(|thing| thing.person)
        .is_some_and(|person| {
            person.state == State(33)
                && (person.stage == 3 || (person.stage == 2 && person.activity >= 5))
        })
}

/// The middle of a half cell's cell, as those let go of are to rest in.
fn rest_in(at: pop_world::WorldPos) -> pop_world::WorldPos {
    pop_world::WorldPos::new((at.x & 0xfe00) + 0x100, (at.z & 0xfe00) + 0x100)
}

/// Gets one out of a vehicle, the first aboard with none, towards a
/// place; it is then to rest in that place's cell (or by the yard of a
/// building there) with a new order waiting. Gives who got out.
pub(crate) fn get_out(
    world: &mut World,
    vehicle: ThingId,
    who: Option<ThingId>,
    to: pop_world::WorldPos,
) -> Option<ThingId> {
    let record = world.things.get(vehicle)?.vehicle?;
    let kind = match world.things.get(vehicle)?.class {
        ThingClass::Vehicle(kind) => kind,
        _ => return None,
    };
    let id = match who {
        Some(id) => id,
        None => record.aboard[..pop_world::vehicle::seats(kind)]
            .iter()
            .find_map(|&aboard| aboard)?,
    };
    let mut thing = world.things.get(id).cloned()?;
    if !crate::vehicles::get_out(world, &mut thing, vehicle, to) {
        world.things.put_back(thing);
        return None;
    }
    let rest = rest_in(huts::rest_at(world, to));
    if let Some(person) = thing.person.as_mut() {
        person.rest = rest;
        person.spot_slot = 0;
        person.spot_sharers = 0;
        person.new_order = true;
    }
    world.things.put_back(thing);
    Some(id)
}

/// Sends one to walk to a place, in place of what it was doing
/// (`0x43b2a0`).
fn send_to(world: &mut World, id: ThingId, at: pop_world::WorldPos) {
    let to = crate::vehicles::walk_to(world, at);
    huts::tell(world, id, Order::Walk(to));
}

/// Sends one into a vehicle, in place of what it was doing (`0x43ba10`).
fn send_into(world: &mut World, id: ThingId, vehicle: ThingId) {
    let Some(pos) = world.things.get(vehicle).map(|thing| thing.pos) else {
        return;
    };
    let cell = ((pos.z & 0xff00) | pos.x >> 8) & 0xfefe;
    huts::tell(world, id, Order::Board(vehicle, cell));
}

/// A step of the task.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = task_mut(world, tribe, index);
    task.set_i32(field::STEPS, task.i32_at(field::STEPS).wrapping_add(1));
    let task = *task;
    let number = task.i16_at(field::NUMBER) as u16;
    match task.stage {
        stage::BEGIN => begin(world, tribe, index),
        stage::VEHICLES => take_vehicles(world, tribe, index),
        stage::GATHERING => crate::to_war::gather_then(world, tribe, index, stage::PICKING),
        stage::PICKING => picking(world, tribe, index),
        stage::SOON_TO_MIDDLE => task_mut(world, tribe, index).stage = stage::TO_MIDDLE,
        stage::TO_MIDDLE => {
            let middle = crate::to_build::middle(&world.tribes[tribe.index()].computer);
            tasks::send(world, tribe, &[Order::Walk(tasks::place(middle))], None);
            tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
            tasks::let_go(world, tribe, None);
            let task = task_mut(world, tribe, index);
            task.stage = stage::MARCHING;
            task.then = stage::SPREADING;
            task.set_i32(field::TIME, 0);
        }
        stage::MARCHING => crate::to_war::march(world, tribe, index, stage::OVER, false),
        stage::SPREADING => {
            crate::to_war::spread_out(world, tribe, index, stage::MARCHING, stage::SPELLS)
        }
        stage::SPELLS => crate::to_war::shaman_casts(world, tribe, index, stage::REGATHERING),
        stage::REGATHERING => {
            crate::to_war::gather_then(world, tribe, index, stage::LOADING);
            task_mut(world, tribe, index).set_i32(field::TIME, 0);
            world.tribes[tribe.index()].computer.gathered_wait = AFTER_GATHERING;
        }
        stage::LOADING => {
            add_time(world, tribe, index);
            let model = task_mut(world, tribe, index).u8_at(aboard::MODEL);
            if !load(world, tribe, index, model) {
                task_mut(world, tribe, index).stage = stage::BOARDING;
                return;
            }
            on_board(world, tribe, index);
        }
        stage::BOARDING => {
            add_time(world, tribe, index);
            let time = task_mut(world, tribe, index).i32_at(field::TIME);
            if wait_for_boarding(world, tribe, index, time, stage::LOADING) {
                on_board(world, tribe, index);
            }
        }
        stage::TO_MARKER => to_marker(world, tribe, index),
        stage::AT_MARKER => at_marker(world, tribe, index),
        stage::FIGHT => crate::to_war::gather_then(world, tribe, index, stage::AT_IT),
        stage::AT_IT => {
            crate::to_war::fight(world, tribe, index);
            tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
            task_mut(world, tribe, index).stage = stage::FIGHTING;
        }
        stage::FIGHTING => crate::to_war::fighting(world, tribe, index, true),
        stage::OVER => {
            for id in tasks::people_of(world, tribe) {
                if held_to(world, id, index) {
                    hold(world, id, 0);
                }
            }
            for id in held_vehicles(world, tribe, index) {
                hold_vehicle(world, id, 0);
            }
            let computer = &world.tribes[tribe.index()].computer;
            if computer.variables.get(number as usize) == Some(&0) {
                crate::to_war::tell(world, tribe, number, told::OVER);
            }
            tasks::let_go_task(world, tribe, index);
            tasks::end(task_mut(world, tribe, index));
        }
        _ => {}
    }
}

/// The time goes on by the tasks in use (`0x462750`).
fn add_time(world: &mut World, tribe: Tribe, index: usize) {
    let in_use = crate::to_war::in_use(world, tribe);
    let task = task_mut(world, tribe, index);
    task.set_i32(field::TIME, task.i32_at(field::TIME).wrapping_add(in_use));
}

/// All aboard: by a marker, `0xd`; else on to the fight.
fn on_board(world: &mut World, tribe: Tribe, index: usize) {
    let task = task_mut(world, tribe, index);
    task.stage = if task.i16_at(field::BY) == -1 {
        stage::FIGHT
    } else {
        stage::TO_MARKER
    };
}

/// Stage 0: how many vehicles it needs, the count over the seats each
/// has for those it takes, rounded up. With fewer of the model, the
/// script is told so and it is over. Otherwise it goes on to 2, and the
/// place its vehicles are brought back to is the middle of its land, or
/// for boats one out from its first boat hut.
fn begin(world: &mut World, tribe: Tribe, index: usize) {
    let task = *task_mut(world, tribe, index);
    let model = task.u8_at(aboard::MODEL);
    let each = free_seats(&task).max(1);
    let count = task.made_with[1] as u16;
    let needed = (count as i32 + each - 1) / each;
    {
        let task = task_mut(world, tribe, index);
        task.set_i16(aboard::COUNT, count as i16);
        task.set_u8(aboard::NEEDED, needed as u8);
    }
    if vehicles_of(world, tribe, model) < needed as u8 as i32 {
        let number = task.i16_at(field::NUMBER) as u16;
        crate::to_war::tell(world, tribe, number, TOO_FEW_VEHICLES);
        task_mut(world, tribe, index).stage = stage::OVER;
        return;
    }
    let middle = crate::to_build::middle(&world.tribes[tribe.index()].computer);
    let home = if model == 1 {
        crate::to_sail::by_boat_hut(world, tribe).unwrap_or(middle)
    } else {
        middle
    };
    let task = task_mut(world, tribe, index);
    task.stage = stage::VEHICLES;
    task.set_i32(0x00, 0);
    task.set_i32(field::STEPS, 0);
    task.set_u8(aboard::SENT_HOME, 0);
    task.set_i16(aboard::HOME, home as i16);
}

/// Stage 2: it takes up the vehicles it needs, of its model, by the list
/// of things: each sent home and at rest by the shore, or at rest by the
/// tribe's own land (`0x4f3b20`), held by no task, nor kept (`0xa3`). One with someone aboard is taken if its driver is at ease
/// and not held; all get out by it (`0x466190`), but where a driver is
/// kept aboard, the driver, who is held to the task and stays aboard.
/// An empty one is taken, and where a driver is kept aboard, a brave
/// near it is sent into it to drive it (`0x4f7dc0`), held to the task
/// and staying aboard. With them all, the count is at most what their
/// seats hold, and it goes on to gather; else the script is told there
/// are too few and it is over.
fn take_vehicles(world: &mut World, tribe: Tribe, index: usize) {
    let task = *task_mut(world, tribe, index);
    let model = task.u8_at(aboard::MODEL);
    let needed = task.u8_at(aboard::NEEDED) as i32;
    let keeps_driver = task.u8_at(aboard::KEEPS_DRIVER) != 0;
    let held = index as u8 + 1;
    let mut taken = 0;
    for vehicle in vehicles(world, tribe, model) {
        if taken >= needed {
            break;
        }
        let Some(record) = world.things.get(vehicle).and_then(|thing| thing.vehicle) else {
            continue;
        };
        let sent = record.flags & pop_world::vehicle::flag::SENT != 0;
        let ready = (sent && crate::drive::at_rest(world, vehicle))
            || crate::to_sail::home(world, tribe, vehicle);
        if !ready || record.task != 0 || record.kept != 0 {
            continue;
        }
        if record.got_in != 0 {
            let Some(first) = driver(world, vehicle) else {
                continue;
            };
            if !world.things.get(first).is_some_and(crate::ideas::at_ease) {
                continue;
            }
            hold_vehicle(world, vehicle, held);
            taken += 1;
            let (by, _) = crate::vehicles::place_by(world, vehicle);
            let keep = if keeps_driver { 1 } else { 0 };
            while world
                .things
                .get(vehicle)
                .and_then(|thing| thing.vehicle)
                .is_some_and(|record| record.got_in as i32 > keep)
            {
                if get_out(world, vehicle, None, by).is_none() {
                    break;
                }
            }
            if keeps_driver && let Some(driver) = driver(world, vehicle) {
                hold(world, driver, held);
                stay_aboard(world, driver);
            }
        } else {
            hold_vehicle(world, vehicle, held);
            taken += 1;
            if keeps_driver {
                let Some(pos) = world.things.get(vehicle).map(|thing| thing.pos) else {
                    continue;
                };
                let at = ((pos.z & 0xff00) | pos.x >> 8) & 0xfefe;
                let brave = Some([PersonKind::Brave; 2]);
                if let Some(brave) = tasks::pick_one(world, tribe, brave, None, at, 4) {
                    send_into(world, brave, vehicle);
                    hold(world, brave, held);
                    stay_aboard(world, brave);
                }
            }
        }
    }
    let task = task_mut(world, tribe, index);
    if taken >= needed {
        let most = free_seats(task) * taken;
        if most < task.i16_at(aboard::COUNT) as u16 as i32 {
            task.set_i16(aboard::COUNT, most as i16);
        }
        task.stage = stage::GATHERING;
        task.set_u8(field::STEP, 0);
        task.set_i16(field::PICKED, 0);
        return;
    }
    let number = task.i16_at(field::NUMBER) as u16;
    crate::to_war::tell(world, tribe, number, TOO_FEW_VEHICLES);
    task_mut(world, tribe, index).stage = stage::OVER;
}

/// Has one stay aboard the vehicle it is in or is to get into
/// (`0x4f3b10`).
fn stay_aboard(world: &mut World, id: ThingId) {
    if let Some(person) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.person.as_mut())
    {
        person.stays_aboard = true;
    }
}

/// Picks the next kind it wants (stage 4), by its shares of the count it
/// may take, as the attack on foot does, but each picked is held to the
/// task at once, and waits (state 14) unless it is `0x10` of `0x0e`
/// (not kept). With nobody, the vehicles and people it holds are let go,
/// the script is told so and it is over; otherwise the player waits
/// [`AFTER_GATHERING`] and it loads them, or with spell 6 or `0x13` first
/// goes by the middle of its land.
fn picking(world: &mut World, tribe: Tribe, index: usize) {
    let middle = crate::to_build::middle(&world.tribes[tribe.index()].computer);
    let how = tasks::picking::GUARDING | tasks::picking::BUILDING;
    let held = index as u8 + 1;
    let mut count = 0;
    let mut kind = None;
    // With the first bit of how it goes, those picked are to take no
    // other vehicle on their way.
    let shun = task_mut(world, tribe, index).u8_at(field::HOW) & 1 != 0;
    let take = |world: &mut World, id: ThingId| {
        if let Some(person) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.person.as_mut())
        {
            person.sent_on = false;
        }
        hold(world, id, held);
        if shun {
            shun_vehicles(world, id);
        }
        crate::to_war::to_wait(world, id);
    };
    loop {
        let task = task_mut(world, tribe, index);
        let step = task.u8_at(field::STEP);
        if count != 0 || step >= 7 {
            break;
        }
        task.set_u8(field::STEP, step + 1);
        let task = *task;
        let of = task.i16_at(aboard::COUNT) as u16 as i32;
        let share = |at: usize| task.more[crate::to_war::SHARES + at] as i32 * of / 100;
        (kind, count) = match step + 1 {
            1 => (Some(PersonKind::Brave), share(0)),
            2 => (Some(PersonKind::Warrior), share(1)),
            3 => (Some(PersonKind::Preacher), share(2)),
            4 => (Some(PersonKind::Spy), share(3)),
            5 => (Some(PersonKind::Firewarrior), share(4)),
            6 => {
                if task.more[crate::to_war::SHARES + 5] != 0
                    && let Some(shaman) = crate::spells::shaman(world, tribe)
                    && world
                        .things
                        .get(shaman)
                        .and_then(|thing| thing.person)
                        .is_some_and(|person| person.held == 0)
                {
                    let task = task_mut(world, tribe, index);
                    task.set_i16(field::PICKED, task.i16_at(field::PICKED).wrapping_add(1));
                    take(world, shaman);
                }
                (None, 0)
            }
            _ => (kind, 0),
        };
    }
    let pick = |world: &mut World, kind: Option<PersonKind>, count: i32| {
        if count < 1 {
            return;
        }
        let picked = tasks::pick_of(world, tribe, kind, middle, count.min(100) as u8, how, None);
        let task = task_mut(world, tribe, index);
        task.set_i16(
            field::PICKED,
            task.i16_at(field::PICKED).wrapping_add(picked.len() as i16),
        );
        for id in picked {
            take(world, id);
        }
    };
    pick(world, kind, count);
    let task = *task_mut(world, tribe, index);
    if task.u8_at(field::STEP) != 7 {
        return;
    }
    let short = task.i16_at(aboard::COUNT) as u16 as i32 - task.i16_at(field::PICKED) as i32;
    pick(world, None, short);
    tasks::let_go_task(world, tribe, index);
    let task = *task_mut(world, tribe, index);
    if task.i16_at(field::PICKED) == 0 {
        for id in held_vehicles(world, tribe, index) {
            hold_vehicle(world, id, 0);
        }
        for id in tasks::people_of(world, tribe) {
            if held_to(world, id, index) {
                hold(world, id, 0);
            }
        }
        let number = task.i16_at(field::NUMBER) as u16;
        crate::to_war::tell(world, tribe, number, told::NOBODY);
        task_mut(world, tribe, index).stage = stage::OVER;
        return;
    }
    world.tribes[tribe.index()].computer.gathered_wait = AFTER_GATHERING;
    let task = task_mut(world, tribe, index);
    if crate::to_war::spells(task) {
        task.stage = stage::SOON_TO_MIDDLE;
    } else {
        task.stage = stage::LOADING;
        task.set_i32(field::TIME, 0);
    }
}

/// Has those held get into the vehicles held (`0x4d1d90`). Each at rest:
/// those aboard not held to the task get out; then, a seat for each,
/// the next of those held (by the tribe's list, taken up where the last
/// vehicle left off) not under orders to get into one, and in a vehicle
/// not held to the task or in none and not listening to a preacher, is
/// sent into it. Each not at rest: its driver is sent towards home,
/// a balloon's to the middle of the land, a boat's to the place after the
/// last over water on its way there (`0x4f3a70`); with no driver, or no
/// way, it is let go. Once every vehicle held is full, those held in
/// none are let go, and it is done.
pub(crate) fn load(world: &mut World, tribe: Tribe, index: usize, model: u8) -> bool {
    let held = index as u8 + 1;
    let people = tasks::people_of(world, tribe);
    let mut next = 0;
    let (mut full, mut count) = (0, 0);
    for vehicle in held_vehicles(world, tribe, index) {
        count += 1;
        if crate::drive::at_rest(world, vehicle) {
            let (by, _) = crate::vehicles::place_by(world, vehicle);
            let aboard = world
                .things
                .get(vehicle)
                .and_then(|thing| thing.vehicle)
                .map(|record| record.aboard)
                .unwrap_or_default();
            for id in aboard.into_iter().flatten() {
                if !held_to(world, id, index) {
                    get_out(world, vehicle, Some(id), by);
                }
            }
            let got_in = world
                .things
                .get(vehicle)
                .and_then(|thing| thing.vehicle)
                .map_or(0, |record| record.got_in as i32);
            for _ in 0..(seats(model) - got_in).max(0) {
                while let Some(&id) = people.get(next) {
                    next += 1;
                    if !held_to(world, id, index) || boarding(world, id) {
                        continue;
                    }
                    let Some(person) = world.things.get(id).and_then(|thing| thing.person) else {
                        continue;
                    };
                    let send = match person.vehicle {
                        Some(other) => world
                            .things
                            .get(other)
                            .and_then(|thing| thing.vehicle)
                            .is_some_and(|record| record.task != held),
                        None => person.state != State(23),
                    };
                    if send {
                        send_into(world, id, vehicle);
                        break;
                    }
                }
            }
        } else {
            match driver(world, vehicle) {
                Some(driver) => {
                    let home = crate::to_build::middle(&world.tribes[tribe.index()].computer);
                    let to = if model != 1 {
                        Some(home)
                    } else if tasks::way_to(world, driver, home) {
                        crate::to_sail::after_last_afloat(world)
                    } else {
                        None
                    };
                    match to {
                        Some(to) => {
                            let at = pop_world::WorldPos::new((to & 0xfe) << 8, to & 0xfe00);
                            send_to(world, driver, at);
                        }
                        None => hold_vehicle(world, vehicle, 0),
                    }
                }
                None => hold_vehicle(world, vehicle, 0),
            }
        }
        let got_in = world
            .things
            .get(vehicle)
            .and_then(|thing| thing.vehicle)
            .map_or(0, |record| record.got_in as i32);
        if seats(model) == got_in {
            full += 1;
        }
    }
    if full != count {
        return false;
    }
    for id in people {
        let in_none = world
            .things
            .get(id)
            .and_then(|thing| thing.person)
            .is_some_and(|person| person.vehicle.is_none());
        if held_to(world, id, index) && in_none {
            hold(world, id, 0);
        }
    }
    true
}

/// Waits for those held to get in (`0x4d21e0`): the first held in no
/// vehicle that may no longer be waited for is let go, to rest where it
/// stands in its default state; one not under orders to get in has it
/// load again. With nobody held left out, or once it has waited past
/// [`LONG_ENOUGH`], those held in no vehicle are let go and it is done.
pub(crate) fn wait_for_boarding(
    world: &mut World,
    tribe: Tribe,
    index: usize,
    time: i32,
    again: u16,
) -> bool {
    let people = tasks::people_of(world, tribe);
    let outside = people.iter().copied().find(|&id| {
        held_to(world, id, index)
            && world
                .things
                .get(id)
                .and_then(|thing| thing.person)
                .is_some_and(|person| person.vehicle.is_none())
    });
    if let Some(id) = outside {
        if past_waiting(world, id) {
            hold(world, id, 0);
            crate::to_war::let_go(world, id, None, id, true);
        } else if !boarding(world, id) {
            task_mut(world, tribe, index).stage = again;
        }
        if time <= LONG_ENOUGH {
            return false;
        }
    }
    for id in people {
        let in_none = world
            .things
            .get(id)
            .and_then(|thing| thing.person)
            .is_some_and(|person| person.vehicle.is_none());
        if held_to(world, id, index) && in_none {
            hold(world, id, 0);
        }
    }
    true
}

/// The nine half cells about one, the first itself and the rest round
/// it two each way, for a vehicle of a model to go to (`0x4cec10`): for
/// a boat, none if that one was not sea all over when last set up, and
/// of the rest those where a vehicle may not land are -1, as for a
/// balloon (model 3) are those it may not land in.
pub(crate) fn about(world: &World, at: u16, model: u8) -> Option<[i32; 9]> {
    let (x, z) = (at as u8, (at >> 8) as u8);
    let half = |dx: i8, dz: i8| {
        ((z.wrapping_add(dz as u8) as u16) << 8 | x.wrapping_add(dx as u8) as u16) as i32
    };
    let mut list = [
        at as i32,
        half(-2, -2),
        half(0, -2),
        half(2, -2),
        half(2, 0),
        half(2, 2),
        half(0, 2),
        half(-2, 2),
        half(-2, 0),
    ];
    if model == 1 {
        if !world.land.is_set_up_sea((x >> 1) as i32, (z >> 1) as i32) {
            return None;
        }
        for place in &mut list {
            let cell = *place as u16;
            let (cx, cz) = ((cell as u8 >> 1) as i32, ((cell >> 8) as u8 >> 1) as i32);
            if !crate::drive::lands_at(world, ThingId(0), cx, cz) {
                *place = -1;
            }
        }
    }
    if model == 3 {
        for place in &mut list {
            let cell = *place as u16;
            let (cx, cz) = ((cell as u8 >> 1) as i32, ((cell >> 8) as u8 >> 1) as i32);
            if !crate::drive::balloon_lands_at(world, cx, cz) {
                *place = -1;
            }
        }
    }
    Some(list)
}

/// Stage `0xd`: the drivers of the vehicles held are sent to the half
/// cells about the marker, one after another of those a vehicle may land
/// in; with none, it is on to the fight.
fn to_marker(world: &mut World, tribe: Tribe, index: usize) {
    let task = *task_mut(world, tribe, index);
    let model = task.u8_at(aboard::MODEL);
    let by = task.i16_at(field::BY) as u16;
    let Some(list) = about(world, by, model) else {
        let task = task_mut(world, tribe, index);
        task.set_i16(field::BY, -1);
        task.stage = stage::FIGHT;
        return;
    };
    let mut at = 0;
    for vehicle in held_vehicles(world, tribe, index) {
        let Some(driver) = driver(world, vehicle) else {
            continue;
        };
        let cell = list[at] as u16 & 0xfefe;
        at += 1;
        send_to(world, driver, tasks::middle_of(cell));
        while at <= 8 && list[at] == -1 {
            at += 1;
        }
        if at == 9 {
            at = 0;
        }
    }
    let task = task_mut(world, tribe, index);
    task.set_i16(field::BY, -1);
    task.stage = stage::AT_MARKER;
    task.set_i32(field::TIME, 0);
}

/// Stage `0xe`: once the drivers of the vehicles held are all at ease,
/// or after [`LONG_ENOUGH`], those in balloons get out where the task
/// says so (all but drivers kept aboard), and it is on to the fight.
fn at_marker(world: &mut World, tribe: Tribe, index: usize) {
    add_time(world, tribe, index);
    let vehicles = held_vehicles(world, tribe, index);
    let all = vehicles
        .iter()
        .all(|&vehicle| driver(world, vehicle).is_none_or(|driver| at_ease(world, driver)));
    let task = *task_mut(world, tribe, index);
    if !all && task.i32_at(field::TIME) <= LONG_ENOUGH {
        return;
    }
    if task.u8_at(aboard::ALL_OUT) != 0 && task.u8_at(aboard::MODEL) == 3 {
        let keeps_driver = task.u8_at(aboard::KEEPS_DRIVER) != 0;
        for vehicle in vehicles {
            let (by, _) = crate::vehicles::place_by(world, vehicle);
            let aboard = world
                .things
                .get(vehicle)
                .and_then(|thing| thing.vehicle)
                .map(|record| record.aboard)
                .unwrap_or_default();
            for id in aboard.into_iter().flatten() {
                let stays = world
                    .things
                    .get(id)
                    .and_then(|thing| thing.person)
                    .is_some_and(|person| person.stays_aboard);
                if !keeps_driver || !stays {
                    get_out(world, vehicle, Some(id), by);
                    shun_vehicles(world, id);
                }
            }
        }
    }
    task_mut(world, tribe, index).stage = stage::FIGHT;
}

/// Those kept aboard to drive (stage `0x11`, in `0x4ce2c0`): one at ease
/// alone in its vehicle is sent with it to one of the half cells about
/// the place its vehicles are brought back to, the next after those
/// sent before, and it and the vehicle are let go.
pub(crate) fn send_driver_home(world: &mut World, tribe: Tribe, index: usize, id: ThingId) {
    let Some(vehicle) = world.things.get(id).and_then(|thing| thing.person?.vehicle) else {
        return;
    };
    if !at_ease(world, id)
        || !world
            .things
            .get(vehicle)
            .and_then(|thing| thing.vehicle)
            .is_some_and(|record| record.got_in == 1)
    {
        return;
    }
    let task = *task_mut(world, tribe, index);
    let home = task.i16_at(aboard::HOME) as u16;
    let Some(list) = about(world, home, task.u8_at(aboard::MODEL)) else {
        return;
    };
    let mut sent = task.u8_at(aboard::SENT_HOME);
    let mut at = 0;
    while sent != 0 && at <= 8 {
        if list[at] != -1 {
            sent -= 1;
        }
        at += 1;
    }
    if at == 9 {
        at = 0;
    }
    while at <= 8 && list[at] == -1 {
        at += 1;
    }
    if at == 9 {
        at = 0;
    }
    send_to(world, id, tasks::middle_of(list[at] as u16 & 0xfefe));
    let task = task_mut(world, tribe, index);
    task.set_u8(
        aboard::SENT_HOME,
        task.u8_at(aboard::SENT_HOME).wrapping_add(1),
    );
    hold(world, id, 0);
    hold_vehicle(world, vehicle, 0);
}
