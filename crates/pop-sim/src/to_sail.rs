//! A task of kind `0x13` (`0x4caac0`): one of the tribe's boats, its
//! driver at ease aboard, is sent home: towards the middle of the
//! tribe's land, as near as it gets over the water, or else out from the
//! tribe's boat hut. Its record keeps where it goes (`0x12`), the
//! vehicle (`0x16`), the driver (`0x18`), a cell of the sea to go by on
//! the way (`0x1e`, with `0x20`), whether those aboard are to get out
//! there (`0x21`), and whether the vehicle is to be marked as sent once
//! the driver goes (`0x23`). A balloon, or a boat whose way home is all
//! over land, already home has those aboard told to get out (stages 8
//! to 11, order kind `0x17`).

use pop_world::{Order, State, ThingClass, ThingId, Tribe, VehicleKind, World};

use crate::{people, tasks, to_build, to_war, to_war_aboard};

mod stage {
    pub const BEGIN: u16 = 0;
    pub const LOOKING: u16 = 2;
    pub const PLACE: u16 = 3;
    pub const WAITING: u16 = 4;
    pub const GATHERING: u16 = 5;
    pub const GATHERED: u16 = 6;
    pub const SENDING: u16 = 7;
    pub const SPARE: u16 = 8;
    pub const CALLING_OUT: u16 = 9;
    pub const CALLED_OUT: u16 = 0xa;
    pub const GETTING_OUT: u16 = 0xb;
    pub const DONE: u16 = 0xc;
}

mod field {
    pub const TO: usize = 0x12;
    pub const VEHICLE: usize = 0x16;
    pub const DRIVER: usize = 0x18;
    pub const BY: usize = 0x1e;
    pub const GOES_BY: usize = 0x20;
    pub const LEAVES: usize = 0x21;
    pub const MARKS: usize = 0x23;
}

/// Bit 2 of a task's flags: it is to be given up.
const GIVEN_UP: u32 = 2;

/// How long the player waits after a task has gathered its people.
const AFTER_GATHERING: u8 = 20;

/// The vehicle's flag that it has been sent (`0x200` of `0x92`).
const SENT: u32 = pop_world::vehicle::flag::SENT;

/// The bit of the vehicle's flags that a tribe's task has it
/// (`1 << (tribe + 3)`).
fn taken(tribe: Tribe) -> u32 {
    1 << (tribe.index() + 3)
}

/// The attribute that says how many boats the player keeps by it.
const KEPT_BOATS: usize = 0x25;

/// And how many balloons.
const KEPT_BALLOONS: usize = 0x26;

/// How near its place, squared, a balloon is not sent there.
const NEAR: i64 = 0x190_0000;

fn task_mut(world: &mut World, tribe: Tribe, index: usize) -> &mut pop_world::computer::Task {
    &mut world.tribes[tribe.index()].computer.tasks[index]
}

/// A vehicle by its number, if it is still there.
fn vehicle(world: &World, id: i16) -> Option<ThingId> {
    let id = ThingId(id as u16 as u32);
    let thing = world.things.get(id).filter(|_| id.0 != 0)?;
    matches!(thing.class, ThingClass::Vehicle(_)).then_some(id)
}

/// Who drives a vehicle (its first seat, `0x7a`).
fn driver(world: &World, vehicle: ThingId) -> Option<ThingId> {
    let id = world.things.get(vehicle)?.vehicle?.aboard[0]?;
    world.things.get(id).map(|thing| thing.id)
}

/// Whether a person is at ease (flag 8 of the state's row).
fn at_ease(world: &World, id: ThingId) -> bool {
    world
        .things
        .get(id)
        .and_then(|thing| thing.person)
        .is_some_and(|person| person.state.looks_up())
}

/// Whether a vehicle is at rest by the tribe's own land (`0x4f3b20`):
/// any of the eight cells round its own the tribe may build on. A
/// balloon must besides be on land, over no building and no tree.
pub(crate) fn home(world: &World, tribe: Tribe, id: ThingId) -> bool {
    if !crate::drive::at_rest(world, id) {
        return false;
    }
    let Some(thing) = world.things.get(id) else {
        return false;
    };
    let (cx, cz) = thing.pos.cell();
    let (cx, cz) = (cx as i32, cz as i32);
    if thing.class == ThingClass::Vehicle(VehicleKind::Balloon)
        && (!world.land.is_all_land(cx, cz)
            || world.land.standing(cx, cz)
            || world.filled(cx, cz))
    {
        return false;
    }
    let bit = 1 << tribe.index();
    [
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
    ]
    .into_iter()
    .any(|(dx, dz)| {
        world
            .land
            .builders((cx + dx).rem_euclid(128), (cz + dz).rem_euclid(128))
            & bit
            != 0
    })
}

/// The first of the tribe's vehicles driven by one of its people at
/// ease that has been got into, is not marked as sent, nor kept, and is
/// not at rest by its own land (`0x4f92b0`), by its people in turn.
pub(crate) fn to_send(world: &World, tribe: Tribe) -> Option<ThingId> {
    tasks::people_of(world, tribe).into_iter().find_map(|id| {
        let vehicle = world.things.get(id)?.person?.vehicle?;
        let record = world.things.get(vehicle)?.vehicle?;
        (at_ease(world, id)
            && record.task == 0
            && record.kept == 0
            && record.aboard[0] == Some(id)
            && record.got_in >= 1
            && record.flags & SENT == 0
            && !home(world, tribe, vehicle))
        .then_some(vehicle)
    })
}

/// How many of the tribe's vehicles are ready to be used (`0x4f2340`):
/// sent home and at rest, or at rest by its own land, and either not got
/// into or driven by one of its people at ease and not held to a task.
/// Nor held to a task (`0xa2`), nor kept (`0xa3`).
pub(crate) fn ready(world: &World, tribe: Tribe) -> i32 {
    world
        .things
        .iter()
        .filter(|thing| matches!(thing.class, ThingClass::Vehicle(_)) && thing.tribe == Some(tribe))
        .filter(|thing| {
            let Some(record) = thing.vehicle else {
                return false;
            };
            let placed = (record.flags & SENT != 0 && crate::drive::at_rest(world, thing.id))
                || home(world, tribe, thing.id);
            placed
                && record.task == 0
                && record.kept == 0
                && (record.got_in == 0
                    || driver(world, thing.id).is_some_and(|driver| {
                        at_ease(world, driver)
                            && world
                                .things
                                .get(driver)
                                .and_then(|thing| thing.person)
                                .is_some_and(|person| person.held == 0)
                    }))
        })
        .count() as i32
}

/// Every 16 turns (when twice the tribe's index, the turn and 3 make a
/// multiple of 16, in `0x4615f0`), with a task of this kind wanted and
/// one free, one is made at once for the first boat to send, at the stage
/// of working out where it goes.
pub(crate) fn now_and_then(world: &mut World, tribe: Tribe) {
    if (tribe.index() as u64 * 2 + world.tick + 3) & 0xf != 0
        || !crate::ideas::wants(world, tribe, 0x13)
    {
        return;
    }
    let Some(slot) = crate::ideas::free_task(&world.tribes[tribe.index()].computer) else {
        return;
    };
    let Some(found) = to_send(world, tribe) else {
        return;
    };
    let task = task_mut(world, tribe, slot);
    tasks::begin(task, 0x13, [0, 0, 0], stage::PLACE);
    task.set_i16(field::DRIVER, 0);
    task.set_i16(field::VEHICLE, found.0 as i16);
}

/// How many vehicles of a kind have been got into and have one of the
/// tribe's people at ease driving (`0x4f77e0`).
fn driven(world: &World, tribe: Tribe, kind: VehicleKind) -> i32 {
    world
        .things
        .iter()
        .filter(|thing| {
            thing.class == ThingClass::Vehicle(kind)
                && thing.vehicle.is_some_and(|record| record.got_in != 0)
                && driver(world, thing.id).is_some_and(|driver| {
                    world.things.get(driver).and_then(|thing| thing.tribe) == Some(tribe)
                        && at_ease(world, driver)
                })
        })
        .count() as i32
}

/// The first cell of the sea, as last set up, in the square of half
/// cells `reach` cells either side of one, row by row along x
/// (`0x4f2d40`).
pub(crate) fn sea_near(world: &World, at: u16, reach: i32) -> Option<u16> {
    let (x, z) = (at as u8, (at >> 8) as u8);
    let first = (
        x.wrapping_sub((reach * 2) as u8),
        z.wrapping_sub((reach * 2) as u8),
    );
    for row in 0..=2 * reach {
        for column in 0..=2 * reach {
            let x = first.0.wrapping_add((column * 2) as u8);
            let z = first.1.wrapping_add((row * 2) as u8);
            if world.land.is_set_up_sea((x >> 1) as i32, (z >> 1) as i32) {
                return Some((z as u16) << 8 | x as u16);
            }
        }
    }
    None
}

/// The task's step.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    if task.flags & GIVEN_UP != 0 {
        tasks::let_go_task(world, tribe, index);
        tasks::end(task_mut(world, tribe, index));
        return;
    }
    let sent = vehicle(world, task.i16_at(field::VEHICLE));
    match task.stage {
        stage::BEGIN | stage::LOOKING => {
            let found = to_send(world, tribe);
            let task = task_mut(world, tribe, index);
            task.set_i16(field::DRIVER, 0);
            task.set_i16(field::VEHICLE, 0);
            match found {
                Some(found) => {
                    task.set_i16(field::VEHICLE, found.0 as i16);
                    task.stage = stage::PLACE;
                }
                None => task.stage = stage::DONE,
            }
        }
        stage::PLACE => place(world, tribe, index, sent),
        stage::WAITING => {
            let computer = &mut world.tribes[tribe.index()].computer;
            if tasks::gather(computer, index) {
                computer.tasks[index].stage = stage::GATHERING;
            }
        }
        stage::GATHERING => {
            let Some(sent) = sent else {
                task_mut(world, tribe, index).stage = stage::LOOKING;
                return;
            };
            match driver(world, sent).filter(|&driver| at_ease(world, driver)) {
                Some(driver) => {
                    task_mut(world, tribe, index).set_i16(field::DRIVER, driver.0 as i16);
                    if let Some(mut thing) = world.things.get(driver).cloned() {
                        if !thing
                            .person
                            .is_some_and(|person| people::past_saving(person.state))
                        {
                            people::enter(world, &mut thing, State::TO_TASK);
                        }
                        world.things.put_back(thing);
                    }
                    let computer = &mut world.tribes[tribe.index()].computer;
                    computer.tasks[index].stage = stage::GATHERED;
                    computer.gathered_wait = AFTER_GATHERING;
                }
                None => {
                    mark(world, sent, taken(tribe));
                    task_mut(world, tribe, index).stage = stage::LOOKING;
                }
            }
        }
        stage::GATHERED => task_mut(world, tribe, index).stage = stage::SENDING,
        stage::SENDING => {
            let mut orders = Vec::new();
            if task.u8_at(field::GOES_BY) != 0 {
                orders.push(Order::Walk(tasks::place(task.i16_at(field::BY) as u16)));
            }
            orders.push(Order::Walk(tasks::place(task.i16_at(field::TO) as u16)));
            if task.u8_at(field::LEAVES) != 0 {
                let middle = to_build::middle(&world.tribes[tribe.index()].computer);
                orders.push(Order::GetOut(tasks::place(middle)));
            }
            tasks::send(world, tribe, &orders, None);
            tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
            tasks::let_go(world, tribe, None);
            task_mut(world, tribe, index).stage = stage::DONE;
            if let Some(sent) = sent
                && task.u8_at(field::MARKS) != 0
            {
                mark(world, sent, SENT);
            }
        }
        stage::SPARE => spare(world, tribe, index, sent),
        stage::CALLING_OUT => {
            let Some(sent) = sent else {
                task_mut(world, tribe, index).stage = stage::LOOKING;
                return;
            };
            let aboard = world
                .things
                .get(sent)
                .and_then(|thing| thing.vehicle)
                .map(|record| record.aboard);
            for id in aboard.into_iter().flatten().flatten() {
                to_war::to_wait(world, id);
            }
            task_mut(world, tribe, index).stage = stage::CALLED_OUT;
        }
        stage::CALLED_OUT => task_mut(world, tribe, index).stage = stage::GETTING_OUT,
        stage::GETTING_OUT => {
            let middle = to_build::middle(&world.tribes[tribe.index()].computer);
            tasks::send(world, tribe, &[Order::GetOut(tasks::place(middle))], None);
            tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
            tasks::let_go(world, tribe, None);
            task_mut(world, tribe, index).stage = stage::LOOKING;
        }
        stage::DONE => {
            // No vehicle is any longer the tribe's task's (`0x4f7660`).
            let bit = taken(tribe);
            for thing in world.things.iter_mut() {
                if let Some(record) = thing.vehicle.as_mut() {
                    record.flags &= !bit;
                }
            }
            tasks::let_go_task(world, tribe, index);
            tasks::end(task_mut(world, tribe, index));
        }
        _ => task_mut(world, tribe, index).stage = stage::DONE,
    }
}

fn mark(world: &mut World, vehicle: ThingId, bits: u32) {
    if let Some(record) = world
        .things
        .get_mut(vehicle)
        .and_then(|thing| thing.vehicle.as_mut())
    {
        record.flags |= bits;
    }
}

/// With more vehicles of its sort driven by its people at ease than the
/// player keeps, takes the flag to gather those aboard this one.
fn spare(world: &mut World, tribe: Tribe, index: usize, sent: Option<ThingId>) {
    let Some(kind) = sent.and_then(|sent| kind_of(world, sent)) else {
        task_mut(world, tribe, index).stage = stage::LOOKING;
        return;
    };
    let attribute = match kind {
        VehicleKind::Boat => KEPT_BOATS,
        VehicleKind::Balloon => KEPT_BALLOONS,
    };
    let kept = world.tribes[tribe.index()].computer.attributes[attribute] as i32;
    if driven(world, tribe, kind) <= kept {
        task_mut(world, tribe, index).stage = stage::LOOKING;
        return;
    }
    let computer = &mut world.tribes[tribe.index()].computer;
    if tasks::gather(computer, index) {
        computer.tasks[index].stage = stage::CALLING_OUT;
        computer.gathered_wait = AFTER_GATHERING;
    }
}

fn kind_of(world: &World, id: ThingId) -> Option<VehicleKind> {
    match world.things.get(id)?.class {
        ThingClass::Vehicle(kind) => Some(kind),
        _ => None,
    }
}

/// Where a balloon goes: the middle of the tribe's land, or the first
/// half cell about it a balloon may land in. Within ten cells of there
/// and at home, it is done with, and those aboard may be told to get
/// out; otherwise its driver is sent, to get out there if the player
/// has balloons to spare.
fn place_balloon(world: &mut World, tribe: Tribe, index: usize, sent: ThingId) {
    let kept = world.tribes[tribe.index()].computer.attributes[KEPT_BALLOONS] as i32;
    let leaves = kept < driven(world, tribe, VehicleKind::Balloon);
    let middle = to_build::middle(&world.tribes[tribe.index()].computer);
    let to = to_war_aboard::about(world, middle, 3)
        .and_then(|list| list.into_iter().find(|&place| place != -1))
        .map_or(middle, |place| place as u16);
    let near = world.things.get(sent).is_some_and(|thing| {
        let (dx, dz) = thing.pos.delta_to(tasks::middle_of(to & 0xfefe));
        (dx as i64).pow(2) + (dz as i64).pow(2) <= NEAR
    });
    {
        let task = task_mut(world, tribe, index);
        task.set_u8(field::LEAVES, leaves as u8);
        task.set_i16(field::TO, to as i16);
        task.stage = stage::WAITING;
    }
    if near && home(world, tribe, sent) {
        mark(world, sent, SENT | taken(tribe));
        let aboard = got_into(world, sent);
        task_mut(world, tribe, index).stage = if aboard { stage::SPARE } else { stage::LOOKING };
    }
}

fn got_into(world: &World, id: ThingId) -> bool {
    world
        .things
        .get(id)
        .and_then(|thing| thing.vehicle)
        .is_some_and(|record| record.got_in != 0)
}

/// Works out where the boat goes. Not at rest at the shore, with a way
/// from its driver to the middle of the tribe's land: the place after the
/// last over water on that way, or that last one itself. With none over
/// water, the way home is over land, not ported. With more boats driven
/// by its people at ease than the player keeps by it, the middle of the
/// land itself; otherwise a cell of the sea near the place is gone by on
/// the way, if there is one. At rest, or with no way: out from the first
/// of its boat huts, three cells the way it faces and up to two more
/// while they are sea, or with none the middle of the land.
fn place(world: &mut World, tribe: Tribe, index: usize, sent: Option<ThingId>) {
    let Some(sent) = sent else {
        task_mut(world, tribe, index).stage = stage::LOOKING;
        return;
    };
    {
        let task = task_mut(world, tribe, index);
        task.set_u8(field::GOES_BY, 0);
        task.set_u8(field::MARKS, 0);
    }
    if kind_of(world, sent) == Some(VehicleKind::Balloon) {
        place_balloon(world, tribe, index, sent);
        return;
    }
    task_mut(world, tribe, index).set_u8(field::LEAVES, 0);
    let Some(driver) = driver(world, sent) else {
        task_mut(world, tribe, index).stage = stage::LOOKING;
        return;
    };
    let middle = to_build::middle(&world.tribes[tribe.index()].computer);
    if !crate::drive::at_rest(world, sent) && tasks::way_to(world, driver, middle) {
        let to = after_last_afloat(world);
        let Some(to) = to else {
            // Home over land: it looks again for another, or with someone
            // aboard, those aboard may be told to get out.
            mark(world, sent, SENT | taken(tribe));
            let aboard = got_into(world, sent);
            let task = task_mut(world, tribe, index);
            task.set_u8(field::MARKS, 1);
            task.stage = if aboard { stage::SPARE } else { stage::LOOKING };
            return;
        };
        let kept = world.tribes[tribe.index()].computer.attributes[KEPT_BOATS] as i32;
        let crowded = kept < driven(world, tribe, VehicleKind::Boat);
        let by = if crowded {
            None
        } else {
            sea_near(world, to, 2)
        };
        let task = task_mut(world, tribe, index);
        task.set_u8(field::MARKS, 1);
        task.stage = stage::WAITING;
        if crowded {
            task.set_i16(field::TO, middle as i16);
            return;
        }
        task.set_i16(field::TO, to as i16);
        if let Some(by) = by {
            task.set_i16(field::BY, by as i16);
            task.set_u8(field::GOES_BY, 1);
        }
        return;
    }
    let to = by_boat_hut(world, tribe).unwrap_or(middle);
    let task = task_mut(world, tribe, index);
    task.set_i16(field::TO, to as i16);
    task.stage = stage::WAITING;
}

/// A half cell out from the first of the tribe's boat huts (`0x885`):
/// three cells the way it faces, and up to two more while they are sea.
pub(crate) fn by_boat_hut(world: &World, tribe: Tribe) -> Option<u16> {
    let hut = crate::ideas::buildings_of(world, tribe)
        .into_iter()
        .find(|thing| thing.class == ThingClass::Building(pop_world::BuildingKind::BoatHut))
        .map(|thing| (thing.angle, thing.building.map(|record| record.corner)));
    let (angle, Some(corner)) = hut? else {
        return None;
    };
    let (x, z) = ((corner.x >> 8) as u8 & 0xfe, (corner.z >> 8) as u8 & 0xfe);
    let (mut x, mut z) = (x, z);
    let (dx, dz): (i8, i8) = match angle / 512 {
        0 => {
            z = z.wrapping_add(6);
            (0, 2)
        }
        1 => {
            x = x.wrapping_add(6);
            (2, 0)
        }
        2 => {
            z = z.wrapping_sub(6);
            (0, -2)
        }
        3 => {
            x = x.wrapping_sub(6);
            (-2, 2)
        }
        _ => (0, 0),
    };
    let mut to = (z as u16) << 8 | x as u16;
    for _ in 0..2 {
        x = x.wrapping_add(dx as u8);
        z = z.wrapping_add(dz as u8);
        if !world.land.is_set_up_sea((x >> 1) as i32, (z >> 1) as i32) {
            break;
        }
        to = (z as u16) << 8 | x as u16;
    }
    Some(to)
}

/// Of the route made last, the place after the last over water, or that
/// last one itself if it ends the route; none with no place over water.
pub(crate) fn after_last_afloat(world: &World) -> Option<u16> {
    let route = world.routes.get(world.routes.last_made)?;
    let last = (0..route.places.len())
        .rev()
        .find(|&at| route.afloat & 1 << at != 0)?;
    let place = route.places[(last + 1).min(route.places.len() - 1)];
    Some((place.z as u16) << 8 | place.x as u16)
}
