//! What a computer player has under way: up to ten tasks, each carried
//! out a step at a time, one task a turn in turn (`0x4623e0`). A task
//! that gathers people does so alone: it holds the player's flag
//! [`flags::GATHERING`] while it does.
//!
//! The kinds ported are 0 (laying out a building), 1 (bringing it
//! wood), 2 (the shaman after wild men), 3 (someone idle into a hut), 5
//! (people going back home), 6 (training), 7 (someone into a guard
//! tower), 8 (after an enemy found on the land), 9 (watching the land), `0xb` (preaching at a marker) and
//! [`TO_MARKERS`] (`0x4cedd0`);
//! a task of another kind takes no steps.

use pop_world::computer::{Computer, TASKS, TO_MARKERS, Task, flags};
use pop_world::{Order, PersonKind, State, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::{build, busy, people};

/// The steps of a task that sends people to markers.
mod stage {
    pub const BEGIN: u16 = 0;
    pub const WAITING: u16 = 2;
    pub const GATHERING: u16 = 3;
    pub const GATHERED: u16 = 4;
    pub const SENDING: u16 = 5;
    pub const NEXT: u16 = 6;
}

/// Where a task that sends people to markers keeps what it has, in its
/// record.
mod field {
    /// A place to go instead of the first marker, or -1 (`i32`).
    pub const TARGET: usize = 0x00;
    /// How many people it has gathered (`i32`).
    pub const GATHERED: usize = 0x04;
    /// For each of up to four entries, the marker to go to, or -1
    /// (`i16` each); and the one after it.
    pub const FIRST: usize = 0x08;
    pub const SECOND: usize = 0x10;
    /// For each kind of person, braves, warriors, firewarriors and
    /// preachers, how many to send for each entry (four bytes each).
    pub const PEOPLE: usize = 0x18;
    /// How many kinds of person it has looked for so far.
    pub const TRIED: usize = 0x28;
    /// Which entry it is at.
    pub const ENTRY: usize = 0x29;
    /// Those it sends are held to it.
    pub const HOLD: usize = 0x2a;
}

fn first(task: &Task, entry: usize) -> i16 {
    task.i16_at(field::FIRST + 2 * entry)
}

fn second(task: &Task, entry: usize) -> i16 {
    task.i16_at(field::SECOND + 2 * entry)
}

/// How many of a kind of person, by its place in [`KINDS`], to send for
/// an entry.
fn wanted(task: &Task, kind: usize, entry: usize) -> u8 {
    task.u8_at(field::PEOPLE + 4 * kind + entry)
}

fn set_wanted(task: &mut Task, kind: usize, entry: usize, count: u8) {
    task.set_u8(field::PEOPLE + 4 * kind + entry, count);
}

/// How long the player waits once a task has gathered its people.
const AFTER_GATHERING: u8 = 20;

/// What the task does with those it sends, held to it.
const HELD: u8 = 99;

/// The people of each kind a task asks for, in its order: braves,
/// warriors, firewarriors and preachers.
const KINDS: [PersonKind; 4] = [
    PersonKind::Brave,
    PersonKind::Warrior,
    PersonKind::Firewarrior,
    PersonKind::Preacher,
];

/// Makes a task that sends people to the places of up to four of the
/// player's entries (`0x4e6550`), if it has room for one.
pub(crate) fn to_markers(world: &mut World, tribe: Tribe, entries: [i32; 4], hold: bool) {
    let computer = &mut world.tribes[tribe.index()].computer;
    let Some(index) = computer.tasks.iter().position(|task| !task.in_use()) else {
        return;
    };
    let given = computer.entries;
    let task = &mut computer.tasks[index];
    begin(task, TO_MARKERS, [0; 3], stage::BEGIN);
    for (at, &entry) in entries.iter().enumerate() {
        task.set_i16(field::FIRST + 2 * at, -1);
        if entry == -1 {
            continue;
        }
        // (The original reads past the entries for a number beyond them.)
        let entry = given.get(entry as usize).copied().unwrap_or_default();
        task.set_i16(field::FIRST + 2 * at, entry.markers[0] as i16);
        task.set_i16(field::SECOND + 2 * at, entry.markers[1] as i16);
        for (kind, &count) in entry.people.iter().enumerate() {
            set_wanted(task, kind, at, count);
        }
    }
    task.set_u8(field::ENTRY, 0);
    task.set_u8(field::HOLD, hold as u8);
    task.set_i32(field::TARGET, -1);
}

/// Makes a task that sends people to guard between two markers, or about
/// one, as the script's commands `0x37` and `0x38` give them (`0x4e6470`),
/// if there is room for one. (With ghosts, `0x32` 1, it takes anyone: not
/// ported, and no level asks for it.)
pub(crate) fn guard_markers(
    world: &mut World,
    tribe: Tribe,
    markers: [i32; 2],
    people: [i32; 4],
) {
    let computer = &mut world.tribes[tribe.index()].computer;
    let Some(index) = computer.tasks.iter().position(|task| !task.in_use()) else {
        return;
    };
    let task = &mut computer.tasks[index];
    begin(task, TO_MARKERS, [0; 3], stage::BEGIN);
    for entry in 0..4 {
        task.set_i16(field::FIRST + 2 * entry, -1);
    }
    task.set_i16(field::FIRST, markers[0] as i16);
    task.set_i16(field::SECOND, markers[1] as i16);
    for (kind, count) in people.into_iter().enumerate() {
        set_wanted(task, kind, 0, count.clamp(0, 100) as u8);
    }
    task.set_u8(field::ENTRY, 0);
    task.set_u8(field::HOLD, 0);
    task.set_i32(field::TARGET, -1);
}

/// Makes a task send firewarriors to a half cell (at the end of
/// `0x4615f0`): as many as asked, as for the first marker, but to the
/// half cell instead.
pub(crate) fn firewarriors_to(task: &mut Task, at: u16, count: u8) {
    begin(task, TO_MARKERS, [0; 3], stage::BEGIN);
    task.set_i32(field::TARGET, at as i32);
    for entry in 0..4 {
        task.set_i16(field::FIRST + 2 * entry, -1);
    }
    task.set_i16(field::FIRST, 0);
    task.set_i16(field::SECOND, -1);
    for (kind, &person) in KINDS.iter().enumerate() {
        let count = if person == PersonKind::Firewarrior {
            count
        } else {
            0
        };
        set_wanted(task, kind, 0, count);
    }
    task.set_u8(field::ENTRY, 0);
    task.set_u8(field::HOLD, 0);
}

/// Puts a task to use as a kind (`0x462790`), made with three numbers
/// and at a stage. What it had is left, but for a field or two by its
/// kind (`0x462ca0`).
pub(crate) fn begin(task: &mut Task, kind: u8, made_with: [u32; 3], stage: u16) {
    task.flags = (task.flags | 1) & !2;
    task.kind = kind;
    task.made_with = made_with;
    task.stage = stage;
    match kind {
        1 | 3 => task.set_i16(0x06, 0),
        9 => task.set_i16(0x0a, 0),
        0xd => task.set_i32(0x00, 0),
        0x11 => {
            task.set_i16(0x18, 0);
            task.set_i16(0x16, 0);
        }
        0x12 => {
            task.made_with[0] = 0;
            task.set_i16(0x18, 0);
        }
        0x13 => task.set_i16(0x16, 0),
        _ => {}
    }
}

/// Ends a task (`0x462770`).
pub(crate) fn end(task: &mut Task) {
    task.flags &= !3;
}

/// Marks the player's tasks whose things are gone as given up (bit 2 of
/// their flags), before its script runs (`0x461f90`, by the kind's entry
/// at `0x4623bf`). A thing is gone when nothing is there by its number;
/// one asked for by `made_with[0]` is gone at number 0 too.
pub(crate) fn mark_gone(world: &mut World, tribe: Tribe) {
    let there = |id: u32| id & 0xffff != 0 && world.things.get(ThingId(id & 0xffff)).is_some();
    let no_shaman = crate::spells::shaman(world, tribe).is_none();
    let mut tasks = world.tribes[tribe.index()].computer.tasks;
    for task in tasks.iter_mut().filter(|task| task.in_use()) {
        // A field naming a thing: gone, if it names one at all.
        let gone_at = |task: &Task, at: usize| {
            let id = task.i16_at(at) as u16 as u32;
            id != 0 && !there(id)
        };
        let first_gone = |task: &Task| !there(task.made_with[0]);
        let gone = match task.kind {
            1 => gone_at(task, 0x06),
            3 => gone_at(task, 0x06) || first_gone(task),
            6 | 7 | 0x10 => first_gone(task),
            8 => task.stage <= 2 && first_gone(task),
            9 => {
                if gone_at(task, 0x0a) {
                    task.set_i16(0x0a, 0);
                }
                false
            }
            0xb => !matches!(task.stage, 2 | 3) && first_gone(task),
            0xd => {
                let id = task.i32_at(0x00) as u32;
                (id != 0 && !there(id)) || first_gone(task)
            }
            // Kind `0xe`: with no shaman (`0x4f25a0`).
            crate::to_cast::KIND => no_shaman,
            0xf => task.stage >= 5 && first_gone(task),
            0x11 => gone_at(task, 0x18) || gone_at(task, 0x16) || first_gone(task),
            0x12 => {
                let id = task.made_with[0];
                gone_at(task, 0x18) || (id != 0 && !there(id))
            }
            0x13 => gone_at(task, 0x18) || gone_at(task, 0x16),
            0x14 => {
                if first_gone(task) {
                    task.made_with[0] = 0;
                }
                false
            }
            _ => false,
        };
        if gone {
            task.flags |= 2;
        }
    }
    world.tribes[tribe.index()].computer.tasks = tasks;
}

/// The player's turn at its tasks: the next in use, from where it left
/// off, takes a step.
pub(crate) fn turn(world: &mut World, tribe: Tribe) {
    let computer = &mut world.tribes[tribe.index()].computer;
    let mut looked = 0;
    while looked < TASKS {
        if computer.tasks[computer.next_task as usize % TASKS].in_use() {
            break;
        }
        looked += 1;
        computer.next_task = (computer.next_task + 1) % TASKS as u8;
    }
    if looked != TASKS {
        let index = computer.next_task as usize % TASKS;
        match computer.tasks[index].kind {
            0 => crate::to_build::step(world, tribe, index),
            1 => crate::to_wood::step(world, tribe, index),
            2 => crate::to_wild::step(world, tribe, index),
            3 => crate::to_hut::step(world, tribe, index),
            crate::to_haunt::KIND => crate::to_haunt::step(world, tribe, index),
            5 => crate::to_home::step(world, tribe, index),
            6 => crate::to_train::step(world, tribe, index),
            7 => crate::to_tower::step(world, tribe, index),
            8 => crate::to_attack::step(world, tribe, index),
            9 => crate::watch::step(world, tribe, index),
            0xb => crate::to_preach::step(world, tribe, index),
            crate::to_raid::KIND => crate::to_raid::step(world, tribe, index),
            crate::to_cast::KIND => crate::to_cast::step(world, tribe, index),
            0xf => crate::to_guard::step(world, tribe, index),
            0x10 => crate::to_crew::step(world, tribe, index),
            0x11 => crate::to_fetch::step(world, tribe, index),
            crate::to_take::KIND => crate::to_take::step(world, tribe, index),
            0x13 => crate::to_sail::step(world, tribe, index),
            crate::to_war::KIND => crate::to_war::step(world, tribe, index),
            crate::to_worship::KIND => crate::to_worship::step(world, tribe, index),
            crate::to_marker::KIND => crate::to_marker::step(world, tribe, index),
            crate::to_escort::KIND => crate::to_escort::step(world, tribe, index),
            crate::to_patrol::KIND => crate::to_patrol::step(world, tribe, index),
            TO_MARKERS => to_markers_step(world, tribe, index),
            _ => {}
        }
    }
    let computer = &mut world.tribes[tribe.index()].computer;
    computer.next_task = (computer.next_task + 1) % TASKS as u8;
}

/// Takes the flag for a task to gather people with, if no other task
/// has it, and if so puts it at a stage (`0x4f5c80`). Says whether it
/// has the flag. But for an attack (kind `0x14`), it does not take it
/// while an attack is gathering ([`held_back`]).
pub(crate) fn gather(computer: &mut Computer, index: usize) -> bool {
    if computer.flags & flags::GATHERING != 0 {
        return computer.gathering as usize == index;
    }
    if computer.tasks[index].kind != crate::to_war::KIND && held_back(computer, index) {
        return false;
    }
    computer.flags |= flags::GATHERING;
    computer.gathering = index as u8;
    true
}

/// Whether another task, an attack (kind `0x14`), is at a stage that
/// keeps a task from taking the flag to gather with (`0x4f2290`): 3 or
/// `0xf` if the task's byte `0x26` is set; else 2, 7, `0xb` or `0xe`.
fn held_back(computer: &Computer, index: usize) -> bool {
    let set = computer.tasks[index].u8_at(0x26) != 0;
    computer.tasks.iter().enumerate().any(|(other, task)| {
        other != index
            && task.in_use()
            && task.kind == crate::to_war::KIND
            && if set {
                matches!(task.stage, 3 | 0xf)
            } else {
                matches!(task.stage, 2 | 7 | 0xb | 0xe)
            }
    })
}

/// Gives up the flag, if the task has it (`0x4f6440`).
pub(crate) fn done_gathering(computer: &mut Computer, index: usize) {
    if computer.gathering as usize == index {
        computer.flags &= !flags::GATHERING;
        computer.gathering = TASKS as u8;
    }
}

/// Where one of the level's markers is, by its number.
pub(crate) fn marker(world: &World, number: i16) -> u16 {
    world
        .info
        .markers
        .get(number as usize)
        .copied()
        .unwrap_or_default()
}

/// A step of a task that sends people to markers (`0x4cedd0`).
fn to_markers_step(world: &mut World, tribe: Tribe, index: usize) {
    let task = world.tribes[tribe.index()].computer.tasks[index];
    let entry = task.u8_at(field::ENTRY) as usize & 3;
    match task.stage {
        stage::BEGIN => {
            let at = marker(world, first(&task, entry));
            let then = (second(&task, entry) != -1).then(|| marker(world, second(&task, entry)));
            let task = &mut world.tribes[tribe.index()].computer.tasks[index];
            task.set_i32(field::GATHERED, 0);
            task.set_u8(field::TRIED, 0);
            task.stage = stage::WAITING;
            // Those already on their way there count against how many
            // are wanted.
            let mut there = going_to(world, tribe, at, then);
            let task = &mut world.tribes[tribe.index()].computer.tasks[index];
            let all: i32 = (0..KINDS.len())
                .map(|kind| wanted(task, kind, entry) as i32)
                .sum();
            if all <= there {
                task.stage = stage::NEXT;
                return;
            }
            for kind in 0..KINDS.len() {
                let mut count = wanted(task, kind, entry);
                while there > 0 && count > 0 {
                    count -= 1;
                    there -= 1;
                }
                set_wanted(task, kind, entry, count);
            }
            wait_to_gather(world, tribe, index);
        }
        stage::WAITING => wait_to_gather(world, tribe, index),
        stage::GATHERING => {
            let at = marker(world, first(&task, entry));
            let mut count = 0;
            let mut kind = None;
            let mut tried = task.u8_at(field::TRIED);
            while count == 0 && tried < 5 {
                tried += 1;
                if let Some(&of) = KINDS.get(tried as usize - 1) {
                    kind = Some(of);
                    count = wanted(&task, tried as usize - 1, entry);
                }
            }
            let now = &mut world.tribes[tribe.index()].computer.tasks[index];
            now.set_u8(field::TRIED, tried);
            if count != 0
                && let Some(kind) = kind
            {
                let how = picking::NOT_IN_TOWERS;
                let picked = pick(world, tribe, kind, at, count, how, None);
                let now = &mut world.tribes[tribe.index()].computer.tasks[index];
                let gathered = now.i32_at(field::GATHERED) + picked.len() as i32;
                now.set_i32(field::GATHERED, gathered);
                for id in picked {
                    let Some(mut thing) = world.things.get(id).cloned() else {
                        continue;
                    };
                    if !thing
                        .person
                        .is_some_and(|person| people::past_saving(person.state))
                    {
                        people::enter(world, &mut thing, State::TO_TASK);
                    }
                    if task.u8_at(field::HOLD) != 0
                        && let Some(person) = thing.person.as_mut()
                    {
                        person.held = HELD;
                    }
                    world.things.put_back(thing);
                }
            }
            let computer = &mut world.tribes[tribe.index()].computer;
            let task = &mut computer.tasks[index];
            if task.u8_at(field::TRIED) != 5 {
                return;
            }
            if task.i32_at(field::GATHERED) == 0 {
                task.stage = stage::NEXT;
                return;
            }
            task.stage = stage::GATHERED;
            computer.gathered_wait = AFTER_GATHERING;
        }
        stage::GATHERED => {
            world.tribes[tribe.index()].computer.tasks[index].stage = stage::SENDING;
        }
        stage::SENDING => {
            let at = marker(world, first(&task, entry));
            if task.u8_at(field::HOLD) != 0 {
                // Into the building there, or else to the place.
                let (x, z) = ((at & 0xff) as i32 >> 1, (at >> 8) as i32 >> 1);
                let order = match world.land.taken_by(x, z) {
                    Some(building) => Order::Enter(building),
                    None => Order::Walk(place(at)),
                };
                send(world, tribe, &[order], None);
            } else if second(&task, entry) == -1 {
                // The preachers walk there, and the rest guard about it.
                let to = match task.i32_at(field::TARGET) {
                    -1 => at,
                    target => target as u16,
                };
                send(
                    world,
                    tribe,
                    &[Order::Walk(place(to))],
                    Some(PersonKind::Preacher),
                );
                send(world, tribe, &[guard(to)], None);
            } else {
                // They guard about the one marker and then the other.
                let then = marker(world, second(&task, entry));
                send(world, tribe, &[guard(at), guard(then)], None);
            }
            let computer = &mut world.tribes[tribe.index()].computer;
            done_gathering(computer, index);
            computer.tasks[index].stage = stage::NEXT;
        }
        stage::NEXT => {
            let_go_task(world, tribe, index);
            let task = &mut world.tribes[tribe.index()].computer.tasks[index];
            let entry = task.u8_at(field::ENTRY) + 1;
            task.set_u8(field::ENTRY, entry);
            if entry >= 4 || first(task, entry as usize) == -1 {
                end(task);
                return;
            }
            task.stage = stage::BEGIN;
        }
        _ => {}
    }
}

/// Waits for the flag to gather people with.
fn wait_to_gather(world: &mut World, tribe: Tribe, index: usize) {
    let computer = &mut world.tribes[tribe.index()].computer;
    if gather(computer, index) {
        computer.tasks[index].stage = stage::GATHERING;
    }
}

/// An order to guard six half cells each way about a half cell.
fn guard(at: u16) -> Order {
    Order::Guard {
        cell: (at as u8, (at >> 8) as u8),
        reach: (6, 6),
        post: None,
    }
}

/// A place given as a half cell, as an order to walk there has it.
pub(crate) fn place(at: u16) -> WorldPos {
    WorldPos::new((at & 0xff) << 8 | 0x80, (at & 0xff00) | 0x80)
}

/// The middle of a half cell's cell.
pub(crate) fn middle_of(cell: u16) -> WorldPos {
    WorldPos::new(((cell & 0xfe) + 1) << 8, ((cell >> 8 & 0xfe) + 1) << 8)
}

/// Whether one has a way from the half cell it stands in to the middle of
/// a half cell's cell, leaving the route made (`0x4f3a20`, `0x4f3a70`);
/// without one, it is not taken to have found there is none.
pub(crate) fn way_to(world: &mut World, id: ThingId, cell: u16) -> bool {
    let Some(mut thing) = world.things.get(id).cloned() else {
        return false;
    };
    let from = WorldPos::new(thing.pos.x & 0xff00, thing.pos.z & 0xff00);
    let found = crate::routes::try_way_from(world, &mut thing, from, middle_of(cell));
    if !found && let Some(motion) = thing.motion.as_mut() {
        motion.no_way = false;
    }
    world.things.put_back(thing);
    found
}

/// How many of the tribe's people are already guarding about a half
/// cell, or patrolling (`0x4f3880`): see [`guarding_about`].
fn going_to(world: &World, tribe: Tribe, at: u16, then: Option<u16>) -> i32 {
    guarding_about(world, tribe, at, then).len() as i32
}

/// Those of the tribe's people guarding about a half cell, or
/// patrolling, oldest first (as `0x4f3880` and `0x4f3720` go through
/// them): those under orders, or in state 33, whose order is to guard or
/// patrol, not cancelled (`0x4df1c0`), and whose order at their place in
/// the queue is about the same cell; for patrolling, the second marker's
/// cell will do too.
pub(crate) fn guarding_about(
    world: &World,
    tribe: Tribe,
    at: u16,
    then: Option<u16>,
) -> Vec<ThingId> {
    let same = |a: u16, x: u8, z: u8| (x ^ a as u8) & 0xfe == 0 && (z ^ (a >> 8) as u8) & 0xfe == 0;
    people_of(world, tribe)
        .into_iter()
        .filter(|&id| {
            let Some(person) = world.things.get(id).and_then(|thing| thing.person) else {
                return false;
            };
            matches!(person.state, State::UNDER_ORDERS | State(33))
                && matches!(person.order(), Some(Order::Guard { .. } | Order::Patrol(_)))
                && !person.order_cancelled()
                && match person.orders[person.at as usize % pop_world::person::ORDERS] {
                    Some(Order::Guard { cell: (x, z), .. }) => same(at, x, z),
                    Some(Order::Patrol(place)) => {
                        let (x, z) = ((place.x >> 8) as u8, (place.z >> 8) as u8);
                        same(at, x, z) || then.is_some_and(|then| same(then, x, z))
                    }
                    _ => false,
                }
        })
        .collect()
}

/// The tribe's people, oldest first, as its list has them.
pub(crate) fn people_of(world: &World, tribe: Tribe) -> Vec<ThingId> {
    let mut list = world.things.turn_order();
    list.reverse();
    list.retain(|&id| {
        world.things.get(id).is_some_and(|thing| {
            thing.tribe == Some(tribe)
                && matches!(thing.class, ThingClass::Person(kind) if kind != PersonKind::AngelOfDeath)
        })
    });
    list
}

/// How [`pick`] picks (the flags `0x4f8490` is given): also those
/// guarding (kind 11) and the like, or preaching not held near the middle
/// of the tribe's land (`0x4f55d0`); also those building; and not those in
/// a guard tower. (Bit 1, also those with bit 4 or `0x800` of `0x76`, and
/// bits 8, `0x10` and `0x20` are not ported.)
pub(crate) mod picking {
    pub const GUARDING: u32 = 2;
    pub const BUILDING: u32 = 4;
    pub const NOT_IN_TOWERS: u32 = 0x40;
}

/// Picks up to `count` of the tribe's people of a kind to send to a half
/// cell (`0x4f8490`): the least busy first, of those not ghosts, in a vehicle or
/// not building (unless `how` says), nor inside the building `not_in`,
/// that are at ease and not held, kept for a task, or as `how` says
/// guarding or building; and of them the nearest, by the half cells
/// between them each way the short way round. Those picked are no longer
/// kept.
pub(crate) fn pick(
    world: &mut World,
    tribe: Tribe,
    kind: PersonKind,
    at: u16,
    count: u8,
    how: u32,
    not_in: Option<ThingId>,
) -> Vec<ThingId> {
    pick_of(world, tribe, Some(kind), at, count, how, not_in)
}

/// As [`pick`], of a kind or of any kind but the shaman (model -1).
pub(crate) fn pick_of(
    world: &mut World,
    tribe: Tribe,
    kind: Option<PersonKind>,
    at: u16,
    count: u8,
    how: u32,
    not_in: Option<ThingId>,
) -> Vec<ThingId> {
    let of_kind = |class: ThingClass| match kind {
        Some(kind) => class == ThingClass::Person(kind),
        None => matches!(class, ThingClass::Person(kind) if kind != PersonKind::Shaman),
    };
    let list = people_of(world, tribe);
    // The nearest so far, nearest first: how near, and who.
    let mut nearest: Vec<(i32, ThingId)> = Vec::new();
    let count = count.min(100) as usize;
    for busy in busy::FREE..=busy::OTHERWISE {
        for &id in &list {
            let Some(thing) = world.things.get(id) else {
                continue;
            };
            let Some(person) = thing.person else {
                continue;
            };
            let builds = building(person);
            if person.busy != busy
                || person.ghost
                || !of_kind(thing.class)
                || (how & picking::NOT_IN_TOWERS != 0 && in_guard_tower(world, thing))
                || with_vehicle(world, thing)
                || (how & picking::BUILDING == 0 && builds)
                || not_in.is_some_and(|building| inside(world, thing, building))
            {
                continue;
            }
            let preaching = crate::preach::preaching(thing)
                && person.held == 0
                && near_the_middle(world, tribe, thing);
            let free = (person.state.looks_up() && person.held == 0)
                || (how & picking::GUARDING != 0 && (guarding(person) || preaching))
                || (how & picking::BUILDING != 0 && builds)
                || person.kept;
            if !free {
                continue;
            }
            let (x, z) = (
                (thing.pos.x >> 8) as u8 & 0xfe,
                (thing.pos.z >> 8) as u8 & 0xfe,
            );
            let apart = |a: u8, b: u8| {
                let d = (a as i32 - b as i32).abs();
                if d > 0x80 { 0x100 - d } else { d }
            };
            let far = apart(x, at as u8) + apart(z, (at >> 8) as u8);
            if let Some(place) =
                (0..count).find(|&place| nearest.get(place).is_none_or(|&(near, _)| far < near))
            {
                nearest.insert(place, (far, id));
            }
        }
    }
    nearest.truncate(count);
    let picked: Vec<ThingId> = nearest.into_iter().map(|(_, id)| id).collect();
    for &id in &picked {
        if let Some(person) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.person.as_mut())
        {
            person.kept = false;
        }
    }
    picked
}

/// Inside a building, as the cell it stands in says.
fn inside(world: &World, thing: &pop_world::Thing, building: ThingId) -> bool {
    let (x, z) = thing.pos.cell();
    thing.person.is_some_and(|person| person.inside)
        && world.land.taken_by(x as i32, z as i32) == Some(building)
}

/// Under an order to guard or to patrol (`0x4df1c0`: kind 11 or 25).
pub(crate) fn guarding(person: pop_world::Person) -> bool {
    matches!(person.state, State::UNDER_ORDERS | State(33))
        && matches!(person.order(), Some(Order::Guard { .. } | Order::Patrol(_)))
        && !person.order_cancelled()
}

/// Whether one is taken up with a vehicle (`0x4f7720`): in one that is
/// there, and a brave who drives it, or with its driver not at ease or
/// the like (flag 8 of the state's row).
pub(crate) fn with_vehicle(world: &World, thing: &pop_world::Thing) -> bool {
    let Some(vehicle) = thing
        .person
        .and_then(|person| person.vehicle)
        .and_then(|id| world.things.get(id))
    else {
        return false;
    };
    let Some(driver) = vehicle.vehicle.and_then(|record| record.aboard[0]) else {
        return false;
    };
    if driver == thing.id && thing.class == ThingClass::Person(PersonKind::Brave) {
        return true;
    }
    world
        .things
        .get(driver)
        .and_then(|driver| driver.person)
        .is_some_and(|person| !person.state.looks_up())
}

/// Inside a guard tower (`0x4f3200`).
fn in_guard_tower(world: &World, thing: &pop_world::Thing) -> bool {
    if !thing.person.is_some_and(|person| person.inside) {
        return false;
    }
    let (x, z) = thing.pos.cell();
    world
        .land
        .taken_by(x as i32, z as i32)
        .and_then(|building| world.things.get(building))
        .is_some_and(|building| {
            building.class == ThingClass::Building(pop_world::BuildingKind::GuardTower)
        })
}

/// Picks one of the tribe's people to send to a half cell, the nearest
/// way (`0x4f7dc0` with `a4` 1). Those of the least busy first, but none
/// busy in the ways 2 to 5 with flag `0x20`, nor in way 5 with flag 8;
/// of the kinds asked for, if any; not the shaman, nor a ghost, nor one
/// in a vehicle, nor with flag `0x40` one in a guard tower, nor one
/// inside the building given; with flag 4 one building may be, else
/// none building is. Of those, one at ease and not held, or kept; with
/// flag 2 also one guarding, or one preaching (not held, and near the
/// middle of its tribe's land) unless flag `0x10`; with flag 4 one
/// building. The first within `0x12` half cells each way, the short
/// way round, or else the nearest by both added; it is no longer kept.
/// (Without flag 1 one with bit 4 or `0x800` of `0x76` is not picked,
/// and with it is; nor one in a full boat or balloon hut, `0x4f61f0`:
/// not ported.)
pub(crate) fn pick_one(
    world: &mut World,
    tribe: Tribe,
    kinds: Option<[PersonKind; 2]>,
    not_in: Option<ThingId>,
    at: u16,
    flags: u32,
) -> Option<ThingId> {
    pick_by(world, tribe, kinds, not_in, Some(at), flags)
}

/// As [`pick_one`], but the first that may be sent, wherever it is
/// (`0x4f7dc0` with `a4` 0).
pub(crate) fn pick_first(
    world: &mut World,
    tribe: Tribe,
    kinds: Option<[PersonKind; 2]>,
    not_in: Option<ThingId>,
    flags: u32,
) -> Option<ThingId> {
    pick_by(world, tribe, kinds, not_in, None, flags)
}

/// [`pick_one`] near a half cell, or [`pick_first`] with none.
fn pick_by(
    world: &mut World,
    tribe: Tribe,
    kinds: Option<[PersonKind; 2]>,
    not_in: Option<ThingId>,
    at: Option<u16>,
    flags: u32,
) -> Option<ThingId> {
    const NEAR_ENOUGH: i32 = 0x12;
    let list = people_of(world, tribe);
    let mut nearest = None;
    let mut best = 0x10000;
    'busy: for busy in 0..7u8 {
        if (flags & 0x20 != 0 && (2..=5).contains(&busy)) || (flags & 8 != 0 && busy == 5) {
            continue;
        }
        for &id in &list {
            let Some(thing) = world.things.get(id) else {
                continue;
            };
            let (ThingClass::Person(kind), Some(person)) = (thing.class, thing.person) else {
                continue;
            };
            let under = person
                .inside
                .then(|| {
                    world
                        .land
                        .built((thing.pos.x >> 9) as i32, (thing.pos.z >> 9) as i32)
                        .map(|built| built.building)
                })
                .flatten();
            let in_tower = under.and_then(|id| world.things.get(id)).is_some_and(|it| {
                it.class == ThingClass::Building(pop_world::BuildingKind::GuardTower)
            });
            if person.busy != busy
                || (flags & 0x40 != 0 && in_tower)
                || person.ghost
                || with_vehicle(world, thing)
                || kinds.is_some_and(|kinds| !kinds.contains(&kind))
                || (not_in.is_some() && under == not_in)
                || kind == PersonKind::Shaman
                || (flags & 4 == 0 && building(person))
            {
                continue;
            }
            let guarding = guarding(person);
            let preaching = crate::preach::preaching(thing)
                && person.held == 0
                && near_the_middle(world, tribe, thing);
            let may = (crate::ideas::at_ease(thing) && person.held == 0)
                || (flags & 2 != 0 && (guarding || (flags & 0x10 == 0 && preaching)))
                || (flags & 4 != 0 && building(person))
                || person.kept;
            if !may {
                continue;
            }
            let Some(at) = at else {
                nearest = Some(id);
                break 'busy;
            };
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

/// Whether one stands within the reach of its tribe's land from the
/// middle (`0x4f55d0`, `0x49c720`): in whole cells each way, the short
/// way round, squared and added.
fn near_the_middle(world: &World, tribe: Tribe, thing: &pop_world::Thing) -> bool {
    let computer = &world.tribes[tribe.index()].computer;
    let middle = crate::to_build::middle(computer);
    let at = ((thing.pos.x >> 8) as u16 & 0xfe) | ((thing.pos.z >> 8) as u16 & 0xfe) << 8;
    let apart = |a: u16, b: u16| {
        let d = (a as i32 - b as i32).abs();
        (if d >= 0x81 { 0x100 - d } else { d }) >> 1
    };
    let (x, z) = (apart(at & 0xff, middle & 0xff), apart(at >> 8, middle >> 8));
    let reach = computer.reach as i32;
    x * x + z * z <= reach * reach
}

/// Building, its order not cancelled (`0x4f62c0` with kind 6).
pub(crate) fn building(person: pop_world::Person) -> bool {
    matches!(person.state, State::UNDER_ORDERS | State(33))
        && matches!(person.order(), Some(Order::Build(_)))
        && !person.order_cancelled()
}

/// Gives those the task has gathered (in state 14) orders, one after
/// another, all of them or those of a kind (`0x435730`, `0x4359b0`), and
/// lets them go to carry them out (`0x418ce0`, `0x41b180`).
pub(crate) fn send(world: &mut World, tribe: Tribe, orders: &[Order], only: Option<PersonKind>) {
    let mut sent = gathered(world, tribe);
    sent.retain(|&id| {
        world
            .things
            .get(id)
            .is_some_and(|thing| only.is_none_or(|kind| thing.class == ThingClass::Person(kind)))
    });
    // A walk goes where any order to walk there would take one.
    let orders: Vec<Order> = orders
        .iter()
        .map(|&order| match order {
            Order::Walk(at) => Order::Walk(crate::vehicles::walk_to(world, at)),
            order => order,
        })
        .collect();
    people::send_each(world, sent, &orders);
}

/// Those of the tribe's people in state 14.
pub(crate) fn gathered(world: &World, tribe: Tribe) -> Vec<ThingId> {
    people_of(world, tribe)
        .into_iter()
        .filter(|&id| {
            world
                .things
                .get(id)
                .and_then(|thing| thing.person)
                .is_some_and(|person| person.state == State::TO_TASK)
        })
        .collect()
}

/// Lets those in state 14 go to their default state with no new order
/// (`0x418ce0`), those of a kind or all.
pub(crate) fn let_go(world: &mut World, tribe: Tribe, only: Option<PersonKind>) {
    for id in gathered(world, tribe) {
        let Some(mut thing) = world.things.get(id).cloned() else {
            continue;
        };
        let ThingClass::Person(kind) = thing.class else {
            continue;
        };
        if only.is_some_and(|only| only != kind) {
            continue;
        }
        if let Some(motion) = thing.motion.as_mut() {
            people::settle(motion);
        }
        if !thing
            .person
            .is_some_and(|person| people::past_saving(person.state))
        {
            let state = people::default_state(world, kind);
            people::enter(world, &mut thing, state);
        }
        world.things.put_back(thing);
    }
}

/// Lets go of those a task still has gathered, once it has the flag
/// (`0x4f6840`), and gives the flag up. (Each is also to rest where it
/// stands, `0x405090`, not ported.)
pub(crate) fn let_go_task(world: &mut World, tribe: Tribe, index: usize) {
    if !gather(&mut world.tribes[tribe.index()].computer, index) {
        return;
    }
    let_go(world, tribe, None);
    done_gathering(&mut world.tribes[tribe.index()].computer, index);
}

/// Going into state 14, to wait for the task (`0x4d2b37`): picked by its
/// player, no longer kept nor to go back, it stops and turns to face the
/// player.
pub(crate) fn begin_waiting(world: &mut World, thing: &mut pop_world::Thing) {
    thing.selected = true;
    if let Some(motion) = thing.motion.as_mut() {
        motion.speed = 0;
    }
    if let Some(person) = thing.person.as_mut() {
        person.kept = false;
        person.go_back = false;
        person.activity = 1;
        person.fresh = true;
    }
    build::face_the_player(world, thing);
}

/// A turn waiting for the task (`0x4d360e`): every sixteenth it turns to
/// face the player again, in a game of several players every one.
pub(crate) fn wait(world: &mut World, thing: &mut pop_world::Thing) {
    if world.several_players || thing.age & 0xf == 0 {
        build::face_the_player(world, thing);
    }
}
