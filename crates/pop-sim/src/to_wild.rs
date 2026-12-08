//! A task of kind 2 (`0x4c7370`): a computer player's shaman goes to
//! where the wild men are thickest and casts Convert at them.
//!
//! The place is the middle of the square of the world, within reach of
//! the middle of the tribe's land, with the most wild men at the last
//! count of them (or a marker the script gave). From the first cell
//! near it free to rest in that she has a way to, she is gathered and
//! sent to walk there. On the way she moves her goal to where more wild
//! men are, and casts once there are enough of them near her or within
//! her reach; with none left there, or after a long while, she gives up.

use pop_world::computer::flags;
use pop_world::{Order, PersonKind, State, Thing, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::{census, guard, huts, ideas, people, routes, spells, tasks};

mod stage {
    pub const BEGIN: u16 = 0;
    pub const CHECKING: u16 = 2;
    pub const DONE: u16 = 3;
    pub const WAITING: u16 = 4;
    pub const GATHERING: u16 = 5;
    pub const GATHERED: u16 = 6;
    pub const SENDING: u16 = 7;
    pub const GOING: u16 = 8;
}

/// Where in its record the task keeps what it is at.
mod field {
    /// The half cell she goes to.
    pub const AT: usize = 0x00;
    /// Set as a task of kind 0 has them, though this one does not read
    /// them.
    pub const LAST: usize = 0x02;
    pub const NEXT: usize = 0x04;
    pub const A_TURN: usize = 0x0a;
    /// Counts up while she is on her way.
    pub const WAITED: usize = 0x08;
}

/// The spell she casts.
const CONVERT: u8 = 17;

/// What the waits add up to before she gives up.
const WAITED_FOR: u16 = 600;

/// How long the player waits once it has her.
const AFTER_GATHERING: u8 = 20;

/// The attribute that says how far from the middle of the tribe's land
/// she looks for wild men, in half cells.
const ATTRIBUTE_REACH: usize = 0;

/// How many cells round a half cell wild men are counted.
const ABOUT: i32 = 3;

/// How far, in half cells, from her goal she looks for more wild men.
const MOVES: [(i8, i8); 4] = [(6, 0), (-6, 0), (0, 6), (0, -6)];

/// With so few wild men about her goal, she casts at it only with more
/// about herself.
const FEW: i32 = 3;
const ENOUGH_ABOUT_HER: i32 = 4;

fn task_mut(world: &mut World, tribe: Tribe, index: usize) -> &mut pop_world::computer::Task {
    &mut world.tribes[tribe.index()].computer.tasks[index]
}

/// A step of the task. Without a shaman, or with her held to another
/// task, it ends.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let shaman = spells::shaman(world, tribe);
    let free = shaman
        .and_then(|id| world.things.get(id))
        .and_then(|thing| thing.person)
        .is_some_and(|person| person.held == 0);
    if !free {
        task_mut(world, tribe, index).stage = stage::DONE;
    }
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let at = task.i16_at(field::AT) as u16;
    match task.stage {
        stage::BEGIN => begin(world, tribe, index),
        stage::CHECKING => {
            let Some(shaman) = shaman else {
                return;
            };
            let Some(cell) = free_near(world, at) else {
                task_mut(world, tribe, index).stage = stage::DONE;
                return;
            };
            task_mut(world, tribe, index).set_i16(field::AT, cell as i16);
            // With boats or balloons a way there is not needed.
            let next = if vehicles(world, tribe) != 0 || can_get_to(world, shaman, cell) {
                stage::WAITING
            } else {
                stage::DONE
            };
            task_mut(world, tribe, index).stage = next;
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
            let Some(id) = shaman.filter(|&id| world.things.get(id).is_some_and(ideas::at_ease))
            else {
                task_mut(world, tribe, index).stage = stage::DONE;
                return;
            };
            task_mut(world, tribe, index).stage = stage::GATHERED;
            if let Some(mut thing) = world.things.get(id).cloned() {
                if !thing
                    .person
                    .is_some_and(|person| people::past_saving(person.state))
                {
                    people::enter(world, &mut thing, State::TO_TASK);
                }
                world.things.put_back(thing);
            }
            world.tribes[tribe.index()].computer.gathered_wait = AFTER_GATHERING;
        }
        stage::GATHERED => task_mut(world, tribe, index).stage = stage::SENDING,
        stage::SENDING => {
            tasks::send(world, tribe, &[Order::Walk(tasks::place(at))], None);
            let computer = &mut world.tribes[tribe.index()].computer;
            tasks::done_gathering(computer, index);
            let task = &mut computer.tasks[index];
            task.set_i16(field::WAITED, 0);
            task.stage = stage::GOING;
        }
        stage::GOING => {
            if let Some(shaman) = shaman {
                going(world, tribe, index, shaman);
            }
        }
        _ => {}
    }
}

/// Where she is to go: a marker the script gave, once, or else where
/// the most wild men are.
fn begin(world: &mut World, tribe: Tribe, index: usize) {
    let computer = &mut world.tribes[tribe.index()].computer;
    let mut at = crate::to_build::middle(computer);
    let found = if computer.flags & flags::MARKER != 0 {
        at = computer.marker;
        computer.flags &= !flags::MARKER;
        true
    } else {
        let reach = computer.attributes[ATTRIBUTE_REACH] as i32;
        most_wild(world, &mut at, 0, reach)
    };
    let task = task_mut(world, tribe, index);
    task.set_i16(field::AT, at as i16);
    if !found {
        task.stage = stage::DONE;
        return;
    }
    task.stage = stage::CHECKING;
    task.set_i16(field::LAST, 0);
    task.set_i16(field::NEXT, 360);
    task.set_u8(field::A_TURN, 20);
}

/// The square of the world with the most wild men at the last count, of
/// those whose middle is from `near` to `far` half cells from a half
/// cell, the short way round, the nearer of equals (`0x4f87f0`). It
/// gives the middle of the wild men in it now, in half cells; false if
/// there are none.
fn most_wild(world: &World, at: &mut u16, near: i32, far: i32) -> bool {
    let from = *at;
    let (mut most, mut nearest, mut best) = (0, i32::MAX, None);
    for (zone, &count) in world.wild_zones.iter().enumerate() {
        let count = count as i32;
        if count == 0 || count < most {
            continue;
        }
        let middle_x = (zone % 8) as i32 * 32 + 16;
        let middle_z = (zone / 8) as i32 * 32 + 16;
        let along = |a: u8, b: i32| {
            let d = (a as i32 - b).abs();
            if d >= 0x81 { 0x100 - d } else { d }
        };
        let (dx, dz) = (
            along(from as u8, middle_x),
            along((from >> 8) as u8, middle_z),
        );
        let apart = crate::fights::square_root((dx * dx + dz * dz) as u32) as i32;
        if apart < near || apart > far {
            continue;
        }
        if count > most || apart < nearest {
            (most, nearest, best) = (count, apart, Some(zone));
        }
    }
    let Some(zone) = best else {
        return false;
    };
    let (mut count, mut x, mut z) = (0, 0, 0);
    for thing in world.things.iter() {
        if thing.class == ThingClass::Person(PersonKind::Wild)
            && !thing.dormant
            && census::zone(thing.pos) == zone
        {
            count += 1;
            x += ((thing.pos.x >> 8) & 0xfe) as u32;
            z += ((thing.pos.z >> 8) & 0xfe) as u32;
        }
    }
    if count == 0 {
        return false;
    }
    *at = ((z / count) as u8 as u16) << 8 | (x / count) as u8 as u16;
    true
}

/// The middle of a half cell's cell.
fn middle_of(cell: u16) -> WorldPos {
    WorldPos::new(((cell & 0xfe) + 1) << 8, ((cell >> 8 & 0xfe) + 1) << 8)
}

/// The half cell itself if its cell is free to rest in, or else the
/// first of the 24 round it that is (`0x4f5d30`).
fn free_near(world: &World, at: u16) -> Option<u16> {
    if crate::followers::free_to_rest(world, middle_of(at)) {
        return Some(at);
    }
    (0..0x18).find_map(|index| {
        let (dx, dz) = crate::rings::square(index);
        let x = (at as u8).wrapping_add((dx * 2) as u8);
        let z = ((at >> 8) as u8).wrapping_add((dz * 2) as u8);
        let cell = (z as u16) << 8 | x as u16;
        crate::followers::free_to_rest(world, middle_of(cell)).then_some(cell)
    })
}

/// How many boats and balloons the tribe has (`0x4f6af0`).
fn vehicles(world: &World, tribe: Tribe) -> usize {
    world
        .things
        .iter()
        .filter(|thing| matches!(thing.class, ThingClass::Vehicle(_)) && thing.tribe == Some(tribe))
        .count()
}

/// Whether she has a way from where she stands to the middle of a half
/// cell's cell, leaving the route made (`0x4f3a70`); without one, she is
/// not taken to have found there is none.
fn can_get_to(world: &mut World, shaman: ThingId, cell: u16) -> bool {
    let Some(mut thing) = world.things.get(shaman).cloned() else {
        return false;
    };
    let from = WorldPos::new(thing.pos.x & 0xff00, thing.pos.z & 0xff00);
    let found = routes::try_way_from(world, &mut thing, from, middle_of(cell));
    if !found && let Some(motion) = thing.motion.as_mut() {
        motion.no_way = false;
    }
    world.things.put_back(thing);
    found
}

/// How many wild men there are in the cells round a half cell, as many
/// each way as given (`0x4f79d0`).
fn wild_about(world: &World, at: u16, cells: i32) -> i32 {
    let mut count = 0;
    for dz in -cells..=cells {
        for dx in -cells..=cells {
            let x = (at as u8).wrapping_add((dx * 2) as u8);
            let z = ((at >> 8) as u8).wrapping_add((dz * 2) as u8);
            count += world
                .things
                .in_cell((x >> 1) as usize, (z >> 1) as usize)
                .filter_map(|id| world.things.get(id))
                .filter(|thing| thing.class == ThingClass::Person(PersonKind::Wild))
                .count() as i32;
        }
    }
    count
}

/// The half cell a thing stands in.
fn half_cell(thing: &Thing) -> u16 {
    (thing.pos.z & 0xfe00) | ((thing.pos.x >> 8) & 0xfe)
}

/// A step on her way.
fn going(world: &mut World, tribe: Tribe, index: usize, shaman: ThingId) {
    let in_use = world.tribes[tribe.index()]
        .computer
        .tasks
        .iter()
        .filter(|task| task.in_use())
        .count() as u16;
    let task = task_mut(world, tribe, index);
    let mut at = task.i16_at(field::AT) as u16;
    let waited = (task.i16_at(field::WAITED) as u16).wrapping_add(in_use);
    task.set_i16(field::WAITED, waited as i16);
    let mut best = wild_about(world, at, ABOUT);
    if waited > WAITED_FOR {
        stand_down(world, shaman);
        task_mut(world, tribe, index).stage = stage::DONE;
        return;
    }
    // Her goal moves to where more are.
    let from = at;
    for (dx, dz) in MOVES {
        let x = (from as u8).wrapping_add(dx as u8);
        let z = ((from >> 8) as u8).wrapping_add(dz as u8);
        let cell = (z as u16) << 8 | x as u16;
        let count = wild_about(world, cell, ABOUT);
        if best < count {
            (at, best) = (cell, count);
        }
    }
    task_mut(world, tribe, index).set_i16(field::AT, at as i16);
    let Some(me) = world.things.get(shaman).cloned() else {
        return;
    };
    let cost = world.rules.spells[CONVERT as usize].cost;
    let mana = world.tribes[tribe.index()].mana_pool;
    let at_ease = me.person.is_some_and(|person| person.state.looks_up());
    if !at_ease && best <= FEW {
        // On her way with few there, she casts if there are enough about
        // her.
        if wild_about(world, half_cell(&me), ABOUT) <= ENOUGH_ABOUT_HER
            || !spells::may_cast(world, tribe, &me)
            || mana < cost
            || !spells::may_cast_more(world, tribe, CONVERT)
        {
            return;
        }
    } else if best != 0 {
        // Within her reach of the goal, she casts.
        let apart = crate::to_hut::apart(at, half_cell(&me));
        let reach = spells::reach_in_cells(world, CONVERT, &me);
        if !spells::may_cast(world, tribe, &me)
            || mana < cost
            || reach * reach < apart
            || !spells::may_cast_more(world, tribe, CONVERT)
        {
            return;
        }
    } else {
        // None left there: she gives up.
        stand_down(world, shaman);
        task_mut(world, tribe, index).stage = stage::DONE;
        return;
    }
    spells::computer_cast(world, tribe, CONVERT, at);
    huts::tell(world, shaman, Order::Walk(me.pos));
    task_mut(world, tribe, index).stage = stage::DONE;
}

/// She gives up going (unless she is in a vehicle; and whether it is
/// the one she is in, by its `0x7a` and her `0x24`, is not looked into):
/// she lets go of her orders (`0x436ca0`), forgets going round things
/// (`0x4e9b40`), is herself again and rests in the middle of the cell
/// she stands in, or of the yard of a building there (`0x4044b0`).
fn stand_down(world: &mut World, shaman: ThingId) {
    let Some(mut thing) = world.things.get(shaman).cloned() else {
        return;
    };
    let aboard = thing
        .person
        .and_then(|person| person.vehicle)
        .is_some_and(|vehicle| world.things.get(vehicle).is_some());
    if aboard {
        return;
    }
    guard::let_go(world, &thing);
    if let Some(motion) = thing.motion.as_mut() {
        people::settle(motion);
    }
    if let (ThingClass::Person(kind), Some(person)) = (thing.class, thing.person)
        && !people::past_saving(person.state)
    {
        let state = people::default_state(world, kind);
        people::enter(world, &mut thing, state);
    }
    let rest = people::cell_middle(huts::rest_at(world, thing.pos));
    if let Some(person) = thing.person.as_mut() {
        person.rest = rest;
        person.spot_slot = 0;
        person.spot_sharers = 0;
    }
    world.things.put_back(thing);
}
