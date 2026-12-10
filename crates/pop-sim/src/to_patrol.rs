//! A task of kind `0x1b` (`0x4cf970`), which a computer player's script
//! makes (command `0x49`): boats or balloons are manned with
//! firewarriors and sent round four markers.

use pop_world::{Order, PersonKind, State, ThingId, Tribe, World};

use crate::to_war_aboard as aboard;
use crate::{people, tasks};

pub(crate) const KIND: u8 = 0x1b;

mod stage {
    pub const BEGIN: u16 = 0;
    pub const VEHICLES: u16 = 2;
    pub const GATHERING: u16 = 3;
    pub const PICKING: u16 = 4;
    pub const LOADING: u16 = 5;
    pub const BOARDING: u16 = 6;
    pub const ABOARD: u16 = 7;
    pub const DRIVERS: u16 = 8;
    pub const SENDING: u16 = 9;
    pub const OVER: u16 = 0xa;
    /// With too few vehicles of the model, it stays here for good.
    pub const STUCK: u16 = 0x12;
}

mod field {
    /// How long it has waited for them to get in.
    pub const TIME: usize = 0x00;
    /// How many it holds.
    pub const GATHERED: usize = 0x08;
    /// How many it is to take.
    pub const COUNT: usize = 0x10;
    /// How many vehicles it needs.
    pub const NEEDED: usize = 0x19;
    /// The model of its vehicles.
    pub const MODEL: usize = 0x1d;
    /// The four markers, `0xff` for none.
    pub const MARKERS: usize = 0x23;
}

/// How long the player waits once it has its people.
const AFTER_GATHERING: u8 = 20;

/// Puts the tribe's first task not in use to patrol with so many people
/// in vehicles of a model round the markers given (`0x4e6880`); with none
/// free, nothing comes of it.
pub(crate) fn make(world: &mut World, tribe: Tribe, count: i32, markers: [i32; 4], model: u8) {
    let computer = &mut world.tribes[tribe.index()].computer;
    let Some(task) = computer.tasks.iter_mut().find(|task| !task.in_use()) else {
        return;
    };
    tasks::begin(task, KIND, [0, count as u32, 0], stage::BEGIN);
    for (at, marker) in markers.into_iter().enumerate() {
        task.set_u8(field::MARKERS + at, marker as u8);
    }
    task.set_u8(field::MODEL, model);
}

fn set_stage(world: &mut World, tribe: Tribe, index: usize, stage: u16) {
    world.tribes[tribe.index()].computer.tasks[index].stage = stage;
}

/// A step of the task. With vehicles enough of the model, it takes as
/// many as seat the count, picks its firewarriors, has them get in, and
/// sends the drivers walking from marker to marker; then everyone and
/// every vehicle is let go.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let model = task.u8_at(field::MODEL);
    match task.stage {
        stage::BEGIN => begin(world, tribe, index),
        stage::VEHICLES => take_vehicles(world, tribe, index),
        stage::GATHERING => {
            if tasks::gather(&mut world.tribes[tribe.index()].computer, index) {
                set_stage(world, tribe, index, stage::PICKING);
            }
        }
        stage::PICKING => picking(world, tribe, index),
        stage::LOADING | stage::BOARDING => {
            let in_use = crate::to_war::in_use(world, tribe);
            let now = &mut world.tribes[tribe.index()].computer.tasks[index];
            let time = now.i32_at(field::TIME).wrapping_add(in_use);
            now.set_i32(field::TIME, time);
            if task.stage == stage::LOADING {
                let next = match aboard::load(world, tribe, index, model) {
                    true => stage::ABOARD,
                    false => stage::BOARDING,
                };
                set_stage(world, tribe, index, next);
            } else if aboard::wait_for_boarding(world, tribe, index, time, stage::LOADING) {
                set_stage(world, tribe, index, stage::ABOARD);
            }
        }
        stage::ABOARD => {
            if tasks::gather(&mut world.tribes[tribe.index()].computer, index) {
                set_stage(world, tribe, index, stage::DRIVERS);
            }
        }
        stage::DRIVERS => {
            for vehicle in aboard::held_vehicles(world, tribe, index) {
                let Some(driver) = aboard::driver(world, vehicle) else {
                    continue;
                };
                wait(world, driver);
            }
            set_stage(world, tribe, index, stage::SENDING);
        }
        stage::SENDING => {
            let walks: Vec<Order> = (0..4)
                .map(|at| task.u8_at(field::MARKERS + at))
                .filter(|&marker| marker != 0xff)
                .map(|marker| Order::Walk(tasks::place(tasks::marker(world, marker as i16))))
                .collect();
            tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
            tasks::send(world, tribe, &walks, None);
            tasks::let_go(world, tribe, None);
            set_stage(world, tribe, index, stage::OVER);
        }
        stage::OVER => {
            release(world, tribe, index);
            tasks::let_go_task(world, tribe, index);
            tasks::end(&mut world.tribes[tribe.index()].computer.tasks[index]);
        }
        _ => {}
    }
}

fn begin(world: &mut World, tribe: Tribe, index: usize) {
    let task = &mut world.tribes[tribe.index()].computer.tasks[index];
    let model = task.u8_at(field::MODEL);
    let count = task.made_with[1] as u16 as i32;
    let seats = aboard::seats(model);
    if seats == 0 {
        task.stage = stage::STUCK;
        return;
    }
    task.set_i16(field::COUNT, count as i16);
    let needed = (count + seats - 1) / seats;
    task.set_u8(field::NEEDED, needed as u8);
    let enough = (needed as u8 as i32) <= aboard::vehicles_of(world, tribe, model);
    let task = &mut world.tribes[tribe.index()].computer.tasks[index];
    task.stage = if enough {
        stage::VEHICLES
    } else {
        stage::STUCK
    };
}

/// A firewarrior at ease.
fn ready_to_fire(world: &World, id: ThingId) -> bool {
    world.things.get(id).is_some_and(|thing| {
        thing.class == pop_world::ThingClass::Person(PersonKind::Firewarrior)
    }) && aboard::at_ease(world, id)
}

fn riders(world: &World, vehicle: ThingId) -> Vec<ThingId> {
    world
        .things
        .get(vehicle)
        .and_then(|thing| thing.vehicle)
        .map(|record| record.aboard.into_iter().flatten().collect())
        .unwrap_or_default()
}

/// Takes the vehicles it needs (stage 2). First every one with only
/// firewarriors at ease aboard, with them. Then, by the list of things,
/// of those at rest and sent home or by the tribe's land: an empty one,
/// or one whose driver is at ease and not held, out of which all but
/// firewarriors at ease get. Or else one elsewhere with half the count or
/// more of firewarriors at ease aboard, and nobody else busy, which is
/// then all it takes. With too few, it is over.
fn take_vehicles(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let model = task.u8_at(field::MODEL);
    let needed = task.u8_at(field::NEEDED) as i32;
    let mut count = task.i16_at(field::COUNT) as u16 as i32;
    let held = index as u8 + 1;
    let mut taken = 0;
    let free = |world: &World, id: ThingId| {
        world
            .things
            .get(id)
            .and_then(|thing| thing.vehicle)
            .filter(|record| record.task == 0 && record.kept == 0)
    };
    for vehicle in aboard::vehicles(world, tribe, model) {
        if taken >= needed {
            break;
        }
        if free(world, vehicle).is_none_or(|record| record.got_in == 0) {
            continue;
        }
        let riders = riders(world, vehicle);
        if riders
            .iter()
            .all(|&id| !aboard::held_to(world, id, index) && ready_to_fire(world, id))
        {
            aboard::hold_vehicle(world, vehicle, held);
            taken += 1;
            for id in riders {
                aboard::hold(world, id, held);
            }
        }
    }
    for vehicle in aboard::vehicles(world, tribe, model) {
        if taken >= needed {
            break;
        }
        let Some(record) = world.things.get(vehicle).and_then(|thing| thing.vehicle) else {
            continue;
        };
        if record.kept != 0 {
            continue;
        }
        let sent = record.flags & pop_world::vehicle::flag::SENT != 0;
        let ready = (sent && crate::drive::at_rest(world, vehicle))
            || crate::to_sail::home(world, tribe, vehicle);
        if record.task != 0 {
            continue;
        }
        if ready {
            if record.got_in != 0 {
                let may = aboard::driver(world, vehicle).is_some_and(|driver| {
                    aboard::at_ease(world, driver)
                        && world
                            .things
                            .get(driver)
                            .and_then(|thing| thing.person)
                            .is_some_and(|person| person.held == 0)
                });
                if !may {
                    continue;
                }
                aboard::hold_vehicle(world, vehicle, held);
                taken += 1;
                keep_firewarriors(world, vehicle, index);
            } else {
                aboard::hold_vehicle(world, vehicle, held);
                taken += 1;
            }
        } else if record.got_in != 0 {
            let riders = riders(world, vehicle);
            let all_at_ease = riders.iter().all(|&id| aboard::at_ease(world, id));
            let firewarriors = riders
                .iter()
                .filter(|&&id| ready_to_fire(world, id))
                .count() as i32;
            if all_at_ease && count >> 1 <= firewarriors {
                aboard::hold_vehicle(world, vehicle, held);
                count = riders.len() as i32;
                for id in riders {
                    aboard::hold(world, id, held);
                }
                taken = needed;
            }
        }
    }
    let now = &mut world.tribes[tribe.index()].computer.tasks[index];
    if taken < needed {
        now.stage = stage::OVER;
        return;
    }
    let most = aboard::seats(model) * taken;
    now.set_i16(field::COUNT, count.min(most) as i16);
    now.set_i16(field::GATHERED, 0);
    now.stage = stage::GATHERING;
}

/// Holds the firewarriors at ease aboard a vehicle and has the rest get
/// out.
fn keep_firewarriors(world: &mut World, vehicle: ThingId, index: usize) {
    let (by, _) = crate::vehicles::place_by(world, vehicle);
    loop {
        let mut others = false;
        for id in riders(world, vehicle) {
            if aboard::held_to(world, id, index) {
                continue;
            }
            if ready_to_fire(world, id) {
                aboard::hold(world, id, index as u8 + 1);
            } else {
                others = true;
            }
        }
        if !others || aboard::get_out(world, vehicle, None, by).is_none() {
            break;
        }
    }
}

/// Has one wait for the task (state 14), unless past saving.
fn wait(world: &mut World, id: ThingId) {
    let Some(mut thing) = world.things.get(id).cloned() else {
        return;
    };
    if thing
        .person
        .is_some_and(|person| !people::past_saving(person.state))
    {
        people::enter(world, &mut thing, State::TO_TASK);
        world.things.put_back(thing);
    }
}

/// Picks its people (stage 4): those already held, and then, short of the
/// count, more firewarriors near the middle of the land, guarding,
/// building or not. With nobody it is over.
fn picking(world: &mut World, tribe: Tribe, index: usize) {
    let middle = crate::to_build::middle(&world.tribes[tribe.index()].computer);
    let count =
        world.tribes[tribe.index()].computer.tasks[index].i16_at(field::COUNT) as u16 as i32;
    let held = index as u8 + 1;
    let mut gathered = 0;
    for id in tasks::people_of(world, tribe) {
        if aboard::held_to(world, id, index) {
            wait(world, id);
            gathered += 1;
        }
    }
    if count > gathered {
        let how =
            tasks::picking::GUARDING | tasks::picking::BUILDING | tasks::picking::NOT_IN_TOWERS;
        let short = (count - gathered).min(u8::MAX as i32) as u8;
        let kind = PersonKind::Firewarrior;
        for id in tasks::pick(world, tribe, kind, middle, short, how, None) {
            aboard::hold(world, id, held);
            wait(world, id);
            gathered += 1;
        }
    }
    tasks::let_go_task(world, tribe, index);
    if gathered == 0 {
        release(world, tribe, index);
        set_stage(world, tribe, index, stage::OVER);
        return;
    }
    let computer = &mut world.tribes[tribe.index()].computer;
    computer.gathered_wait = AFTER_GATHERING;
    let task = &mut computer.tasks[index];
    task.set_i16(field::GATHERED, gathered as i16);
    task.set_i32(field::TIME, 0);
    task.stage = stage::LOADING;
}

/// Lets go of the people and vehicles it holds (`0x4f2520`, `0x4f24d0`).
fn release(world: &mut World, tribe: Tribe, index: usize) {
    for id in tasks::people_of(world, tribe) {
        if aboard::held_to(world, id, index) {
            aboard::hold(world, id, 0);
        }
    }
    for vehicle in aboard::held_vehicles(world, tribe, index) {
        aboard::hold_vehicle(world, vehicle, 0);
    }
}
