//! A task of kind `0x14` (`0x4cb400`): an attack the script orders
//! (command `0x1f`, `0x4e5fd0`). The player gathers people by the
//! shares of each kind its attributes give, sends them to the middle of
//! its land, and on to a marker, if it has one, and then to the place
//! it attacks: a marker's, or that of one of a tribe's buildings or
//! people. Once there it keeps them at whatever enemy is about, until
//! too few are left or it has been at it long enough, and sends those
//! left home.
//!
//! What the script is told of how it went is put in the variable whose
//! number the script last set (`0x5a8`, `0x48c650`): 0 made, 1 not
//! wanted, 2 no task free, 3 nothing to attack, 4 nobody gathered, 5
//! over, 7 come home from the fight, `0x33` lost on the way, `0x34`
//! called home.

use pop_world::computer::Task;
use pop_world::{Order, PersonKind, State, Thing, ThingClass, ThingId, Tribe, World};

use crate::{huts, people, tasks};

/// The kind of task.
pub(crate) const KIND: u8 = 0x14;

mod stage {
    pub const BEGIN: u16 = 0;
    pub const GATHERING: u16 = 2;
    pub const PICKING: u16 = 3;
    pub const GATHERED: u16 = 4;
    pub const TO_MIDDLE: u16 = 5;
    pub const MARCHING: u16 = 6;
    pub const ONWARD: u16 = 7;
    pub const TO_MARKER: u16 = 8;
    pub const TO_PLACE: u16 = 9;
    pub const ON_THE_WAY: u16 = 10;
    pub const REGATHERING: u16 = 0xb;
    pub const ON_AGAIN: u16 = 0xc;
    pub const TO_FIGHT: u16 = 0xe;
    pub const FIGHT: u16 = 0xf;
    pub const FIGHTING: u16 = 0x10;
    pub const SPELLS: u16 = 0xd;
    pub const AFTER_SHAMAN: u16 = 0x11;
    pub const SPELLS_OR_ON: u16 = 0x12;
    pub const SPREADING: u16 = 0x13;
    pub const SPELLS_ON: u16 = 0x14;
    pub const AT_MARKER: u16 = 0x15;
    pub const WAITING: u16 = 0x16;
    pub const OVER: u16 = 0x17;
}

/// Where in its record the task keeps what it keeps.
pub(crate) mod field {
    /// How long it has been on its way, by the tasks in use each step.
    pub const TIME: usize = 0x04;
    /// How many steps it has taken.
    pub const STEPS: usize = 0x08;
    /// How many it picked.
    pub const PICKED: usize = 0x0c;
    /// The marker's half cell to go by on the way, or -1.
    pub const BY: usize = 0x0e;
    /// The half cell it attacks.
    pub const AT: usize = 0x10;
    /// Where the first of them came near enough to it.
    pub const NEAR: usize = 0x12;
    /// The number of the variable to tell the script in.
    pub const NUMBER: usize = 0x18;
    /// The half cell it attacks, as made.
    pub const FIRST_AT: usize = 0x1a;
    /// The tribe it attacks.
    pub const TRIBE: usize = 0x1e;
    /// Spells its shaman casts on the way (three).
    pub const SPELLS: usize = 0x1f;
    /// What it attacks: by a marker (0), a building (1), a person (2);
    /// and the marker's number, or the kind of building.
    pub const WHAT: usize = 0x22;
    pub const WHICH: usize = 0x23;
    /// The kind it picks next.
    pub const STEP: usize = 0x25;
    /// Whether it goes in vehicles: no (0), balloons (1), boats (2).
    pub const VEHICLES: usize = 0x26;
    /// The share of those it picked it gives up with (attribute `0x1c`).
    pub const LEAST: usize = 0x2b;
    /// How it goes on from the middle (attribute `0x22`).
    pub const WAY: usize = 0x2d;
    /// A marker its shaman casts at, or -1.
    pub const CAST_AT: usize = 0x2f;
    /// Bit 2: no marching to the middle.
    pub const HOW: usize = 0x31;
}

/// Where its shares of each kind are, in the bytes after the step to go
/// on to (`0x48` on): braves, warriors, preachers, spies,
/// firewarriors, and whether its shaman goes.
pub(crate) const SHARES: usize = 2;

/// How long the player waits once it has its people.
const AFTER_GATHERING: u8 = 20;
/// How long it waits once its shaman has cast at the marker.
const SPELL_WAIT: u8 = 0x20;

/// How long they may be on their way before it goes on regardless.
const LONG_ENOUGH: i32 = 0x708;

/// How far they look for the enemy on the way, by default, in cells.
const NEAR_ENOUGH: i32 = 20;

/// What the script is told.
pub(crate) mod told {
    pub const MADE: i32 = 0;
    pub const NOT_WANTED: i32 = 1;
    pub const NO_TASK: i32 = 2;
    pub const NOTHING: i32 = 3;
    pub const NOBODY: i32 = 4;
    pub const OVER: i32 = 5;
    pub const HOME: i32 = 7;
    pub const LOST: i32 = 0x33;
    pub const CALLED_HOME: i32 = 0x34;
}

/// What command `0x1f` gives.
pub(crate) struct Orders {
    /// The tribe it attacks.
    pub tribe: Tribe,
    /// How many people it takes.
    pub count: i32,
    /// What it attacks (0 a marker, 1 a building, 2 a person) and
    /// which: a marker's number, or a kind of building.
    pub what: u8,
    pub which: i32,
    pub made_with: i32,
    pub spells: [u8; 3],
    pub vehicles: u8,
    pub other: u8,
    pub by: i32,
    pub cast_at: u8,
    pub last: u8,
}

pub(crate) fn task_mut(world: &mut World, tribe: Tribe, index: usize) -> &mut Task {
    &mut world.tribes[tribe.index()].computer.tasks[index]
}

/// What killing one of each kind is worth to a task (byte 0x1a of the
/// kind's row at `0x5a7064`), by model.
const WORTH: [u32; 9] = [0, 0, 1, 2, 2, 2, 3, 5, 0];

/// One of a computer player's people held by a task (one of the first
/// nine) killed someone: the task's count of what its people did
/// (`0x00`) goes up by what that one was worth (`0x4f3190`).
pub(crate) fn killed(world: &mut World, killer: &Thing, victim: &Thing) {
    let (Some(tribe), Some(person), ThingClass::Person(_)) =
        (killer.tribe, killer.person, killer.class)
    else {
        return;
    };
    let ThingClass::Person(kind) = victim.class else {
        return;
    };
    let tribe = &mut world.tribes[tribe.index()];
    if tribe.player != crate::build::COMPUTER || !(1..=9).contains(&person.held) {
        return;
    }
    let data = &mut tribe.computer.tasks[person.held as usize - 1].data;
    let done = u32::from_le_bytes([data[0], data[1], data[2], data[3]])
        .wrapping_add(WORTH[kind as usize + 1]);
    data[..4].copy_from_slice(&done.to_le_bytes());
}

/// Tells the script how it went, in the variable it named.
pub(crate) fn tell(world: &mut World, tribe: Tribe, number: u16, what: i32) {
    let computer = &mut world.tribes[tribe.index()].computer;
    if let Some(variable) = computer.variables.get_mut(number as usize) {
        *variable = what;
    }
}

/// The half cell a thing is in, made even.
pub(crate) fn half_cell(pos: pop_world::WorldPos) -> u16 {
    ((pos.z & 0xfe00) | ((pos.x >> 8) & 0xfe)) as u16
}

/// One of a tribe's buildings by the seed, not a vault of knowledge
/// (`0x4f6100`).
pub(crate) fn any_building(world: &mut World, tribe: Tribe) -> Option<ThingId> {
    let count = crate::ideas::buildings_of(world, tribe).len() as u32;
    if count == 0 {
        return None;
    }
    let mut left = world.random.next() % count;
    let mut found = None;
    for thing in crate::ideas::buildings_of(world, tribe) {
        if left == u32::MAX {
            break;
        }
        if thing.class != ThingClass::Building(pop_world::BuildingKind::VaultOfKnowledge) {
            found = Some(thing.id);
        }
        left = left.wrapping_sub(1);
    }
    found
}

/// One of a tribe's people by the seed (`0x4f6180`).
pub(crate) fn anyone(world: &mut World, tribe: Tribe) -> Option<ThingId> {
    let count = crate::ideas::people_of(world, tribe).len() as u32;
    if count == 0 {
        return None;
    }
    let left = world.random.next() % count;
    crate::ideas::people_of(world, tribe)
        .get(left as usize)
        .map(|thing| thing.id)
}

/// What to go for among a tribe's things: with `what` 1 the first of
/// its buildings of the kind (if one is named, not `0x4c7`, `0x4f5240`),
/// with `what` 2 its shaman; failing that one of its buildings by the
/// seed, else one of its people by the seed.
pub(crate) fn find(world: &mut World, tribe: Tribe, what: u8, which: i32) -> Option<ThingId> {
    let mut found = None;
    if what == 2 {
        found = crate::spells::shaman(world, tribe);
    } else if which != 0x4c7 {
        found = crate::ideas::buildings_of(world, tribe)
            .into_iter()
            .find(|thing| matches!(thing.class, ThingClass::Building(kind) if kind as i32 + 1 == which))
            .map(|thing| thing.id);
    }
    found
        .or_else(|| any_building(world, tribe))
        .or_else(|| anyone(world, tribe))
}

/// The half cell to go to for a thing, made even: a building's front
/// (`0x404420`), else where it stands.
pub(crate) fn place_of(world: &World, id: ThingId) -> Option<u16> {
    let thing = world.things.get(id)?;
    let pos = match thing.class {
        ThingClass::Building(_) => crate::build::building_front_and_yard(world, id)
            .map(|(front, _)| front)
            .unwrap_or(thing.pos),
        _ => thing.pos,
    };
    Some(half_cell(pos) & 0xfefe)
}

/// Has the player attack, if it wants to and has a task free
/// (`0x4e5fd0`). The place is a marker's, or with `what` 1 that of the
/// first of the tribe's buildings of the kind (if one is named), else of
/// one by the seed, else of one of its people by the seed; with `what`
/// 2 its shaman's, or failing her as for a building; but a place the
/// script kept for it (command `0x5e`) goes first, and is used up.
pub(crate) fn make(world: &mut World, tribe: Tribe, orders: Orders) {
    let number = world.tribes[tribe.index()].computer.number;
    if !crate::ideas::wants(world, tribe, KIND) {
        tell(world, tribe, number, told::NOT_WANTED);
        return;
    }
    let Some(index) = crate::ideas::free_task(&world.tribes[tribe.index()].computer) else {
        tell(world, tribe, number, told::NO_TASK);
        return;
    };
    let kept = world.tribes[tribe.index()].computer.target.take();
    let (at, target) = if let Some((at, thing)) = kept {
        (at, (thing != 0).then_some(ThingId(thing as u32)))
    } else if orders.what == 0 {
        (tasks::marker(world, orders.which as i16), None)
    } else {
        let Some(found) = find(world, orders.tribe, orders.what, orders.which) else {
            tell(world, tribe, number, told::NOTHING);
            return;
        };
        let Some(at) = place_of(world, found) else {
            return;
        };
        (at, Some(found))
    };
    let computer = &mut world.tribes[tribe.index()].computer;
    let attribute = |at: usize| computer.attributes[at];
    let shares = [0x0b, 0x0c, 0x0d, 0x10, 0x11, 0x13].map(attribute);
    let (least, other_1d, way, all_1a) = (
        attribute(0x1c),
        attribute(0x1d),
        attribute(0x22),
        attribute(0x1a),
    );
    let how = (attribute(0x16) != 0) as u8 | ((attribute(0x2a) != 0) as u8) << 1;
    computer.attributes[0x1a] = 0;
    computer.attributes[0x16] = 0;
    computer.attributes[0x2a] = 0;
    let task = &mut computer.tasks[index];
    let made_with = [
        target.map_or(0, |id| id.0),
        orders.count as u32,
        orders.made_with as u32,
    ];
    tasks::begin(task, KIND, made_with, stage::BEGIN);
    task.set_i16(field::AT, at as i16);
    task.set_i16(field::FIRST_AT, at as i16);
    task.more[SHARES..SHARES + 6].copy_from_slice(&shares);
    task.set_u8(field::WHAT, orders.what);
    task.set_u8(field::WHICH, orders.which as u8);
    task.set_u8(field::TRIBE, orders.tribe.index() as u8);
    for (at, spell) in orders.spells.into_iter().enumerate() {
        task.set_u8(field::SPELLS + at, spell);
    }
    // (Against a shaman in something, `0x9f` of her, it goes by
    // balloon: not ported.)
    task.set_u8(field::VEHICLES, orders.vehicles);
    match orders.vehicles {
        1 => task.set_u8(0x29, 1),
        2 => task.set_u8(0x29, 3),
        _ => {}
    }
    task.set_u8(0x27, orders.other);
    task.set_u8(field::LEAST, least);
    task.set_u8(0x2c, other_1d);
    task.set_u8(field::WAY, way);
    task.set_u8(0x2e, 0);
    task.set_u8(field::CAST_AT, orders.cast_at);
    task.set_u8(0x30, orders.last);
    task.set_u8(0x2a, all_1a);
    let by = if orders.by == -1 {
        -1
    } else {
        tasks::marker(world, orders.by as i16) as i16
    };
    let computer = &mut world.tribes[tribe.index()].computer;
    let task = &mut computer.tasks[index];
    task.set_i16(field::BY, by);
    task.set_i16(field::NUMBER, number as i16);
    task.set_u8(field::HOW, how);
    tell(world, tribe, number, told::MADE);
}

/// Those of the tribe's people held to the task, in its list's order.
pub(crate) fn held(world: &World, tribe: Tribe, index: usize) -> Vec<ThingId> {
    let held = index as u8 + 1;
    tasks::people_of(world, tribe)
        .into_iter()
        .filter(|&id| {
            world
                .things
                .get(id)
                .and_then(|thing| thing.person)
                .is_some_and(|person| person.held == held)
        })
        .collect()
}

/// Puts one into state 14 to wait for the task, unless past saving.
pub(crate) fn to_wait(world: &mut World, id: ThingId) {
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

/// One lets go of its orders (`0x436ca0`), and with `settle` of what it
/// knew of going round things (`0x4e9b40`), and rests where another
/// stands (`0x4044b0`), in its default state or in `state`, unless past
/// saving.
pub(crate) fn let_go(
    world: &mut World,
    id: ThingId,
    state: Option<State>,
    rest_by: ThingId,
    settle: bool,
) {
    let Some(rest) = world
        .things
        .get(rest_by)
        .map(|thing| people::cell_middle(huts::rest_after(world, thing)))
    else {
        return;
    };
    let Some(mut thing) = world.things.get(id).cloned() else {
        return;
    };
    crate::guard::let_go(world, &thing);
    // Taking an order away takes it out of its group (`0x4364d0`).
    if thing.person.is_some_and(|person| person.order().is_some()) {
        crate::groups::leave(&mut thing, &world.rules, &mut world.random);
    }
    if let Some(person) = thing.person.as_mut() {
        crate::vehicles::forget_orders(person);
    }
    if settle && let Some(motion) = thing.motion.as_mut() {
        people::settle(motion);
    }
    if let (ThingClass::Person(kind), Some(person)) = (thing.class, thing.person) {
        if !people::past_saving(person.state) {
            let state = state.unwrap_or_else(|| people::default_state(world, kind));
            people::enter(world, &mut thing, state);
        }
    }
    if let Some(person) = thing.person.as_mut() {
        person.rest = rest;
        person.spot_slot = 0;
    }
    world.things.put_back(thing);
}

/// Those held to the task wait for it again, unless past saving, or
/// kept aboard a vehicle to drive it (`0x4f3b00`).
fn wait_again(world: &mut World, tribe: Tribe, index: usize) {
    for id in held(world, tribe, index) {
        let stays = world
            .things
            .get(id)
            .and_then(|thing| thing.person)
            .is_some_and(|person| person.stays_aboard);
        if stays {
            continue;
        }
        to_wait(world, id);
    }
}

/// Sends those waiting to walk to a half cell, gives up the flag and
/// lets them go.
fn walk_to(world: &mut World, tribe: Tribe, index: usize, at: u16) {
    tasks::send(world, tribe, &[Order::Walk(tasks::place(at))], None);
    tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
    tasks::let_go(world, tribe, None);
}

/// Takes the flag to gather with and goes on to a stage (`0x4f5c80`).
pub(crate) fn gather_then(world: &mut World, tribe: Tribe, index: usize, then: u16) {
    let computer = &mut world.tribes[tribe.index()].computer;
    if tasks::gather(computer, index) {
        computer.tasks[index].stage = then;
    }
}

/// A step of the task.
///
/// With vehicles it goes another way ([`crate::to_war_aboard`]). From
/// stage 6 on, one of those held who listens to a preacher (state 23)
/// has the task's preacher, or else its shaman, go and fight about
/// where it stands. Then, by the stage:
///
/// * 0: on to 2.
/// * 2: once it has the flag, 3.
/// * 3: a kind a step, braves, warriors, preachers, spies,
///   firewarriors, its share of the count (up to 100), the nearest to
///   the middle of the land (`0x4f8490`), and its shaman if she goes
///   and is not held; then, the count still short, any but the shaman.
///   Those picked wait (state 14). With nobody, it is over; else all
///   those waiting are held to it, the player waits [`AFTER_GATHERING`]
///   and it goes on to 4, or with bit 2 of its how at once to 7.
/// * 4, 5: they walk to the middle of the land; 6, and then `0x12`.
/// * 6: on their way (see [`march`]).
/// * `0x12`: with spell 6 or `0x13`, `0x13`, else 7.
/// * `0x13`: see [`spread_out`]; then 6 and on to `0x14`.
/// * 7: by a marker yet to go by, gathers again: with way 3, `0xf`;
///   with 1, 9; else 8, which sends them there, then 6 and 7 again.
///   Else, with a first spell from 2 to `0x11` and a marker to cast
///   at, `0x15` ([`cast_at_marker`]) and 7 again, else gathers for 9.
/// * 9: with way 0 or 1, those held wait, and walk to the place, then
///   10; with any other, `0xf`. Against a shaman they are sent after her
///   instead (kind `0x1c`), and it goes on to `0x11` ([`after_shaman`]).
/// * 10: see [`on_the_way`].
/// * `0xb`: once it has the flag, `0xc`, which has them wait and walk to
///   where they came near, then 6 and on to `0xe`, which gathers for
///   `0xf`.
/// * `0xf`: see [`fight`]; it gives up the flag, and `0x10`.
/// * `0xd`: see [`shaman_casts`], then the stage to go on to.
/// * `0x10`: see [`fighting`].
/// * `0x14`: `0xd`, then 7.
/// * `0x16`: after `0x2e` steps, on to the stage to go on to.
/// * `0x17`: those held are let go, the script is told it is over
///   unless it was told otherwise, and the task ends.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    if task.u8_at(field::VEHICLES) != 0 {
        crate::to_war_aboard::step(world, tribe, index);
        return;
    }
    if task.stage >= stage::MARCHING {
        listening(world, tribe, index);
    }
    let task = task_mut(world, tribe, index);
    task.set_i32(field::STEPS, task.i32_at(field::STEPS).wrapping_add(1));
    let task = *task;
    let number = task.i16_at(field::NUMBER) as u16;
    match task.stage {
        stage::BEGIN => {
            let task = task_mut(world, tribe, index);
            task.set_i32(0x00, 0);
            task.set_i16(field::PICKED, 0);
            task.set_i32(field::STEPS, 0);
            task.set_u8(field::STEP, 0);
            task.stage = stage::GATHERING;
            gather_then(world, tribe, index, stage::PICKING);
        }
        stage::GATHERING => gather_then(world, tribe, index, stage::PICKING),
        stage::PICKING => picking(world, tribe, index),
        stage::GATHERED => task_mut(world, tribe, index).stage = stage::TO_MIDDLE,
        stage::TO_MIDDLE => {
            let middle = crate::to_build::middle(&world.tribes[tribe.index()].computer);
            walk_to(world, tribe, index, middle);
            let task = task_mut(world, tribe, index);
            task.stage = stage::MARCHING;
            task.then = stage::SPELLS_OR_ON;
            task.set_i32(field::TIME, 0);
        }
        stage::MARCHING => march(world, tribe, index, stage::OVER, true),
        stage::AFTER_SHAMAN => after_shaman(world, tribe, index),
        stage::AT_MARKER => cast_at_marker(world, tribe, index),
        stage::SPELLS_OR_ON => {
            let task = task_mut(world, tribe, index);
            task.stage = if spells(task) {
                stage::SPREADING
            } else {
                stage::ONWARD
            };
        }
        stage::SPELLS => shaman_casts(world, tribe, index, task.then),
        stage::SPREADING => spread_out(world, tribe, index, stage::MARCHING, stage::SPELLS_ON),
        stage::ONWARD => {
            if task.i16_at(field::BY) == -1 {
                if first_spell(&task) && task.u8_at(field::CAST_AT) != 0xff {
                    let task = task_mut(world, tribe, index);
                    task.stage = stage::AT_MARKER;
                    task.then = stage::ONWARD;
                    return;
                }
                gather_then(world, tribe, index, stage::TO_PLACE);
                return;
            }
            let then = match task.u8_at(field::WAY) {
                3 => stage::FIGHT,
                1 => stage::TO_PLACE,
                _ => stage::TO_MARKER,
            };
            gather_then(world, tribe, index, then);
        }
        stage::TO_MARKER => {
            wait_again(world, tribe, index);
            let by = task.i16_at(field::BY) as u16;
            walk_to(world, tribe, index, by);
            let task = task_mut(world, tribe, index);
            task.set_i32(field::TIME, 0);
            task.stage = stage::MARCHING;
            task.then = stage::ONWARD;
            task.set_i16(field::BY, -1);
        }
        stage::TO_PLACE => {
            let shaman = Some(ThingId(task.made_with[0])).filter(|&id| {
                world.things.get(id).is_some_and(|thing| {
                    thing.class == ThingClass::Person(PersonKind::Shaman)
                })
            });
            if task.u8_at(field::WAY) > 1 {
                // (After a shaman those held wait, and are given the
                // order without being sent: they get others at `0x11`.)
                if shaman.is_some() {
                    wait_again(world, tribe, index);
                    task_mut(world, tribe, index).stage = stage::AFTER_SHAMAN;
                } else {
                    task_mut(world, tribe, index).stage = stage::FIGHT;
                }
                return;
            }
            wait_again(world, tribe, index);
            if let Some(shaman) = shaman {
                tasks::send(world, tribe, &[Order::AttackThing(shaman)], None);
                tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
                tasks::let_go(world, tribe, None);
                task_mut(world, tribe, index).stage = stage::AFTER_SHAMAN;
                return;
            }
            let mut orders = Vec::new();
            let by = task.i16_at(field::BY);
            if by != -1 {
                orders.push(Order::Walk(tasks::place(by as u16)));
                task_mut(world, tribe, index).set_i16(field::BY, -1);
            }
            let at = task.i16_at(field::AT) as u16;
            orders.push(Order::Walk(tasks::place(at)));
            tasks::send(world, tribe, &orders, None);
            tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
            tasks::let_go(world, tribe, None);
            let task = task_mut(world, tribe, index);
            task.set_i32(field::TIME, 0);
            task.stage = stage::ON_THE_WAY;
        }
        stage::ON_THE_WAY => on_the_way(world, tribe, index),
        stage::REGATHERING => gather_then(world, tribe, index, stage::ON_AGAIN),
        stage::ON_AGAIN => {
            wait_again(world, tribe, index);
            let near = task.i16_at(field::NEAR) as u16;
            walk_to(world, tribe, index, near);
            let task = task_mut(world, tribe, index);
            task.set_i32(field::TIME, 0);
            task.stage = stage::MARCHING;
            task.then = stage::TO_FIGHT;
        }
        stage::TO_FIGHT => gather_then(world, tribe, index, stage::FIGHT),
        stage::FIGHT => {
            fight(world, tribe, index);
            tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
            task_mut(world, tribe, index).stage = stage::FIGHTING;
        }
        stage::FIGHTING => fighting(world, tribe, index, false),
        stage::SPELLS_ON => {
            let task = task_mut(world, tribe, index);
            task.stage = stage::SPELLS;
            task.then = stage::ONWARD;
        }
        stage::WAITING => {
            let task = task_mut(world, tribe, index);
            let left = task.u8_at(0x2e).wrapping_sub(1);
            task.set_u8(0x2e, left);
            if left == 0 {
                task.stage = task.then;
            }
        }
        stage::OVER => {
            for id in held(world, tribe, index) {
                if let Some(person) = world
                    .things
                    .get_mut(id)
                    .and_then(|thing| thing.person.as_mut())
                {
                    person.hold(0);
                }
            }
            let computer = &world.tribes[tribe.index()].computer;
            if computer.variables.get(number as usize) == Some(&0) {
                tell(world, tribe, number, told::OVER);
            }
            tasks::let_go_task(world, tribe, index);
            tasks::end(task_mut(world, tribe, index));
        }
        _ => {}
    }
}

/// Those held are spread out over the cells they stand in (`0x4d1910`),
/// and it goes on to a stage, and then to another. Of the first ten cells
/// they stand in (by the tribe's people, each new one in the last slot
/// still empty), from those with five down to those with one: to each
/// such cell, `6 −` its count times over, every other with people and
/// no more than it, nor than five, gives one up: the first in that cell
/// held and at ease (if any) walks to it.
pub(crate) fn spread_out(world: &mut World, tribe: Tribe, index: usize, stage: u16, then: u16) {
    let held = index as u8 + 1;
    let is_held = |world: &World, id: ThingId| {
        world
            .things
            .get(id)
            .and_then(|thing| thing.person)
            .is_some_and(|person| person.held == held)
    };
    let mut cells = [0u32; 10];
    let mut counts = [0i32; 10];
    for id in tasks::people_of(world, tribe) {
        if !is_held(world, id) {
            continue;
        }
        let Some(pos) = world.things.get(id).map(|thing| thing.pos) else {
            continue;
        };
        let cell = ((pos.z >> 9) as u32 & 0x7f) << 7 | (pos.x >> 9) as u32 & 0x7f;
        match cells.iter().position(|&at| at == cell) {
            Some(at) => counts[at] += 1,
            None => {
                if let Some(free) = (0..10).rev().find(|&at| cells[at] == 0 && counts[at] == 0) {
                    cells[free] = cell;
                    counts[free] = 1;
                }
            }
        }
    }
    for count in (1..=5).rev() {
        for to in 0..10 {
            if counts[to] != count {
                continue;
            }
            let at = pop_world::WorldPos::new(
                ((cells[to] & 0x7f) << 9) as u16,
                ((cells[to] >> 7 & 0x7f) << 9) as u16,
            );
            for _ in 0..6 - count {
                for from in 0..10 {
                    let there = counts[from];
                    if from == to || there == 0 || there > 5 || there > counts[to] {
                        continue;
                    }
                    let (cx, cz) = ((cells[from] & 0x7f) as usize, (cells[from] >> 7) as usize);
                    let one = world.things.in_cell(cx, cz).find(|&id| {
                        world.things.get(id).is_some_and(|thing| {
                            matches!(thing.class, ThingClass::Person(_))
                                && thing.tribe == Some(tribe)
                                && thing.person.is_some_and(|person| {
                                    person.held == held && person.state.looks_up()
                                })
                        })
                    });
                    if let Some(id) = one {
                        let walk = crate::vehicles::walk_to(world, at);
                        huts::tell(world, id, Order::Walk(walk));
                    }
                    counts[from] -= 1;
                    counts[to] += 1;
                }
            }
        }
    }
    let task = task_mut(world, tribe, index);
    task.stage = stage;
    task.then = then;
}

/// Its shaman casts spell 6 or `0x13` over those on the way
/// (`0x4d1bb0`), and then it goes on to a stage. Without her it goes on
/// to the stage to go on to at once. Every eighth step, while she may
/// cast, the first of its spells that is 6 or `0x13` is struck off: one
/// it cannot pay for is passed over, and she casts the other where most
/// of her tribe's people are without it (see [`cast_at_crowd`]), and
/// stops there for now. With none such left, she walks back to the
/// middle of the land and is let go, unless she has another spell to
/// cast that it can pay for; either way it goes on.
pub(crate) fn shaman_casts(world: &mut World, tribe: Tribe, index: usize, then: u16) {
    let Some(shaman) = crate::spells::shaman(world, tribe) else {
        let task = task_mut(world, tribe, index);
        task.stage = task.then;
        return;
    };
    let none_left = loop {
        let task = world.tribes[tribe.index()].computer.tasks[index];
        let may_cast = world
            .things
            .get(shaman)
            .is_some_and(|me| crate::spells::may_cast(world, tribe, me));
        if !may_cast || task.u8_at(field::STEPS) & 7 != 0 {
            break false;
        }
        let Some(at) = (0..3).find(|&at| matches!(task.u8_at(field::SPELLS + at), 6 | 0x13)) else {
            break true;
        };
        let spell = task.u8_at(field::SPELLS + at);
        let cast = crate::to_cast::affordable(world, tribe, spell)
            && cast_at_crowd(world, tribe, shaman, spell);
        task_mut(world, tribe, index).set_u8(field::SPELLS + at, 0);
        if cast {
            break false;
        }
    };
    if !none_left {
        return;
    }
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let cheapest = (0..3)
        .map(|at| task.u8_at(field::SPELLS + at))
        .filter(|&spell| !matches!(spell, 0 | 6 | 0x13))
        .map(|spell| {
            if crate::shaman_spells::has(world, tribe, spell) == crate::shaman_spells::Has::Charged
            {
                0
            } else {
                world.rules.spells[spell as usize].cost
            }
        })
        .min();
    if cheapest.is_none_or(|cost| world.tribes[tribe.index()].mana_pool < cost) {
        home(world, tribe, shaman);
    }
    task_mut(world, tribe, index).stage = then;
}

/// The shaman casts a spell, 6 or `0x13`, at the cell of the 25 about
/// her (two half cells apart, from four back each way) where most of
/// her tribe's people other than her are not invisible, or shielded,
/// as the spell is, the first of the most (`0x4f5070`); not with none
/// such, nor once the tribe has cast it as often as its buckets allow.
fn cast_at_crowd(world: &mut World, tribe: Tribe, shaman: ThingId, spell: u8) -> bool {
    if !crate::spells::may_cast_more(world, tribe, spell) {
        return false;
    }
    let Some(me) = world.things.get(shaman) else {
        return false;
    };
    let here = crate::shaman_spells::half_cell(me);
    let (x0, z0) = (
        (here as u8).wrapping_sub(4),
        ((here >> 8) as u8).wrapping_sub(4),
    );
    let (mut most, mut best) = (0, 0u16);
    for dz in 0..5u8 {
        for dx in 0..5u8 {
            let (x, z) = (x0.wrapping_add(dx * 2), z0.wrapping_add(dz * 2));
            let count = world
                .things
                .in_cell((x >> 1) as usize, (z >> 1) as usize)
                .filter(|&id| {
                    id != shaman
                        && world.things.get(id).is_some_and(|thing| {
                            matches!(thing.class, ThingClass::Person(_))
                                && thing.tribe == Some(tribe)
                                && thing.person.is_some_and(|person| match spell {
                                    6 => person.invisible == 0,
                                    _ => person.shielded == 0,
                                })
                        })
                })
                .count();
            if count > most {
                most = count;
                best = (z as u16) << 8 | x as u16;
            }
        }
    }
    if most == 0 {
        return false;
    }
    crate::spells::computer_cast(world, tribe, spell, best);
    true
}

/// Whether its spells include 6 or `0x13` (`0x4f5020`).
pub(crate) fn spells(task: &Task) -> bool {
    (0..3).any(|at| matches!(task.u8_at(field::SPELLS + at), 6 | 0x13))
}

/// Whether its first spell is from 2 to `0x11` (`0x4f5050`).
fn first_spell(task: &Task) -> bool {
    (2..=0x11).contains(&task.u8_at(field::SPELLS))
}

/// Whether one is flagged sent on by the attack.
fn sent_on(world: &mut World, id: ThingId, sent: bool) {
    if let Some(person) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.person.as_mut())
    {
        person.sent_on = sent;
    }
}

/// Where a preacher of an attack is to preach (`0x4f5770`): the half
/// cell asked, or else the first of the 24 about it (`0x49c890`), whose
/// cell is free to rest in (`0x518200`), where no preacher of the tribe
/// preaches already (`0x4f5680`) and that no other preacher was told of
/// in this step (`taken`, which it joins while there is room). Whether
/// there is one.
fn place_to_preach(
    world: &World,
    tribe: Tribe,
    at: &mut u16,
    taken: &mut [Option<u16>; 10],
) -> bool {
    let fit = |half: u16| {
        let (hx, hz) = (half as u8 & 0xfe, (half >> 8) as u8 & 0xfe);
        let middle = pop_world::WorldPos::new((u16::from(hx) + 1) << 8, (u16::from(hz) + 1) << 8);
        let (cx, cz) = ((hx >> 1) as usize, (hz >> 1) as usize);
        let preached = world.things.in_cell(cx, cz).any(|id| {
            world.things.get(id).is_some_and(|thing| {
                matches!(thing.class, ThingClass::Person(_))
                    && thing.tribe == Some(tribe)
                    && crate::preach::preaching(thing)
            })
        });
        crate::followers::free_to_rest(world, middle) && !preached
    };
    let mut take = |half: u16| {
        if taken.contains(&Some(half)) {
            return false;
        }
        if let Some(free) = taken.iter_mut().find(|place| place.is_none()) {
            *free = Some(half);
        }
        true
    };
    if fit(*at) && take(*at) {
        return true;
    }
    for index in 0..24 {
        let half = crate::shaman_spells::ring(*at, index);
        if fit(half) && take(half) {
            *at = half;
            return true;
        }
    }
    false
}

/// Tells a preacher to preach in the middle of a half cell's cell, in
/// place of what he was doing (`0x43b790`, order kind `0x11`).
fn preach_at(world: &mut World, id: ThingId, at: u16) {
    let middle = |half: u8| (u16::from(half & 0xfe) + 1) << 8;
    let to = pop_world::WorldPos::new(middle(at as u8), middle((at >> 8) as u8));
    huts::tell(world, id, Order::Preach(to));
}

/// One of those held who listens to a preacher has the task's preacher,
/// or else its shaman, go and fight about where it stands.
fn listening(world: &mut World, tribe: Tribe, index: usize) {
    let all = held(world, tribe, index);
    for &id in &all {
        let Some(thing) = world.things.get(id) else {
            continue;
        };
        if thing.person.is_none_or(|person| person.state != State(23)) {
            continue;
        }
        let at = half_cell(thing.pos);
        let kind_of = |kind| {
            all.iter()
                .rev()
                .find(|&&other| {
                    world.things.get(other).map(|thing| thing.class)
                        == Some(ThingClass::Person(kind))
                })
                .copied()
        };
        if let Some(sent) = kind_of(PersonKind::Preacher).or_else(|| kind_of(PersonKind::Shaman)) {
            crate::to_attack::attack(world, sent, at);
            if let Some(person) = world
                .things
                .get_mut(sent)
                .and_then(|thing| thing.person.as_mut())
            {
                person.sent_to_listener = true;
            }
        }
    }
}

/// Picks the next kind it wants (stage 3).
fn picking(world: &mut World, tribe: Tribe, index: usize) {
    let middle = crate::to_build::middle(&world.tribes[tribe.index()].computer);
    // (Bit 1 of how `0x4f8490` picks is not ported.)
    let how = tasks::picking::GUARDING | tasks::picking::BUILDING;
    let mut count = 0;
    let mut kind = None;
    loop {
        let task = task_mut(world, tribe, index);
        let step = task.u8_at(field::STEP);
        if count != 0 || step >= 7 {
            break;
        }
        task.set_u8(field::STEP, step + 1);
        let task = *task;
        let share = |at: usize| task.more[SHARES + at] as i32 * task.made_with[1] as i32 / 100;
        (kind, count) = match step + 1 {
            1 => (Some(PersonKind::Brave), share(0)),
            2 => (Some(PersonKind::Warrior), share(1)),
            3 => (Some(PersonKind::Preacher), share(2)),
            4 => (Some(PersonKind::Spy), share(3)),
            5 => (Some(PersonKind::Firewarrior), share(4)),
            6 => {
                if task.more[SHARES + 5] != 0
                    && let Some(shaman) = crate::spells::shaman(world, tribe)
                    && world
                        .things
                        .get(shaman)
                        .and_then(|thing| thing.person)
                        .is_some_and(|person| person.held == 0)
                {
                    let task = task_mut(world, tribe, index);
                    task.set_i16(field::PICKED, task.i16_at(field::PICKED).wrapping_add(1));
                    to_wait(world, shaman);
                    sent_on(world, shaman, false);
                }
                (Some(PersonKind::Shaman), 0)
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
        let picked_now = task.i16_at(field::PICKED).wrapping_add(picked.len() as i16);
        task.set_i16(field::PICKED, picked_now);
        for id in picked {
            to_wait(world, id);
            sent_on(world, id, false);
        }
    };
    pick(world, kind, count);
    let task = *task_mut(world, tribe, index);
    if task.u8_at(field::STEP) != 7 {
        return;
    }
    let short = task.made_with[1] as i32 - task.i16_at(field::PICKED) as i32;
    pick(world, None, short);
    let task = task_mut(world, tribe, index);
    if task.i16_at(field::PICKED) == 0 {
        let number = task.i16_at(field::NUMBER) as u16;
        task.stage = stage::OVER;
        tell(world, tribe, number, told::NOBODY);
        return;
    }
    task.stage = stage::GATHERED;
    let how = task.u8_at(field::HOW);
    world.tribes[tribe.index()].computer.gathered_wait = AFTER_GATHERING;
    // All those waiting are held to it, and with the first bit of its
    // how are to take no vehicle on their way.
    for id in tasks::gathered(world, tribe) {
        if let Some(person) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.person.as_mut())
        {
            person.held = index as u8 + 1;
            person.shuns_vehicles |= how & 1 != 0;
        }
    }
    if how & 2 != 0 {
        task_mut(world, tribe, index).stage = stage::ONWARD;
    }
}

/// How many of the player's tasks are in use (`0x462750`).
pub(crate) fn in_use(world: &World, tribe: Tribe) -> i32 {
    let computer = &world.tribes[tribe.index()].computer;
    computer.tasks.iter().filter(|task| task.in_use()).count() as i32
}

/// On their way (stage 6, `0x4d14f0`): the time goes on by the tasks in
/// use. Those held that are done fighting are let go to rest where they
/// stand. One fighting cuts the time short. Once all the rest stand
/// still at ease (or the like), fight or preach, or the time is up, it
/// goes on to the stage to go on to; with nobody held, the script is
/// told they were lost and it is over. With `casts`, on foot, and a marker for
/// its shaman to cast at, she casts on the way ([`cast_marching`]).
pub(crate) fn march(world: &mut World, tribe: Tribe, index: usize, over: u16, casts: bool) {
    let in_use = in_use(world, tribe);
    let task = task_mut(world, tribe, index);
    task.set_i32(field::TIME, task.i32_at(field::TIME).wrapping_add(in_use));
    let mut nobody = true;
    let mut there = true;
    let mut first = true;
    for id in held(world, tribe, index) {
        nobody = false;
        let Some(thing) = world.things.get(id) else {
            continue;
        };
        let Some(person) = thing.person else {
            continue;
        };
        let preaching = crate::preach::preaching(thing);
        // (Or with flag `0x80000` of `0x0c`: not ported.)
        if matches!(person.state, State::MELEE | State::FIGHTING) {
            task_mut(world, tribe, index).set_i32(field::TIME, LONG_ENOUGH + 1);
        }
        if casts && task_mut(world, tribe, index).u8_at(field::CAST_AT) != 0xff {
            cast_marching(world, tribe, index, id, &mut first);
        }
        if crate::to_attack::done_fighting(&person) {
            let_go(world, id, None, id, true);
            if let Some(person) = world
                .things
                .get_mut(id)
                .and_then(|thing| thing.person.as_mut())
            {
                person.hold(0);
            }
            there = false;
        } else if !person.state.looks_up()
            && !matches!(person.state, State::MELEE | State::FIGHTING)
            && !preaching
        {
            there = false;
        }
        if world
            .things
            .get(id)
            .and_then(|thing| thing.motion)
            .is_some_and(|motion| motion.speed != 0)
        {
            there = false;
        }
    }
    let task = task_mut(world, tribe, index);
    if nobody {
        let number = task.i16_at(field::NUMBER) as u16;
        task.stage = over;
        tell(world, tribe, number, told::LOST);
        return;
    }
    if !there && task.i32_at(field::TIME) <= LONG_ENOUGH {
        return;
    }
    task.stage = task.then;
}

/// How far apart two half cells are, squared, in whole cells each way
/// the short way round (`0x49c720`).
pub(crate) fn apart_squared(a: u16, b: u16) -> i32 {
    let along = |a: u8, b: u8| {
        let d = (a as i32 - b as i32).abs();
        (if d > 0x80 { 0x100 - d } else { d }) >> 1
    };
    let (x, z) = (
        along(a as u8, b as u8),
        along((a >> 8) as u8, (b >> 8) as u8),
    );
    x * x + z * z
}

/// On the way to a marker, with one to cast at: every fourth step the
/// enemy buildings about the first held move the place ([`place_from`]),
/// and the shaman casts the first spell she may, at the place or in a
/// fight about where she stands, if she can pay for it and reaches.
/// With none of its three spells left she walks back to the middle of
/// the land.
fn cast_marching(world: &mut World, tribe: Tribe, index: usize, id: ThingId, first: &mut bool) {
    let task = *task_mut(world, tribe, index);
    let steps = task.i32_at(field::STEPS);
    let Some(thing) = world.things.get(id) else {
        return;
    };
    if *first && steps & 3 == 0 {
        *first = false;
        let (buildings, _) = crate::to_attack::enemies_about(world, tribe, half_cell(thing.pos));
        place_from(world, tribe, index, &buildings);
    }
    let at = task_mut(world, tribe, index).i16_at(field::AT) as u16;
    let Some(me) = world.things.get(id) else {
        return;
    };
    if me.class != ThingClass::Person(PersonKind::Shaman) {
        return;
    }
    let Some(slot) = castable(world, tribe, &task) else {
        if (0..3).all(|n| task.u8_at(field::SPELLS + n) == 0) {
            home(world, tribe, id);
        }
        return;
    };
    let spell = task.u8_at(field::SPELLS + slot);
    if !crate::to_cast::affordable(world, tribe, spell)
        || !crate::spells::may_cast(world, tribe, me)
        || steps & 3 != 0
        || !crate::spells::may_cast_more(world, tribe, spell)
    {
        return;
    }
    let fighting = me
        .person
        .is_some_and(|person| matches!(person.state, State::MELEE | State::FIGHTING));
    let about = if fighting {
        crate::shaman_spells::half_cell(me)
    } else {
        at
    };
    if crate::shaman_spells::in_reach(world, me, about, spell)
        && let Some(to) = crate::shaman_spells::place_for(world, tribe, spell, about)
    {
        crate::spells::computer_cast(world, tribe, spell, to);
        task_mut(world, tribe, index).set_u8(field::SPELLS + slot, 0);
    }
}

/// The first of its spells its shaman may still cast: not none, 6 or
/// `0x13`, and not cast as often as its buckets allow (`0x4f4f60`).
fn castable(world: &World, tribe: Tribe, task: &Task) -> Option<usize> {
    (0..3).find(|&n| {
        let spell = task.u8_at(field::SPELLS + n);
        !matches!(spell, 0 | 6 | 0x13) && crate::spells::may_cast_more(world, tribe, spell)
    })
}

/// Stage `0x15`: its shaman casts its first spell, from 2 to `0x11`, at
/// the marker. It is struck off whether cast or not; one at ease out of
/// reach gives up. Done, with no spell left or none she can pay for, she
/// walks back to the middle of the land; and after a wait it goes on.
fn cast_at_marker(world: &mut World, tribe: Tribe, index: usize) {
    let task = *task_mut(world, tribe, index);
    let Some(id) = crate::spells::shaman(world, tribe) else {
        task_mut(world, tribe, index).stage = task.then;
        return;
    };
    let mut done = !first_spell(&task);
    let steps = task.i32_at(field::STEPS);
    while !done {
        let task = *task_mut(world, tribe, index);
        let Some(me) = world.things.get(id) else {
            return;
        };
        if !crate::spells::may_cast(world, tribe, me) || steps & 7 != 0 {
            break;
        }
        if !first_spell(&task) {
            done = true;
            break;
        }
        let spell = task.u8_at(field::SPELLS);
        if !crate::to_cast::affordable(world, tribe, spell) {
            task_mut(world, tribe, index).set_u8(field::SPELLS, 0);
            continue;
        }
        let at = tasks::marker(world, task.u8_at(field::CAST_AT) as i16);
        let at_ease = me.person.is_some_and(|person| person.state.looks_up());
        if crate::shaman_spells::in_reach(world, me, at, spell) {
            if crate::spells::may_cast_more(world, tribe, spell) {
                crate::spells::computer_cast(world, tribe, spell, at);
            }
            task_mut(world, tribe, index).set_u8(field::SPELLS, 0);
        } else if at_ease {
            done = true;
            task_mut(world, tribe, index).set_u8(field::SPELLS, 0);
        }
        break;
    }
    if !done {
        return;
    }
    let task = *task_mut(world, tribe, index);
    let cheapest = (0..3)
        .map(|n| task.u8_at(field::SPELLS + n))
        .filter(|&spell| !matches!(spell, 0 | 6 | 0x13))
        .map(|spell| {
            if crate::shaman_spells::has(world, tribe, spell) == crate::shaman_spells::Has::Charged {
                0
            } else {
                world.rules.spells[spell as usize].cost
            }
        })
        .min();
    if cheapest.is_none_or(|cost| world.tribes[tribe.index()].mana_pool < cost) {
        home(world, tribe, id);
    }
    let task = task_mut(world, tribe, index);
    task.set_u8(0x2e, SPELL_WAIT);
    task.stage = stage::WAITING;
}

/// Lightning, Whirlwind and Firestorm go where a shaman gone after
/// stands, whoever else is there (`0x4f4680`, handed her).
fn at_shaman(world: &World, spell: u8, target: ThingId, there: u16) -> Option<u16> {
    let shaman = world.things.get(target)?.class == ThingClass::Person(PersonKind::Shaman);
    (shaman && matches!(spell, 3 | 4 | 8)).then_some(there)
}

/// Stage `0x11`, after a shaman: while she lives and is not aboard a
/// vehicle, those held at ease again are all that is waited for. Each
/// other not following her goes for her, or fights about the building
/// she is in; the
/// attack's own shaman casts at her. Once all stand at ease, or she is
/// gone, they walk back to the middle of the land and it is over. With
/// her aboard a vehicle it fights about a building of her tribe's by the
/// seed, or about one of its people (stage `0x10`).
fn after_shaman(world: &mut World, tribe: Tribe, index: usize) {
    let task = *task_mut(world, tribe, index);
    let target = Some(ThingId(task.made_with[0])).filter(|&id| world.things.get(id).is_some());
    if let Some(target) = target
        && let Some(them) = world.things.get(target)
    {
        let aboard = them.person.is_some_and(|person| person.vehicle.is_some());
        if aboard {
            let enemy = Tribe::ALL
                .into_iter()
                .find(|other| other.index() == task.u8_at(field::TRIBE) as usize);
            let found = enemy.and_then(|enemy| {
                any_building(world, enemy).or_else(|| anyone(world, enemy))
            });
            let task = task_mut(world, tribe, index);
            task.stage = stage::FIGHTING;
            let Some(found) = found else {
                task.stage = stage::OVER;
                return;
            };
            let Some(at) = place_of(world, found) else {
                return;
            };
            let what = match world.things.get(found).map(|thing| thing.class) {
                Some(ThingClass::Building(kind)) => (2, kind as u8 + 1),
                Some(ThingClass::Person(kind)) => (1, kind as u8 + 1),
                _ => (0, 0),
            };
            let task = task_mut(world, tribe, index);
            task.set_i16(field::AT, at as i16);
            task.set_i16(field::FIRST_AT, at as i16);
            task.made_with[0] = found.0;
            task.set_u8(field::WHAT, what.0);
            task.set_u8(field::WHICH, what.1);
            for id in held(world, tribe, index) {
                crate::to_attack::attack(world, id, at);
            }
            return;
        }
        let (there, inside) = (
            half_cell(them.pos) & 0xfefe,
            them.person.is_some_and(|person| person.inside),
        );
        let mut all_at_ease = true;
        for id in held(world, tribe, index) {
            let task = *task_mut(world, tribe, index);
            let Some(thing) = world.things.get(id) else {
                continue;
            };
            let (Some(person), ThingClass::Person(kind)) = (thing.person, thing.class) else {
                continue;
            };
            if !person.state.looks_up() {
                all_at_ease = false;
            }
            let carrying_out = |wanted: &dyn Fn(Order) -> bool| {
                matches!(
                    person.state,
                    State::UNDER_ORDERS | crate::stuck::STUCK
                ) && !person.order_cancelled()
                    && person.order().is_some_and(wanted)
            };
            let fighting = matches!(person.state, State::MELEE | State::FIGHTING);
            if kind != PersonKind::Shaman {
                if inside {
                    if !carrying_out(&|order| matches!(order, Order::Attack { .. })) && !fighting {
                        crate::to_attack::attack(world, id, there);
                    }
                } else if !carrying_out(&|order| matches!(order, Order::Follow(_)))
                    && !fighting
                    && person.state != State(23)
                {
                    huts::tell(world, id, Order::AttackThing(target));
                }
                continue;
            }
            let Some(slot) = castable(world, tribe, &task) else {
                home(world, tribe, id);
                continue;
            };
            let spell = task.u8_at(field::SPELLS + slot);
            if !crate::to_cast::affordable(world, tribe, spell) {
                task_mut(world, tribe, index).set_u8(field::SPELLS + slot, 0);
                continue;
            }
            if !crate::spells::may_cast(world, tribe, thing) || task.i32_at(field::STEPS) & 7 != 0 {
                continue;
            }
            if crate::shaman_spells::in_reach(world, thing, there, spell)
                && crate::spells::may_cast_more(world, tribe, spell)
                && let Some(to) = at_shaman(world, spell, target, there)
                    .or_else(|| crate::shaman_spells::place_for(world, tribe, spell, there))
            {
                crate::spells::computer_cast(world, tribe, spell, to);
                task_mut(world, tribe, index).set_u8(field::SPELLS + slot, 0);
            }
        }
        if !all_at_ease {
            return;
        }
    }
    let middle = crate::to_build::middle(&world.tribes[tribe.index()].computer);
    for id in held(world, tribe, index) {
        huts::tell(world, id, Order::Walk(corner(middle)));
    }
    let task = task_mut(world, tribe, index);
    let number = task.i16_at(field::NUMBER) as u16;
    task.stage = stage::OVER;
    tell(world, tribe, number, told::CALLED_HOME);
}

/// The place it attacks moves to the front of the first of the enemy
/// buildings found of the kind it attacks, or of a guard tower a
/// firewarrior or preacher is the first in (`0x4f2e40`).
fn place_from(world: &mut World, tribe: Tribe, index: usize, buildings: &[ThingId]) {
    let which = task_mut(world, tribe, index).u8_at(field::WHICH);
    for &id in buildings {
        let Some(thing) = world.things.get(id) else {
            continue;
        };
        let ThingClass::Building(kind) = thing.class else {
            continue;
        };
        let found = if kind == pop_world::BuildingKind::GuardTower {
            thing
                .building
                .as_ref()
                .and_then(|building| building.inside[0])
                .and_then(|first| world.things.get(first))
                .is_some_and(|first| {
                    matches!(
                        first.class,
                        ThingClass::Person(PersonKind::Firewarrior | PersonKind::Preacher)
                    )
                })
        } else {
            kind as u8 + 1 == which
        };
        if found {
            if let Some((front, _)) = crate::build::building_front_and_yard(world, id) {
                let at = half_cell(front) & 0xfefe;
                task_mut(world, tribe, index).set_i16(field::AT, at as i16);
            }
            return;
        }
    }
}

/// On the way to the place (stage 10). Every fourth step the enemy
/// buildings about the first held are looked for (`0x4f5950`), and the
/// place may move ([`place_from`]). One held fighting has it fight
/// (`0xf`). Those done fighting are let go to rest where they stand.
/// The first of the rest within the player's reach (attribute `0x27`,
/// else [`NEAR_ENOUGH`]) of the place has them all let go to stand at
/// ease where it stands, and it gathers them again (`0xb`), as it does
/// once the time is up. With none of them left, the script is told
/// they came home, or were lost, and it is over.
fn on_the_way(world: &mut World, tribe: Tribe, index: usize) {
    let in_use = in_use(world, tribe);
    let task = task_mut(world, tribe, index);
    task.set_i32(field::TIME, task.i32_at(field::TIME).wrapping_add(in_use));
    let steps = task.i32_at(field::STEPS);
    let reach = match world.tribes[tribe.index()].computer.attributes[0x27] {
        0 => NEAR_ENOUGH,
        reach => reach as i32,
    };
    let mut first = true;
    let mut near = false;
    let mut all_done = true;
    let mut came_home = false;
    let all = held(world, tribe, index);
    for &id in &all {
        let Some(thing) = world.things.get(id) else {
            continue;
        };
        let Some(person) = thing.person else {
            continue;
        };
        let here = half_cell(thing.pos);
        if first && steps & 3 == 0 {
            first = false;
            let (buildings, _) = crate::to_attack::enemies_about(world, tribe, here);
            place_from(world, tribe, index, &buildings);
        }
        // (Or with flag `0x80000` of `0x0c`: not ported.)
        if matches!(person.state, State::MELEE | State::FIGHTING) {
            task_mut(world, tribe, index).stage = stage::FIGHT;
            return;
        }
        if crate::to_attack::done_fighting(&person) {
            if let Some(person) = world
                .things
                .get_mut(id)
                .and_then(|thing| thing.person.as_mut())
            {
                person.hold(0);
            }
            let_go(world, id, None, id, true);
            came_home = true;
            continue;
        }
        all_done = false;
        let at = task_mut(world, tribe, index).i16_at(field::AT) as u16;
        if apart_squared(at, here) > reach * reach {
            continue;
        }
        task_mut(world, tribe, index).set_i16(field::NEAR, here as i16);
        for other in held(world, tribe, index) {
            let_go(world, other, Some(State::AT_EASE), id, false);
        }
        near = true;
        break;
    }
    let task = task_mut(world, tribe, index);
    if all_done {
        let number = task.i16_at(field::NUMBER) as u16;
        task.stage = stage::OVER;
        let what = if came_home { told::HOME } else { told::LOST };
        tell(world, tribe, number, what);
        return;
    }
    if near || task.i32_at(field::TIME) > LONG_ENOUGH {
        task.stage = stage::REGATHERING;
    }
}

/// The kinds that fight hand to hand.
const FIGHTERS: [PersonKind; 3] = [
    PersonKind::Brave,
    PersonKind::Warrior,
    PersonKind::Firewarrior,
];

/// Gives those waiting of some kinds orders, one after another, and
/// lets them go (`0x4359b0`, `0x41b180`).
fn send_kinds(world: &mut World, tribe: Tribe, kinds: &[PersonKind], orders: &[Order]) {
    for id in tasks::gathered(world, tribe) {
        let Some(thing) = world.things.get(id) else {
            continue;
        };
        let ThingClass::Person(kind) = thing.class else {
            continue;
        };
        if kinds.contains(&kind) {
            people::send_all(world, id, orders);
        }
    }
    for &kind in kinds {
        tasks::let_go(world, tribe, Some(kind));
    }
}

/// Sends them at the place (stage `0xf`, `0x4ce0a0`): all held wait,
/// and then, by a marker first if there is one and the way is 1 or 3,
/// braves, warriors and firewarriors go and fight about the place,
/// eight half cells each way (kind 19); spies disguise themselves (as
/// tribe 0: the order's tribe is not where the order looks) and then
/// do so; preachers preach there; and the shaman walks there. (By
/// vehicle, those in one stay: not ported.)
pub(crate) fn fight(world: &mut World, tribe: Tribe, index: usize) {
    wait_again(world, tribe, index);
    let task = *task_mut(world, tribe, index);
    let at = task.i16_at(field::AT) as u16;
    let by = task.i16_at(field::BY);
    let by = (by != -1 && matches!(task.u8_at(field::WAY), 1 | 3))
        .then(|| Order::Walk(tasks::place(by as u16)));
    let then = |orders: &[Order]| {
        by.iter()
            .copied()
            .chain(orders.iter().copied())
            .collect::<Vec<_>>()
    };
    let attack = Order::Attack {
        cell: (at as u8, (at >> 8) as u8),
        reach: (8, 8),
    };
    send_kinds(world, tribe, &FIGHTERS, &then(&[attack]));
    send_kinds(
        world,
        tribe,
        &[PersonKind::Spy],
        &then(&[Order::Disguise(0), attack]),
    );
    send_kinds(
        world,
        tribe,
        &[PersonKind::Preacher],
        &then(&[Order::Preach(tasks::place(at))]),
    );
    send_kinds(
        world,
        tribe,
        &[PersonKind::Shaman],
        &then(&[Order::Walk(tasks::place(at))]),
    );
}

/// The corner of a half cell's cell, as one sent home is told to walk
/// to.
fn corner(at: u16) -> pop_world::WorldPos {
    pop_world::WorldPos::new((at & 0xfe) << 8, at & 0xfe00)
}

/// One is sent home to the middle of the land and let go of the task.
fn home(world: &mut World, tribe: Tribe, id: ThingId) {
    let middle = crate::to_build::middle(&world.tribes[tribe.index()].computer);
    huts::tell(world, id, Order::Walk(corner(middle)));
    if let Some(person) = world
        .things
        .get_mut(id)
        .and_then(|thing| thing.person.as_mut())
    {
        person.hold(0);
    }
}

/// Whether two half cells are no more than `reach` half cells apart each
/// way, the short way round (`0x4f2fc0`).
fn within(a: u16, b: u16, reach: i32) -> bool {
    let along = |a: u8, b: u8| {
        let d = (a as i32 - b as i32).abs();
        if d > 0x80 { 0x100 - d } else { d }
    };
    along(a as u8, b as u8) <= reach && along((a >> 8) as u8, (b >> 8) as u8) <= reach
}

/// At the place (stage `0x10`): the enemy buildings and people about it
/// are looked for (`0x4f5950`), and those held kept at them
/// ([`keep_at`]). With nobody, the script is told they were lost and it
/// is over. With no enemy about, the place moves by the seed about the
/// first, up to 32 half cells each way (counted at `0x2e`). Once it has
/// moved `0x21` times, or too few are left (`0x2b` hundredths of the
/// count), or it is to come home when the land is on guard (`0x2c`),
/// all held walk home, the script is told they are called home, and
/// once they are there it is over. (So it is once `0x00` is past what
/// it was made with, which nothing sets but going by vehicle.)
///
/// Going by vehicle (`0x4cceb0`, stage `0x11`), the place moves up to
/// 14 half cells each way (`% 0x1c`); once lost or called home it is
/// over at once (stage `0x12`); and those kept aboard to drive are not
/// counted, but sent home ([`crate::to_war_aboard::send_driver_home`]).
pub(crate) fn fighting(world: &mut World, tribe: Tribe, index: usize, aboard: bool) {
    const ABOARD_OVER: u16 = 0x12;
    let at = task_mut(world, tribe, index).i16_at(field::AT) as u16;
    let (buildings, enemies) = crate::to_attack::enemies_about(world, tribe, at);
    let left = keep_at(world, tribe, index, &buildings, &enemies);
    let task = task_mut(world, tribe, index);
    let number = task.i16_at(field::NUMBER) as u16;
    if left == 0 {
        task.stage = if aboard { ABOARD_OVER } else { stage::OVER };
        tell(world, tribe, number, told::LOST);
        return;
    }
    if buildings.is_empty() && enemies.is_empty() {
        let first = task_mut(world, tribe, index).i16_at(field::FIRST_AT) as u16;
        let (dx, dz, half) = if aboard {
            let dx = (world.random.next() % 0x1c) as u8;
            let dz = (world.random.next() % 0x1c) as u8;
            (dx, dz, 0xe)
        } else {
            let dx = (world.random.next() & 0x3f) as u8;
            let dz = (world.random.next() & 0x3f) as u8;
            (dx, dz, 0x20)
        };
        let x = (first as u8).wrapping_add(dx).wrapping_sub(half);
        let z = ((first >> 8) as u8).wrapping_add(dz).wrapping_sub(half);
        let task = task_mut(world, tribe, index);
        task.set_i16(field::AT, ((z as u16) << 8 | x as u16) as i16);
        task.set_u8(0x2e, task.u8_at(0x2e).wrapping_add(1));
    }
    let on_guard =
        world.tribes[tribe.index()].computer.flags & pop_world::computer::flags::ON_GUARD != 0;
    let task = *task_mut(world, tribe, index);
    let least = task.u8_at(field::LEAST) as i32 * task.made_with[1] as i32 / 100;
    if task.made_with[2] as i32 <= task.i32_at(0x00)
        || task.u8_at(0x2e) >= 0x21
        || left < least
        || (task.u8_at(0x2c) != 0 && on_guard)
    {
        let middle = crate::to_build::middle(&world.tribes[tribe.index()].computer);
        for id in held(world, tribe, index) {
            huts::tell(world, id, Order::Walk(corner(middle)));
        }
        let task = task_mut(world, tribe, index);
        if aboard {
            task.stage = ABOARD_OVER;
        } else {
            task.set_i32(field::TIME, 0);
            task.stage = stage::MARCHING;
            task.then = stage::OVER;
        }
        tell(world, tribe, number, told::CALLED_HOME);
    }
}

/// The shaman of an attack casts at the enemy (in `0x4ce2c0`) the first
/// of its spells that is not 6 or `0x13` and that its buckets still
/// allow. With none, she walks back to the middle of the land and is let
/// go. A spell it cannot pay for is struck off. Otherwise, every fourth
/// step once she may cast, it goes for the enemies about where the
/// attack is, or in a fight about where she stands: at once if that is
/// within her reach, and if not the attack moves there.
fn cast_while_fighting(world: &mut World, tribe: Tribe, index: usize, id: ThingId) {
    let task = *task_mut(world, tribe, index);
    let Some(slot) = (0..3).find(|&n| {
        let spell = task.u8_at(field::SPELLS + n);
        !matches!(spell, 0 | 6 | 0x13) && crate::spells::may_cast_more(world, tribe, spell)
    }) else {
        home(world, tribe, id);
        return;
    };
    let spell = task.u8_at(field::SPELLS + slot);
    if !crate::to_cast::affordable(world, tribe, spell) {
        task_mut(world, tribe, index).set_u8(field::SPELLS + slot, 0);
        return;
    }
    let Some(me) = world.things.get(id) else {
        return;
    };
    if !crate::spells::may_cast(world, tribe, me) || task.i32_at(field::STEPS) & 3 != 0 {
        return;
    }
    let fighting = me
        .person
        .is_some_and(|person| matches!(person.state, State::MELEE | State::FIGHTING));
    let about = if fighting {
        crate::shaman_spells::half_cell(me)
    } else {
        task.i16_at(field::AT) as u16
    };
    if !crate::shaman_spells::in_reach(world, me, about, spell) {
        return;
    }
    let Some(to) = crate::shaman_spells::place_for(world, tribe, spell, about) else {
        return;
    };
    if crate::shaman_spells::in_reach(world, me, to, spell) {
        crate::spells::computer_cast(world, tribe, spell, to);
        task_mut(world, tribe, index).set_u8(field::SPELLS + slot, 0);
    } else {
        task_mut(world, tribe, index).set_i16(field::AT, to as i16);
    }
}

/// Keeps those held at the enemy (`0x4ce2c0`), and counts them. On the
/// first, every fourth step, the place may move ([`place_from`]). Each
/// at ease:
///
/// * brave or warrior: goes and fights about the first enemy person's
///   cell, or else the first building's front (`0x43b540`);
/// * firewarrior: the same, but the first enemy preacher first;
/// * shaman: walks back to the place if more than 5 half cells from it,
///   and casts (see [`cast_while_fighting`]);
/// * spy: every fourth of attribute `0x1b` steps, not fighting, it puts
///   on the disguise of the tribe attacked again if it has another. The
///   first time it is sent on, to sabotage the building attacked
///   (`0x43b8e0`), or failing that, if at ease, the first enemy building
///   about; once sent on, at ease, to the first enemy building about,
///   and with none it is sent home and let go. Burning buildings are
///   passed over.
///
/// * preacher: the first time, he is sent on and told to preach at a
///   place about the half cell attacked ([`place_to_preach`],
///   `0x43b790`); once sent on, at ease and not preaching, he is told so
///   again. Preaching with nobody listening, every 64 turns (his number
///   and the steps taken) he is told to preach by the first enemy
///   person, or else the first enemy building; not preaching, sent to
///   fight about a cell (kind `0x13`) but not after a listener, by the
///   first enemy person.
fn keep_at(
    world: &mut World,
    tribe: Tribe,
    index: usize,
    buildings: &[ThingId],
    enemies: &[ThingId],
) -> i32 {
    let task = *task_mut(world, tribe, index);
    let steps = task.i32_at(field::STEPS);
    let mut at = task.i16_at(field::AT) as u16;
    let mut first = true;
    let mut count = 0;
    // The places preachers are told to preach at in this step.
    let mut taken = [None; 10];
    let half_of =
        |world: &World, id: ThingId| world.things.get(id).map(|thing| half_cell(thing.pos));
    let front_of = |world: &World, id: ThingId| {
        crate::build::building_front_and_yard(world, id).map(|(front, _)| half_cell(front))
    };
    // A building a spy may go after: one not burning.
    let sound = |world: &World, id: ThingId| {
        world
            .things
            .get(id)
            .and_then(|thing| thing.building.as_ref())
            .is_some_and(|building| building.burning.is_none())
    };
    let attacked_thing = ThingId(task.made_with[0]);
    for id in held(world, tribe, index) {
        let Some(thing) = world.things.get(id) else {
            continue;
        };
        let (Some(person), ThingClass::Person(kind)) = (thing.person, thing.class) else {
            continue;
        };
        if person.stays_aboard {
            crate::to_war_aboard::send_driver_home(world, tribe, index, id);
            continue;
        }
        let here = half_cell(thing.pos);
        if first && steps & 3 == 0 {
            first = false;
            place_from(world, tribe, index, buildings);
            at = task_mut(world, tribe, index).i16_at(field::AT) as u16;
        }
        let at_ease = person.state.looks_up();
        count += 1;
        match kind {
            PersonKind::Preacher => {
                let preaching = world.things.get(id).is_some_and(crate::preach::preaching);
                if !person.sent_on {
                    let mut to = at;
                    if place_to_preach(world, tribe, &mut to, &mut taken) {
                        preach_at(world, id, to);
                    }
                    sent_on(world, id, true);
                } else if !preaching && at_ease {
                    if let Some(person) = world
                        .things
                        .get_mut(id)
                        .and_then(|thing| thing.person.as_mut())
                    {
                        person.sent_to_listener = false;
                    }
                    let mut to = at;
                    if place_to_preach(world, tribe, &mut to, &mut taken) {
                        preach_at(world, id, to);
                    }
                }
                let Some(thing) = world.things.get(id) else {
                    continue;
                };
                let Some(person) = thing.person else {
                    continue;
                };
                let target = if crate::preach::preaching(thing) {
                    let due = (id.0 as i32).wrapping_add(steps) & 0x3f == 0;
                    (!person.preach.heard && due)
                        .then(|| enemies.first().or(buildings.first()).copied())
                        .flatten()
                } else if matches!(person.order(), Some(Order::Attack { .. }))
                    && !person.sent_to_listener
                {
                    enemies.first().copied()
                } else {
                    None
                };
                if let Some(mut to) = target.and_then(|target| half_of(world, target)) {
                    to &= 0xfefe;
                    if place_to_preach(world, tribe, &mut to, &mut taken) {
                        preach_at(world, id, to);
                    }
                }
            }
            PersonKind::Spy => {
                let every = world.tribes[tribe.index()].computer.attributes[0x1b] as i32;
                let target = task.u8_at(field::TRIBE);
                if every != 0
                    && steps & (every * 4 - 1) == 0
                    && !matches!(person.state, State::MELEE | State::FIGHTING)
                    && person.disguise >> 6 != target
                    && let Some(mut thing) = world.things.get(id).cloned()
                {
                    people::disguise(world, &mut thing, target);
                    world.things.put_back(thing);
                }
                let first_sound = buildings
                    .iter()
                    .copied()
                    .find(|&building| sound(world, building));
                let attacked = world
                    .things
                    .get(attacked_thing)
                    .and_then(|thing| thing.building.as_ref().map(|it| it.burning.is_none()));
                let after = if person.sent_on {
                    if at_ease && buildings.is_empty() {
                        home(world, tribe, id);
                    }
                    first_sound.filter(|_| at_ease)
                } else if let Some(sound) = attacked {
                    if sound {
                        Some(attacked_thing)
                    } else {
                        first_sound
                    }
                } else {
                    first_sound.filter(|_| at_ease)
                };
                sent_on(world, id, true);
                if let Some(to) = after.and_then(|building| front_of(world, building)) {
                    huts::tell(world, id, Order::Sabotage(crate::tasks::place(to & 0xfefe)));
                }
            }
            PersonKind::Shaman => {
                let at = task_mut(world, tribe, index).i16_at(field::AT) as u16;
                if at_ease && !within(at, here, 5) {
                    huts::tell(world, id, Order::Walk(corner(at)));
                }
                cast_while_fighting(world, tribe, index, id);
            }
            _ => {
                if !at_ease {
                    continue;
                }
                let preacher = || {
                    enemies.iter().copied().find(|&enemy| {
                        world.things.get(enemy).map(|thing| thing.class)
                            == Some(ThingClass::Person(PersonKind::Preacher))
                    })
                };
                let enemy = match kind {
                    PersonKind::Firewarrior => preacher().or(enemies.first().copied()),
                    _ => enemies.first().copied(),
                };
                let to = match enemy {
                    Some(enemy) => half_of(world, enemy),
                    None => buildings
                        .first()
                        .and_then(|&building| front_of(world, building)),
                };
                if let Some(to) = to {
                    crate::to_attack::attack(world, id, to & 0xfefe);
                }
            }
        }
    }
    count
}
