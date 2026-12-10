//! A task of kind 8 (`0x4c5f70`): people sent after an enemy found on
//! the player's land. Watching the land makes it (`0x4c5cf0`), with the
//! enemy and its half cell, and counts the enemies about there into it
//! (`0x4f4030`); it picks people of four kinds to match them, gathers
//! them, sends them to fight about the place, and then keeps them on
//! whatever enemy stands nearest, until there is none.

use pop_world::computer::Task;
use pop_world::{BuildingKind, Order, PersonKind, State, ThingClass, ThingId, Tribe, World};

use crate::{huts, people, tasks};

mod stage {
    pub const BEGIN: u16 = 0;
    pub const GATHERING: u16 = 2;
    pub const PICKING: u16 = 3;
    pub const GATHERED: u16 = 4;
    pub const SENDING: u16 = 5;
    pub const FIGHTING: u16 = 6;
    pub const DONE: u16 = 7;
}

/// Where in its record the task keeps what it keeps.
mod field {
    /// How many it picked.
    pub const PICKED: usize = 0x00;
    /// How strong the enemies about the place are, by their kinds.
    pub const STRENGTH: usize = 0x04;
    /// Set to -1 once it has the flag; nothing seen reads it.
    pub const UNREAD: usize = 0x08;
    /// Whether the place is still where the enemy was first seen.
    pub const FIRST_PLACE: usize = 0x0c;
    /// The half cell it sends them to.
    pub const AT: usize = 0x10;
    /// The enemies about the place: braves and spies, warriors and
    /// shamans, firewarriors, preachers.
    pub const BRAVES: usize = 0x12;
    pub const WARRIORS: usize = 0x14;
    pub const FIREWARRIORS: usize = 0x16;
    pub const PREACHERS: usize = 0x18;
    /// How many of its own of each kind it wants.
    pub const WANT_BRAVES: usize = 0x1a;
    pub const WANT_WARRIORS: usize = 0x1c;
    pub const WANT_FIREWARRIORS: usize = 0x1e;
    pub const WANT_PREACHERS: usize = 0x20;
    /// How many enemies there are about the place.
    pub const ENEMIES: usize = 0x22;
    /// The kind it picks next, and whether it may try once more with
    /// those it could not find.
    pub const STEP: usize = 0x24;
    pub const AGAIN: usize = 0x25;
}

/// The kind of task.
pub(crate) const SEND_AFTER: u8 = 8;

/// The attribute that has the player train preachers to match the
/// enemy's.
const ATTRIBUTE_NO_PREACHERS: usize = 0x2e;

/// How long the player waits once it has its people.
const AFTER_GATHERING: u8 = 20;

/// How many enemy people and buildings it looks for about the place,
/// and over how many rings of cells.
const LOOKS_FOR: usize = 10;
const LOOKS_IN: u32 = 7;

/// What one of each kind counts for, as the enemy's strength (the byte
/// at `0x1f` of its kind's row at `0x5a7064`).
fn strength(kind: PersonKind) -> i32 {
    match kind {
        PersonKind::Brave | PersonKind::Preacher => 2,
        PersonKind::Warrior => 12,
        PersonKind::Spy => 1,
        PersonKind::Firewarrior => 10,
        PersonKind::Shaman => 8,
        _ => 0,
    }
}

fn task_mut(world: &mut World, tribe: Tribe, index: usize) -> &mut Task {
    &mut world.tribes[tribe.index()].computer.tasks[index]
}

/// Whether a thing is of a tribe the player's is at odds with: another
/// tribe's, not allied with it (`0x9608b6`), and not nobody's.
fn other_tribe(world: &World, tribe: Tribe, thing: &pop_world::Thing) -> bool {
    !world.allied(tribe, thing.tribe)
}

/// The enemies in the cells about a half cell (`0x4f4030`): braves and
/// spies, warriors and shamans, firewarriors, preachers, all of them,
/// and how strong they are by their kinds.
#[derive(Clone, Copy, Default)]
pub(crate) struct Enemies {
    pub braves: i16,
    pub warriors: i16,
    pub firewarriors: i16,
    pub preachers: i16,
    pub all: i16,
    pub power: i32,
}

/// Counts the enemies in the cells about a half cell, `reach` cells each
/// way (the first part of `0x4f4030`): people of another tribe, not
/// invisible. (People with flag `0x10000` of `0x0c` are counted too;
/// that flag is not ported.)
pub(crate) fn count_about(world: &World, tribe: Tribe, at: u16, reach: i32) -> Enemies {
    let mut found = Enemies::default();
    let side = reach * 2 + 1;
    let (x0, z0) = (
        (at as u8).wrapping_sub((reach * 2) as u8),
        ((at >> 8) as u8).wrapping_sub((reach * 2) as u8),
    );
    for dz in 0..side {
        for dx in 0..side {
            let x = x0.wrapping_add((dx * 2) as u8) >> 1;
            let z = z0.wrapping_add((dz * 2) as u8) >> 1;
            for id in world.things.in_cell(x as usize, z as usize) {
                let Some(thing) = world.things.get(id) else {
                    continue;
                };
                let ThingClass::Person(kind) = thing.class else {
                    continue;
                };
                if !other_tribe(world, tribe, thing)
                    || thing.person.is_some_and(|person| person.invisible != 0)
                {
                    continue;
                }
                match kind {
                    PersonKind::Brave | PersonKind::Spy => found.braves += 1,
                    PersonKind::Warrior | PersonKind::Shaman => found.warriors += 1,
                    PersonKind::Preacher => found.preachers += 1,
                    PersonKind::Firewarrior => found.firewarriors += 1,
                    _ => {}
                }
                found.all += 1;
                found.power += strength(kind);
            }
        }
    }
    found
}

/// Counts the enemies about a half cell into the task (see
/// [`count_about`]), and works out from them how many of its own of
/// each kind it wants (the rest of `0x4f4030`). With `preachers`, enemy
/// preachers are met: with none of its own they count as firewarriors to
/// be matched if it has firewarriors, and else the task wants nobody;
/// and unless the player says not to it trains preachers to match them.
pub(crate) fn count_enemies(
    world: &mut World,
    tribe: Tribe,
    index: usize,
    at: u16,
    reach: i32,
    preachers: bool,
) {
    let Enemies {
        braves,
        warriors,
        mut firewarriors,
        preachers: their_preachers,
        all: mut enemies,
        power,
    } = count_about(world, tribe, at, reach);
    if preachers && their_preachers != 0 {
        let own = world.tribes[tribe.index()].people;
        let own_preachers = own[PersonKind::Preacher as usize];
        if own_preachers == 0 {
            if own[PersonKind::Firewarrior as usize] != 0 {
                firewarriors += their_preachers;
            } else {
                enemies = 0;
            }
        }
        let computer = &world.tribes[tribe.index()].computer;
        if computer.attributes[ATTRIBUTE_NO_PREACHERS] == 0 && own_preachers < their_preachers {
            let training = BuildingKind::from_number(5).map_or(0, |temple| {
                crate::to_train::being_trained(world, tribe, temple, usize::MAX)
            });
            let short = (their_preachers as i32 - own_preachers as i32 - training).max(0);
            let spare = (own[PersonKind::Brave as usize] as i32 - 10).max(0);
            let count = spare.min(short * 2);
            if count != 0 {
                crate::ideas::train_now(world, tribe, count, 4);
            }
        }
    }
    let wanted = |count: i32| (count * 0x85 / 100) as i16;
    let task = task_mut(world, tribe, index);
    task.set_i32(field::STRENGTH, power);
    task.set_i16(field::BRAVES, braves);
    task.set_i16(field::WARRIORS, warriors);
    task.set_i16(field::FIREWARRIORS, firewarriors);
    task.set_i16(field::PREACHERS, their_preachers);
    task.set_i16(field::ENEMIES, enemies);
    task.set_i16(field::WANT_BRAVES, 0);
    task.set_i16(
        field::WANT_WARRIORS,
        wanted((braves as u16 >> 2) as i32 + warriors as u16 as i32),
    );
    task.set_i16(field::WANT_FIREWARRIORS, wanted(firewarriors as u16 as i32));
    task.set_i16(
        field::WANT_PREACHERS,
        (((firewarriors as u16 as i32 + warriors as u16 as i32) >> 2)
            + wanted(their_preachers as u16 as i32) as i32) as i16,
    );
}

/// Has a computer player that found an enemy send people after it, if
/// it wants to and has a task free (`0x462790`, `0x4f4030`): the task is
/// made with the enemy and its half cell, and is over at once if there
/// are no enemies about there.
pub(crate) fn send_after(world: &mut World, tribe: Tribe, enemy: u16, at: u16) {
    let Some(slot) = crate::ideas::free_task(&world.tribes[tribe.index()].computer) else {
        return;
    };
    if !crate::ideas::wants(world, tribe, SEND_AFTER) {
        return;
    }
    let task = task_mut(world, tribe, slot);
    tasks::begin(task, SEND_AFTER, [enemy as u32, at as u32, 0], stage::BEGIN);
    count_enemies(world, tribe, slot, at, 4, true);
    let task = task_mut(world, tribe, slot);
    if task.i16_at(field::ENEMIES) == 0 {
        tasks::end(task);
    }
}

/// A step of the task. Before it has gathered (stage 3), it is over once
/// the enemy is gone; after, unless it is given up.
///
/// * 0: the place is where the enemy was, and it may try again; on to 2.
/// * 2: once it has the flag, it picks from braves on (stage 3). (With
///   an attribute set and mana enough its shaman would cast at the
///   enemy, `0x4f25a0`; not ported.)
/// * 3: a kind a turn, braves, warriors, firewarriors, preachers, as
///   many as it wants of each (up to 100), the nearest: they wait for the
///   task. Once through, any it wanted and did not find are wanted as
///   firewarriors, or failing that warriors, and it goes through once
///   more. With nobody, it gives the flag up and is over; else the
///   player waits [`AFTER_GATHERING`].
/// * 4, 5: preachers walk to a free place by the place; the rest are
///   sent to fight about it, and all are let go.
/// * 6: those still with it and done fighting are let go; the first to
///   be fighting moves the place there for all. Those at ease go after
///   the nearest enemy, or failing that enemy building, about the place;
///   with neither, all walk back to the middle of the land and the task
///   is over, as it is once nobody is left with it.
/// * 7: all it held are let go, and it is over.
pub(crate) fn step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    if task.stage < stage::PICKING {
        let enemy = ThingId(task.made_with[0] as u16 as u32);
        if enemy.0 == 0 || world.things.get(enemy).is_none() {
            task_mut(world, tribe, index).stage = stage::DONE;
        }
    } else if task.flags & 2 != 0 {
        task_mut(world, tribe, index).stage = stage::DONE;
    }
    let task = world.tribes[tribe.index()].computer.tasks[index];
    match task.stage {
        stage::BEGIN | stage::GATHERING => {
            let task = task_mut(world, tribe, index);
            if task.stage == stage::BEGIN {
                let at = task.made_with[1] as u16 as i16;
                task.set_i16(field::AT, at);
                task.set_i32(field::FIRST_PLACE, 1);
                task.set_u8(field::AGAIN, 1);
                task.stage = stage::GATHERING;
            }
            if tasks::gather(&mut world.tribes[tribe.index()].computer, index) {
                let task = task_mut(world, tribe, index);
                task.set_i32(field::PICKED, 0);
                task.set_i32(field::UNREAD, -1);
                task.set_u8(field::STEP, 0);
                task.stage = stage::PICKING;
            }
        }
        stage::PICKING => picking(world, tribe, index),
        stage::GATHERED => task_mut(world, tribe, index).stage = stage::SENDING,
        stage::SENDING => sending(world, tribe, index),
        stage::FIGHTING => fighting(world, tribe, index),
        stage::DONE => over(world, tribe, index),
        _ => {}
    }
}

/// Picks the next kind it wants (stage 3).
fn picking(world: &mut World, tribe: Tribe, index: usize) {
    loop {
        let task = task_mut(world, tribe, index);
        let step = task.u8_at(field::STEP);
        if step >= 5 {
            break;
        }
        task.set_u8(field::STEP, step + 1);
        let (kind, want) = match step {
            0 => (PersonKind::Brave, field::WANT_BRAVES),
            1 => (PersonKind::Warrior, field::WANT_WARRIORS),
            2 => (PersonKind::Firewarrior, field::WANT_FIREWARRIORS),
            3 => (PersonKind::Preacher, field::WANT_PREACHERS),
            _ => continue,
        };
        let count = task.i16_at(want).min(100);
        if count == 0 {
            continue;
        }
        let at = task.i16_at(field::AT) as u16;
        let how =
            tasks::picking::GUARDING | tasks::picking::BUILDING | tasks::picking::NOT_IN_TOWERS;
        let picked = tasks::pick(world, tribe, kind, at, count as u8, how, None);
        if !picked.is_empty() {
            let task = task_mut(world, tribe, index);
            let n = picked.len() as i32;
            task.set_i32(field::PICKED, task.i32_at(field::PICKED) + n);
            for &id in &picked {
                let Some(mut thing) = world.things.get(id).cloned() else {
                    continue;
                };
                if !thing
                    .person
                    .is_some_and(|person| people::past_saving(person.state))
                {
                    people::enter(world, &mut thing, State::TO_TASK);
                }
                if let Some(person) = thing.person.as_mut() {
                    person.held = index as u8 + 1;
                }
                world.things.put_back(thing);
            }
            // Those found are no longer wanted; but firewarriors, as
            // the original has it, are wanted the more.
            let task = task_mut(world, tribe, index);
            let n = n as i16;
            match kind {
                PersonKind::Firewarrior => task.set_i16(want, task.i16_at(want).wrapping_add(n)),
                _ => task.set_i16(want, task.i16_at(want).wrapping_sub(n)),
            }
        }
        if step + 1 != 5 {
            return;
        }
        break;
    }
    let task = task_mut(world, tribe, index);
    if task.u8_at(field::STEP) != 5 {
        return;
    }
    if task.u8_at(field::AGAIN) != 0 {
        let left = [
            field::WANT_PREACHERS,
            field::WANT_BRAVES,
            field::WANT_WARRIORS,
            field::WANT_FIREWARRIORS,
        ]
        .iter()
        .map(|&at| task.i16_at(at) as u16 as u32)
        .sum::<u32>() as u16 as i16;
        if left != 0 {
            task.set_u8(field::STEP, 0);
            task.set_i16(field::WANT_BRAVES, 0);
            task.set_i16(field::WANT_PREACHERS, 0);
            if task.i16_at(field::WANT_FIREWARRIORS) == 0 {
                task.set_i16(field::WANT_FIREWARRIORS, left);
                return;
            }
            if task.i16_at(field::WANT_WARRIORS) == 0 {
                task.set_i16(field::WANT_WARRIORS, left);
                return;
            }
        }
        task.set_u8(field::AGAIN, 0);
    }
    if task.i32_at(field::PICKED) == 0 {
        tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
        task_mut(world, tribe, index).stage = stage::DONE;
        return;
    }
    task.stage = stage::GATHERED;
    world.tribes[tribe.index()].computer.gathered_wait = AFTER_GATHERING;
}

/// Sends those it gathered (stage 5).
fn sending(world: &mut World, tribe: Tribe, index: usize) {
    let at = task_mut(world, tribe, index).i16_at(field::AT) as u16;
    if let Some(free) = crate::to_wild::free_near(world, at) {
        let walk = Order::Walk(tasks::place(free));
        tasks::send(world, tribe, &[walk], Some(PersonKind::Preacher));
        tasks::let_go(world, tribe, Some(PersonKind::Preacher));
    }
    let attack = Order::Attack {
        cell: (at as u8, (at >> 8) as u8),
        reach: (2, 2),
    };
    tasks::done_gathering(&mut world.tribes[tribe.index()].computer, index);
    tasks::send(world, tribe, &[attack], None);
    tasks::let_go(world, tribe, None);
    task_mut(world, tribe, index).stage = stage::FIGHTING;
}

/// The half cell a thing is in, made even.
fn half_cell(pos: pop_world::WorldPos) -> u16 {
    ((pos.z & 0xfe00) | ((pos.x >> 8) & 0xfe)) as u16
}

/// Up to [`LOOKS_FOR`] enemy buildings and people about a half cell: in
/// its cell, and then in the square rings about it, until it has as
/// many of both (`0x4f5950`). A spy in the tribe's own colours is passed
/// over.
pub(crate) fn enemies_about(world: &World, tribe: Tribe, at: u16) -> (Vec<ThingId>, Vec<ThingId>) {
    let (mut buildings, mut people) = (Vec::new(), Vec::new());
    let look = |cell: u16, buildings: &mut Vec<ThingId>, people: &mut Vec<ThingId>| {
        let (x, z) = ((cell & 0xff) as usize >> 1, (cell >> 8) as usize >> 1);
        for id in world.things.in_cell(x, z) {
            let Some(thing) = world.things.get(id) else {
                continue;
            };
            match thing.class {
                ThingClass::Person(kind) => {
                    let Some(person) = thing.person else {
                        continue;
                    };
                    if matches!(kind, PersonKind::Wild | PersonKind::AngelOfDeath)
                        || person.state == State(23)
                        || person.invisible != 0
                        || crate::people::looks_like(thing, tribe)
                        || !other_tribe(world, tribe, thing)
                    {
                        continue;
                    }
                    if people.len() < LOOKS_FOR {
                        people.push(id);
                    }
                }
                ThingClass::Building(_) => {
                    if other_tribe(world, tribe, thing) && buildings.len() < LOOKS_FOR {
                        buildings.push(id);
                    }
                }
                _ => {}
            }
        }
    };
    look(at, &mut buildings, &mut people);
    let rings = (LOOKS_IN + 1) * LOOKS_IN * 4 - 1;
    for index in 0..rings {
        let (dx, dz) = crate::rings::square(index);
        let x = (at as u8).wrapping_add((dx * 2) as u8);
        let z = ((at >> 8) as u8).wrapping_add((dz * 2) as u8);
        look((z as u16) << 8 | x as u16, &mut buildings, &mut people);
        if buildings.len() >= LOOKS_FOR && people.len() >= LOOKS_FOR {
            break;
        }
    }
    (buildings, people)
}

/// Whether one is done fighting where it was sent (`0x4f39f0`): in state
/// 33, at stage 3, or at stage 2 with its activity 5 or more.
pub(crate) fn done_fighting(person: &pop_world::Person) -> bool {
    person.state == State(33) && (person.stage == 3 || (person.stage == 2 && person.activity >= 5))
}

/// Keeps those it sent after the enemies about the place (stage 6).
fn fighting(world: &mut World, tribe: Tribe, index: usize) {
    let held = index as u8 + 1;
    let at = task_mut(world, tribe, index).i16_at(field::AT) as u16;
    let (buildings, enemies) = enemies_about(world, tribe, at);
    let mut left = 0;
    for id in tasks::people_of(world, tribe) {
        let Some(thing) = world.things.get(id) else {
            continue;
        };
        let Some(person) = thing.person else {
            continue;
        };
        if person.held != held {
            continue;
        }
        let here = half_cell(thing.pos);
        let task = task_mut(world, tribe, index);
        if task.i32_at(field::FIRST_PLACE) != 0 && matches!(person.state, State(25) | State(29)) {
            // The first to be fighting: the place is where it is, for
            // all of them.
            task.set_i32(field::FIRST_PLACE, 0);
            task.set_i16(field::AT, here as i16);
            for other in tasks::people_of(world, tribe) {
                if world
                    .things
                    .get(other)
                    .and_then(|it| it.person)
                    .is_some_and(|person| person.held == held)
                {
                    attack(world, other, here);
                }
            }
        }
        let Some(thing) = world.things.get(id) else {
            continue;
        };
        let Some(person) = thing.person else {
            continue;
        };
        if done_fighting(&person) {
            let Some(mut thing) = world.things.get(id).cloned() else {
                continue;
            };
            crate::guard::let_go(world, &thing);
            if let Some(motion) = thing.motion.as_mut() {
                people::settle(motion);
            }
            if let (ThingClass::Person(kind), Some(person)) = (thing.class, thing.person.as_mut()) {
                person.held = 0;
                if !people::past_saving(person.state) {
                    let state = people::default_state(world, kind);
                    people::enter(world, &mut thing, state);
                }
            }
            world.things.put_back(thing);
        }
        left += 1;
        let Some(person) = world.things.get(id).and_then(|thing| thing.person) else {
            continue;
        };
        if person.state.looks_up() {
            let target = if let Some(&enemy) = enemies.first() {
                world.things.get(enemy).map(|it| half_cell(it.pos))
            } else if let Some(&building) = buildings.first() {
                crate::build::building_front_and_yard(world, building)
                    .map(|(front, _)| half_cell(front))
            } else {
                None
            };
            if let Some(target) = target {
                attack(world, id, target);
            }
        }
    }
    if left == 0 {
        task_mut(world, tribe, index).stage = stage::DONE;
    }
    if buildings.is_empty() && enemies.is_empty() {
        let middle = crate::to_build::middle(&world.tribes[tribe.index()].computer);
        let back = pop_world::WorldPos::new((middle & 0xfe) << 8, middle & 0xfe00);
        for id in tasks::people_of(world, tribe) {
            if world
                .things
                .get(id)
                .and_then(|it| it.person)
                .is_some_and(|person| person.held == held)
            {
                huts::tell(world, id, Order::Walk(back));
            }
        }
        task_mut(world, tribe, index).stage = stage::DONE;
    }
}

/// Tells one to go and fight about a half cell, in place of what it was
/// doing (`0x43b540`).
pub(crate) fn attack(world: &mut World, id: ThingId, at: u16) {
    let order = Order::Attack {
        cell: (at as u8, (at >> 8) as u8),
        reach: (4, 4),
    };
    huts::tell(world, id, order);
}

/// The task is over: those it held are no longer, and it lets go of any
/// it gathered (`0x4f2520`, `0x4f6840`).
fn over(world: &mut World, tribe: Tribe, index: usize) {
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
    tasks::let_go_task(world, tribe, index);
    tasks::end(task_mut(world, tribe, index));
}
