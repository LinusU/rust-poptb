//! A computer player's ideas for new tasks (`0x4625e0`), on one turn in
//! 64 of its own. With a task free, it first sees whether to watch for
//! enemies on its land (`0x4e5b60`); then, with a task still free, it
//! tries its twelve ideas in turn until one makes a task. Every idea
//! tried is counted, and among those that take turns the least tried
//! move ahead, one place a time.
//!
//! Each idea makes a task only of a kind the player is to be doing
//! ([`wants`], `0x4627f0`). Of the ideas, those that find nothing in what
//! is ported are noted where they are.

use pop_world::computer::{Computer, IDEAS, TASKS, Task, flags};
use pop_world::{BuildingKind, PersonKind, Thing, ThingClass, ThingId, Tribe, VehicleKind, World};

use crate::{census, tasks};

/// The kinds of task, by what they are for, of those the ideas make.
mod kind {
    pub const BUILD: u8 = 0;
    pub const WOOD: u8 = 1;
    pub const WILD_MEN: u8 = 2;
    pub const IDLE: u8 = 3;
    pub const GO_BACK: u8 = 5;
    pub const TRAIN: u8 = 6;
    pub const TOWER: u8 = 7;
    pub const WATCH: u8 = 9;
    pub const RAID: u8 = 0xd;
    pub const CREW: u8 = 0x10;
    pub const SAIL: u8 = 0x13;
}

/// How far a player watches about where its shaman began, without the
/// script saying otherwise.
const WATCH_REACH: u32 = 7;

/// How many people at ease a player must have for a building task.
const FREE_FOR_BUILDING: i32 = 2;

/// How many tasks must be free for some kinds.
const ROOM: usize = 5;

/// What [`pop_world::TribeState::people`] is indexed by: the person's
/// model less one.
fn people(world: &World, tribe: Tribe, kind: PersonKind) -> i32 {
    world.tribes[tribe.index()].people[kind as usize] as i32
}

/// How many tasks of a kind the player has in use (`0x462d40`).
fn of_kind(computer: &Computer, kind: u8) -> usize {
    computer
        .tasks
        .iter()
        .filter(|task| task.in_use() && task.kind == kind)
        .count()
}

/// The first task not in use (`0x462730`).
pub(crate) fn free_task(computer: &Computer) -> Option<usize> {
    computer.tasks.iter().position(|task| !task.in_use())
}

fn room(computer: &Computer) -> usize {
    TASKS - computer.tasks.iter().filter(|task| task.in_use()).count()
}

/// Whether the player is to be doing a kind of task and may make another
/// (`0x4627f0`).
pub(crate) fn wants(world: &World, tribe: Tribe, kind: u8) -> bool {
    let computer = &world.tribes[tribe.index()].computer;
    if computer.states & (1 << (kind & 0x1f)) == 0 {
        return false;
    }
    let attribute = |at: usize| computer.attributes[at] as usize;
    let count = of_kind(computer, kind);
    match kind {
        0 => free_people(world, tribe) >= FREE_FOR_BUILDING,
        1 => count <= 1,
        2 | 4 | 7 | 9 | 0xe | 0x11 | 0x12 | 0x13 => count == 0,
        3 | 5 | 0x10 => count == 0 && room(computer) >= ROOM,
        6 => true,
        8 => count < attribute(0xf),
        0xb => {
            count == 0 && people(world, tribe, PersonKind::Preacher) >= 1 && room(computer) >= ROOM
        }
        0xd => count < attribute(0x17) && people(world, tribe, PersonKind::Spy) >= 1,
        0xf => {
            count == 0
                && (people(world, tribe, PersonKind::Firewarrior) > 0
                    || people(world, tribe, PersonKind::Warrior) >= 1)
                && room(computer) >= ROOM
        }
        0x14 => count < attribute(0x19),
        _ => false,
    }
}

/// The tribe's people, as its list has them, but its angel.
pub(crate) fn people_of(world: &World, tribe: Tribe) -> Vec<&Thing> {
    let mut list = world.things.turn_order();
    list.reverse();
    list.into_iter()
        .filter_map(|id| world.things.get(id))
        .filter(|thing| {
            thing.tribe == Some(tribe)
                && matches!(thing.class, ThingClass::Person(kind) if kind != PersonKind::AngelOfDeath)
        })
        .collect()
}

/// The tribe's buildings, as its list has them (`0x885`): oldest first.
pub(crate) fn buildings_of(world: &World, tribe: Tribe) -> Vec<&Thing> {
    let mut list = world.things.turn_order();
    list.reverse();
    list.into_iter()
        .filter_map(|id| world.things.get(id))
        .filter(|thing| {
            thing.tribe == Some(tribe) && matches!(thing.class, ThingClass::Building(_))
        })
        .collect()
}

/// At ease and not held (`0x4f25b0`).
pub(crate) fn at_ease(thing: &Thing) -> bool {
    thing
        .person
        .is_some_and(|person| person.state.looks_up() && person.held == 0)
}

/// How many of the tribe's people are at ease and not held, but its
/// shaman (`0x4f67b0`).
fn free_people(world: &World, tribe: Tribe) -> i32 {
    people_of(world, tribe)
        .into_iter()
        .filter(|thing| at_ease(thing) && thing.class != ThingClass::Person(PersonKind::Shaman))
        .count() as i32
}

/// How many of the tribe's people are building (`0x4f6730`).
fn builders(world: &World, tribe: Tribe) -> i32 {
    people_of(world, tribe)
        .into_iter()
        .filter(|thing| thing.person.is_some_and(tasks::building))
        .count() as i32
}

/// Whether the tribe may build a model of building (`0x408dd0`).
fn may_build(world: &World, tribe: Tribe, model: u8) -> bool {
    let state = &world.tribes[tribe.index()];
    (state.buildings | state.buildings_once) & (1 << (model & 0x1f)) != 0
}

fn model_of(thing: &Thing) -> Option<u8> {
    match thing.class {
        ThingClass::Building(kind) => Some(kind.number()),
        _ => None,
    }
}

/// How many buildings of a model the tribe has, finished or not, shapes
/// not yet begun, and building tasks of it just begun (`0x4f6480`).
fn planned(world: &World, tribe: Tribe, model: u8) -> i32 {
    let buildings = buildings_of(world, tribe)
        .into_iter()
        .filter(|thing| model_of(thing) == Some(model))
        .count();
    let shapes = world
        .things()
        .filter(|thing| thing.tribe == Some(tribe))
        .filter_map(|thing| thing.shape)
        .filter(|shape| shape.kind.number() == model && shape.building.is_none())
        .count();
    let tasks = world.tribes[tribe.index()]
        .computer
        .tasks
        .iter()
        .filter(|task| {
            task.in_use()
                && task.kind == kind::BUILD
                && task.made_with[0] == model as u32
                && task.stage <= 2
        })
        .count();
    (buildings + shapes + tasks) as i32
}

/// How many people the huts and towers it has, those finished and those
/// laid out, are for (`0x4f6520`).
fn room_planned(world: &World, tribe: Tribe) -> i32 {
    let holds = |kind: BuildingKind| match kind {
        BuildingKind::SmallHut => 3,
        BuildingKind::MediumHut => 4,
        BuildingKind::LargeHut => 5,
        BuildingKind::GuardTower => 1,
        _ => 0,
    };
    let built: i32 = buildings_of(world, tribe)
        .into_iter()
        .filter(|thing| thing.building.is_some_and(|record| !record.under_way))
        .filter_map(|thing| match thing.class {
            ThingClass::Building(kind) => Some(holds(kind)),
            _ => None,
        })
        .sum();
    let laid_out: i32 = world
        .things()
        .filter(|thing| thing.tribe == Some(tribe))
        .filter_map(|thing| thing.shape)
        .map(|shape| holds(shape.kind))
        .sum();
    built + laid_out
}

/// The first finished building of a model the tribe has (`0x4f36d0`).
fn finished(world: &World, tribe: Tribe, model: u8) -> Option<ThingId> {
    buildings_of(world, tribe)
        .into_iter()
        .find(|thing| {
            model_of(thing) == Some(model) && thing.building.is_some_and(|record| !record.under_way)
        })
        .map(|thing| thing.id)
}

fn begin(world: &mut World, tribe: Tribe, slot: usize, kind: u8, made_with: [u32; 3]) {
    let task: &mut Task = &mut world.tribes[tribe.index()].computer.tasks[slot];
    tasks::begin(task, kind, made_with, 0);
}

/// The player's turn at its ideas (`0x4625e0`).
pub(crate) fn think(world: &mut World, tribe: Tribe) {
    let Some(mut slot) = free_task(&world.tribes[tribe.index()].computer) else {
        return;
    };
    if watch(world, tribe, slot) {
        match free_task(&world.tribes[tribe.index()].computer) {
            Some(free) => slot = free,
            None => return,
        }
    }
    for at in 0..IDEAS {
        let which = world.tribes[tribe.index()].computer.ideas[at].which;
        let made = try_idea(world, tribe, which, slot);
        world.tribes[tribe.index()].computer.ideas[at].tried += 1;
        if made {
            break;
        }
    }
    // Those less tried than the one before them in their group move
    // ahead of it, in one pass.
    let ideas = &mut world.tribes[tribe.index()].computer.ideas;
    let mut first = 0;
    while first < IDEAS {
        let group = (ideas[first].group as usize).max(1);
        for at in first..(first + group - 1).min(IDEAS - 1) {
            if ideas[at + 1].tried < ideas[at].tried {
                ideas.swap(at, at + 1);
            }
        }
        first += group;
    }
}

/// Watches for enemies on its land (`0x4e5b60`): about the marker and as
/// far as the script said, or else 7 about where its shaman began. (Then
/// too, with `0x5b4` set, about a place and as far as `0x36a` and `0x36c`
/// say, which only what is not ported sets.)
fn watch(world: &mut World, tribe: Tribe, slot: usize) -> bool {
    if !wants(world, tribe, kind::WATCH) {
        return false;
    }
    let computer = &world.tribes[tribe.index()].computer;
    let (reach, at) = if computer.flags & flags::WATCH != 0 {
        (
            computer.watch_reach as u32,
            tasks::marker(world, computer.watch_marker as i16),
        )
    } else if let Some(middle) = computer.middle {
        (computer.reach.max(1) as u32, middle)
    } else {
        (WATCH_REACH, computer.shaman_start)
    };
    begin(world, tribe, slot, kind::WATCH, [reach, at as u32, 0]);
    true
}

/// Tries an idea, by which it is, making a task in the free one if it
/// comes to something.
fn try_idea(world: &mut World, tribe: Tribe, which: u8, slot: usize) -> bool {
    match which {
        0 => wild_men(world, tribe, slot),
        1 => build(world, tribe, slot),
        2 => tower(world, tribe, slot),
        3 => train(world, tribe, slot),
        4 => crew(world, tribe, slot),
        5 => idle(world, tribe, slot),
        6 => fetch(world, tribe, slot),
        7 => take(world, tribe, slot),
        8 => sail(world, tribe, slot),
        9 => raid(world, tribe, slot),
        0xa => go_back(world, tribe, slot),
        0xb => wood(world, tribe, slot),
        _ => false,
    }
}

/// The first of its people done looking for a way and not yet being
/// fetched, a task to fetch it over the water (`0x4e5ee0`, `0x4f7960`).
fn fetch(world: &mut World, tribe: Tribe, slot: usize) -> bool {
    if !wants(world, tribe, 0x11) {
        return false;
    }
    let stranded = crate::tasks::people_of(world, tribe)
        .into_iter()
        .find(|&id| {
            world
                .things
                .get(id)
                .and_then(|thing| thing.person)
                .is_some_and(|person| crate::to_attack::done_fighting(&person))
                && !crate::to_fetch::fetching(world, tribe, id)
        });
    let Some(id) = stranded else {
        return false;
    };
    begin(world, tribe, slot, 0x11, [id.0, 0, 0]);
    true
}

/// A vehicle lying idle away from the tribe's land, a task to take it
/// (`0x4e5f30`, see [`crate::to_take::to_take`]), made with nothing.
fn take(world: &mut World, tribe: Tribe, slot: usize) -> bool {
    if !wants(world, tribe, crate::to_take::KIND) || crate::to_take::to_take(world, tribe).is_none()
    {
        return false;
    }
    begin(world, tribe, slot, crate::to_take::KIND, [0; 3]);
    true
}

/// With wild men about, a task to go after them (`0x4e5900`).
fn wild_men(world: &mut World, tribe: Tribe, slot: usize) -> bool {
    if world.wild_men == 0 || !wants(world, tribe, kind::WILD_MEN) {
        return false;
    }
    begin(world, tribe, slot, kind::WILD_MEN, [0; 3]);
    true
}

/// A building to build (`0x4e5580`), about the middle of the land: a
/// guard tower first, unless flag `0x400` (with towers, only before the
/// land has a middle and while none is being built); then the temple and the
/// trainers, boat and balloon huts, as many as the attributes say; then
/// huts, while they are for fewer people than attribute 10 says.
fn build(world: &mut World, tribe: Tribe, slot: usize) -> bool {
    let computer = &world.tribes[tribe.index()].computer;
    let attribute = |at: usize| computer.attributes[at] as i32;
    let at = crate::to_build::middle(computer) as u32;
    if attribute(9) <= of_kind(computer, kind::BUILD) as i32 {
        return false;
    }
    let tower = BuildingKind::GuardTower.number();
    if computer.flags & flags::BY_51 == 0 {
        let towers = world.tribes[tribe.index()].finished[tower as usize] != 0
            || planned(world, tribe, tower) != 0;
        let begun = computer.tasks.iter().any(|task| {
            task.in_use() && task.kind == kind::BUILD && task.made_with[0] == tower as u32
        });
        // With towers, another is planned only before the land has a
        // middle and with none being built.
        let another = !towers || (computer.middle.is_none() && !begun);
        if another && plan(world, tribe, slot, tower, at) {
            return true;
        }
    }
    let computer = &world.tribes[tribe.index()].computer;
    let attributes = computer.attributes;
    // The trainers by the attribute that says how many: warriors',
    // spies', the temple, firewarriors'.
    for (model, attribute) in [(7, 3), (6, 1), (5, 2), (8, 4)] {
        if may_build(world, tribe, model)
            && planned(world, tribe, model) < attributes[attribute] as i32
            && plan(world, tribe, slot, model, at)
        {
            return true;
        }
    }
    for (models, attribute) in [([13, 14], 0x23), ([15, 16], 0x24)] {
        if models.iter().any(|&model| may_build(world, tribe, model))
            && planned(world, tribe, models[0]) < attributes[attribute] as i32
            && plan(world, tribe, slot, models[0], at)
        {
            return true;
        }
    }
    let huts = attributes[10] as i32;
    let hut = BuildingKind::SmallHut.number();
    huts != 0
        && room_planned(world, tribe) < huts
        && may_build(world, tribe, hut)
        && plan(world, tribe, slot, hut, at)
}

/// A task to build a model of building at a place, as the script asks
/// (`0x4e54e0`, `0x4e5530`): in the first free one, whether it wants one
/// or not, and made with 1 to say the place is where it goes.
pub(crate) fn build_at(world: &mut World, tribe: Tribe, model: u32, at: u16) {
    let computer = &mut world.tribes[tribe.index()].computer;
    if let Some(slot) = free_task(computer) {
        tasks::begin(
            &mut computer.tasks[slot],
            kind::BUILD,
            [model, at as u32, 1],
            0,
        );
    }
}

/// A task to build a model of building about a place, if the player has
/// people enough at ease (`0x4f5e80`).
fn plan(world: &mut World, tribe: Tribe, slot: usize, model: u8, at: u32) -> bool {
    if !wants(world, tribe, kind::BUILD) {
        return false;
    }
    begin(
        world,
        tribe,
        slot,
        kind::BUILD,
        [model as u32, at & 0xffff, 0],
    );
    true
}

/// A guard tower that wants someone in it (`0x4e5bf0`, `0x4f5f70`): one
/// finished with nobody inside, or, with firewarriors to send, with
/// someone else inside.
fn tower(world: &mut World, tribe: Tribe, slot: usize) -> bool {
    if !wants(world, tribe, kind::TOWER) {
        return false;
    }
    let firewarriors = people(world, tribe, PersonKind::Firewarrior) >= 1;
    let found = buildings_of(world, tribe).into_iter().find(|thing| {
        let Some(record) = thing.building else {
            return false;
        };
        if thing.class != ThingClass::Building(BuildingKind::GuardTower) || record.under_way {
            return false;
        }
        let inside = record.inside.iter().flatten().count();
        // A tower holds one (`0x5a7378`).
        inside < 1
            || (firewarriors
                && record.inside[..1].iter().flatten().any(|&person| {
                    world.things.get(person).is_some_and(|person| {
                        person.class != ThingClass::Person(PersonKind::Firewarrior)
                    })
                }))
    });
    let Some(found) = found else {
        return false;
    };
    let id = found.id.0;
    begin(world, tribe, slot, kind::TOWER, [id, 0, 0]);
    true
}

/// People to train (`0x4e59a0`): of preachers, spies, warriors and
/// firewarriors, those the tribe has fewer of than an attribute's share
/// of everyone, and a finished building to train them in; one of them
/// by the seed, if the people at ease and building are as many as the
/// building holds.
fn train(world: &mut World, tribe: Tribe, slot: usize) -> bool {
    if !wants(world, tribe, kind::TRAIN) {
        return false;
    }
    const TRAINERS: [(u8, usize, PersonKind); 4] = [
        (5, 6, PersonKind::Preacher),
        (6, 5, PersonKind::Spy),
        (7, 7, PersonKind::Warrior),
        (8, 8, PersonKind::Firewarrior),
    ];
    let everyone = census::everyone(world, tribe);
    let state = &world.tribes[tribe.index()];
    let can: Vec<u8> = TRAINERS
        .iter()
        .filter(|&&(model, attribute, kind)| {
            may_build(world, tribe, model)
                && state.computer.attributes[attribute] as i32 * everyone / 100
                    > people(world, tribe, kind)
                && state.finished[model as usize] > 0
                && finished(world, tribe, model).is_some()
        })
        .map(|&(model, _, _)| model)
        .collect();
    if can.is_empty() {
        return false;
    }
    let model = can[(world.random.next() % can.len() as u32) as usize];
    // How many one holds (`0x5a7248`, as the game has it).
    let holds = BuildingKind::from_number(model).map_or(0, crate::huts::room) as i32;
    if holds > free_people(world, tribe) + builders(world, tribe) {
        return false;
    }
    let Some(building) = finished(world, tribe, model) else {
        return false;
    };
    begin(world, tribe, slot, kind::TRAIN, [building.0, 0, 0]);
    true
}

/// Sends braves into a boat or balloon hut (`0x4e5ca0`): of the boat and
/// balloon huts, models 13 to 16 (`0x5d5518`), those the tribe may build,
/// has one of finished (models 13 and 14, or 15 and 16, `0x4f6a90`), whose
/// attribute (20 for boats, 21 for balloons) is not 0, and with no more
/// boats or balloons than everyone over that attribute (`0x4f6af0`); one
/// of them by the seed, if those at ease are at least as many as it
/// holds; and the first of that model standing finished, with nobody
/// inside and no task of this kind made with it. Made with the building.
fn crew(world: &mut World, tribe: Tribe, slot: usize) -> bool {
    if !wants(world, tribe, kind::CREW) {
        return false;
    }
    const HUTS: [(u8, usize, VehicleKind); 4] = [
        (13, 20, VehicleKind::Boat),
        (14, 20, VehicleKind::Boat),
        (15, 21, VehicleKind::Balloon),
        (16, 21, VehicleKind::Balloon),
    ];
    let everyone = census::everyone(world, tribe);
    let state = &world.tribes[tribe.index()];
    let vehicles = |kind: VehicleKind| {
        world
            .things
            .iter()
            .filter(|thing| thing.class == ThingClass::Vehicle(kind) && thing.tribe == Some(tribe))
            .count() as i32
    };
    let can: Vec<u8> = HUTS
        .iter()
        .filter(|&&(model, attribute, kind)| {
            let first = if model <= 14 { 13 } else { 15 };
            let attribute = state.computer.attributes[attribute] as i32;
            may_build(world, tribe, model)
                && state.finished[first as usize] + state.finished[first as usize + 1] != 0
                && attribute != 0
                && everyone / attribute >= vehicles(kind)
        })
        .map(|&(model, _, _)| model)
        .collect();
    if can.is_empty() {
        return false;
    }
    let model = can[(world.random.next() % can.len() as u32) as usize];
    let holds = BuildingKind::from_number(model).map_or(0, crate::huts::room) as i32;
    if free_people(world, tribe) < holds {
        return false;
    }
    let computer = &world.tribes[tribe.index()].computer;
    let taken = |id: ThingId| {
        computer
            .tasks
            .iter()
            .any(|task| task.in_use() && task.kind == kind::CREW && task.made_with[0] == id.0)
    };
    let Some(building) = buildings_of(world, tribe)
        .into_iter()
        .find(|thing| {
            model_of(thing) == Some(model)
                && thing.building.is_some_and(|record| {
                    !record.under_way && record.inside.iter().all(Option::is_none)
                })
                && !taken(thing.id)
        })
        .map(|thing| thing.id)
    else {
        return false;
    };
    begin(world, tribe, slot, kind::CREW, [building.0, 0, 0]);
    true
}

/// Sends a boat home (`0x4e5f80`): one of the tribe's vehicles driven by
/// one of its people at ease, not yet sent and not at rest by its own
/// land (`0x4f92b0`). Made with nothing.
fn sail(world: &mut World, tribe: Tribe, slot: usize) -> bool {
    if !wants(world, tribe, kind::SAIL) || crate::to_sail::to_send(world, tribe).is_none() {
        return false;
    }
    begin(world, tribe, slot, kind::SAIL, [0, 0, 0]);
    true
}

/// The script's command to train people now (`0x4e6640`): with a task
/// free and anyone at ease or building, a task of kind 6 to train so many
/// of a kind (3 warriors, 4 preachers, 5 spies, 6 firewarriors) at the
/// first finished building that trains them.
pub(crate) fn train_now(world: &mut World, tribe: Tribe, count: i32, kind: i32) {
    let Some(slot) = free_task(&world.tribes[tribe.index()].computer) else {
        return;
    };
    if free_people(world, tribe) + builders(world, tribe) == 0 {
        return;
    }
    let model = match kind {
        3 => 7,
        4 => 5,
        5 => 6,
        6 => 8,
        _ => return,
    };
    if let Some(building) = finished(world, tribe, model) {
        begin(
            world,
            tribe,
            slot,
            kind::TRAIN,
            [building.0, count as u32, 0],
        );
    }
}

/// Someone with nothing to do (`0x4e5950`, `0x4f8cb0`): one of its
/// people at ease, not held, outside, not a ghost nor its shaman; or else
/// one inside a hut that is large, or that has nobody else in it.
fn idle(world: &mut World, tribe: Tribe, slot: usize) -> bool {
    if !wants(world, tribe, kind::IDLE) {
        return false;
    }
    let list = people_of(world, tribe);
    let outside = list.iter().find(|thing| {
        let Some(person) = thing.person else {
            return false;
        };
        // (Nor one with bit `0x800` of `0x76`, set going into a building
        // under some orders, not ported.)
        !person.ghost
            && !crate::tasks::with_vehicle(world, thing)
            && at_ease(thing)
            && !person.inside
            && thing.class != ThingClass::Person(PersonKind::Shaman)
    });
    let found = outside.or_else(|| {
        list.iter().find(|thing| {
            if !thing.person.is_some_and(|person| person.inside) {
                return false;
            }
            let (x, z) = thing.pos.cell();
            let Some(building) = world
                .land
                .taken_by(x as i32, z as i32)
                .and_then(|building| world.things.get(building))
            else {
                return false;
            };
            let Some(record) = building.building else {
                return false;
            };
            let inside = record.inside.iter().flatten().count();
            match building.class {
                ThingClass::Building(BuildingKind::LargeHut) => true,
                ThingClass::Building(BuildingKind::SmallHut | BuildingKind::MediumHut) => {
                    inside == 1
                }
                _ => false,
            }
        })
    });
    let Some(found) = found else {
        return false;
    };
    let id = found.id.0;
    begin(world, tribe, slot, kind::IDLE, [id, 0, 0]);
    true
}

/// A raid on another tribe's building (`0x4e5c40`): with spies, one of
/// the tribes not allied, by the seed (`0x4f6040`), and one of its
/// buildings by the seed again, not a vault of knowledge (`0x4f6100`).
fn raid(world: &mut World, tribe: Tribe, slot: usize) -> bool {
    if !wants(world, tribe, kind::RAID) {
        return false;
    }
    let players = world.info.num_players as u32;
    if players == 0 {
        return false;
    }
    let mut left = world.random.next() % (players.max(2) - 1);
    let mut enemy = None;
    for other in Tribe::ALL.into_iter().take(players as usize) {
        if left == u32::MAX {
            break;
        }
        if !world.allied(tribe, Some(other)) {
            enemy = Some(other);
        }
        left = left.wrapping_sub(1);
    }
    let Some(enemy) = enemy else {
        return false;
    };
    // (How many buildings it has, `0x925`.)
    let count = buildings_of(world, enemy).len() as u32;
    if count == 0 {
        return false;
    }
    let mut left = world.random.next() % count;
    let mut target = None;
    for thing in buildings_of(world, enemy) {
        if left == u32::MAX {
            break;
        }
        if thing.class != ThingClass::Building(BuildingKind::VaultOfKnowledge) {
            target = Some(thing.id);
        }
        left = left.wrapping_sub(1);
    }
    let Some(target) = target else {
        return false;
    };
    begin(world, tribe, slot, kind::RAID, [target.0, 1, 0]);
    true
}

/// Wood brought to the middle of the land (`0x4e5810`), with
/// [`flags::WOOD`]: a task of kind 1 about the place the script gives, or
/// the middle, looking in the rings it gives, the first to the last.
fn wood(world: &mut World, tribe: Tribe, slot: usize) -> bool {
    let computer = &world.tribes[tribe.index()].computer;
    if !wants(world, tribe, kind::WOOD) || computer.flags & flags::WOOD == 0 {
        return false;
    }
    let at = match computer.wood_at {
        0 => crate::to_build::middle(computer),
        at => at,
    };
    let (first, last) = (computer.wood_rings.0 as u32, computer.wood_rings.1 as u32);
    // Where a ring begins in the square rings, counted in cells.
    let from = first.wrapping_sub(1).wrapping_mul(first).wrapping_mul(4);
    let to = (1u32.wrapping_sub(first).wrapping_mul(first))
        .wrapping_add((last + 1) * last)
        .wrapping_mul(4)
        .wrapping_sub(1);
    begin(world, tribe, slot, kind::WOOD, [at as u32, from, to]);
    world.tribes[tribe.index()].computer.tasks[slot].data[0x0c] = 1;
    true
}

/// Someone to go back (`0x4e58b0`, `0x4f5f40`).
fn go_back(world: &mut World, tribe: Tribe, slot: usize) -> bool {
    if !wants(world, tribe, kind::GO_BACK) {
        return false;
    }
    let any = people_of(world, tribe)
        .into_iter()
        .any(|thing| thing.person.is_some_and(|person| person.go_back));
    if !any {
        return false;
    }
    begin(world, tribe, slot, kind::GO_BACK, [0; 3]);
    true
}
