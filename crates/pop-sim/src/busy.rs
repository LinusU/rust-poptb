//! How busy a tribe's player reckons each of its people, for choosing
//! whom to send on a task (`0x4f42c0`). At the end of every turn one
//! tribe's people are gone through, the tribes taking turns by the turn's
//! number; the rest keep what they were last given.
//!
//! A person is free (0) if it stands about (flag 8 of its state's row at
//! `0x5a6f79`) and is not held to a task, or is kept for work it went to
//! on its own; one building is 1; one inside a building 2 to 5 by what
//! the building is; anyone else 6.

use pop_world::{BuildingKind, Order, PersonKind, ThingClass, ThingId, Tribe, World};

pub const FREE: u8 = 0;
pub const BUILDING: u8 = 1;
/// Inside a large hut.
pub const IN_LARGE_HUT: u8 = 2;
/// Inside a hut that has room for more, or a guard tower.
pub const IN_ROOM: u8 = 3;
/// Inside a hut that is full.
pub const IN_FULL: u8 = 4;
/// Inside a temple or a building where people are trained.
pub const IN_TRAINING: u8 = 5;
pub const OTHERWISE: u8 = 6;

/// How many a building of a kind holds, as the buildings' table has it
/// (`0x5a7248`), for those whose people count as at home in it (flag
/// `0x20` of its row at `0x5a7270`); and whether it trains people (flag
/// 1). Neither for the rest.
fn home(kind: BuildingKind) -> Option<u8> {
    match kind {
        BuildingKind::SmallHut => Some(3),
        BuildingKind::MediumHut => Some(4),
        BuildingKind::LargeHut => Some(5),
        BuildingKind::GuardTower => Some(1),
        _ => None,
    }
}

fn trains(kind: BuildingKind) -> bool {
    matches!(
        kind,
        BuildingKind::Temple
            | BuildingKind::SpyTrainer
            | BuildingKind::WarriorTrainer
            | BuildingKind::FirewarriorTrainer
    )
}

/// Reckons one tribe's people, the one whose turn it is.
pub fn reckon(world: &mut World) {
    let players = world.info.num_players as u64;
    if players == 0 {
        return;
    }
    // By the turn's number as it is at the end of the turn, counted up.
    let tribe = Tribe::ALL[((world.tick + 1) % players) as usize];
    let people: Vec<ThingId> = world
        .things
        .iter()
        // The tribe's list of people, which has no angel of death.
        .filter(|thing| {
            thing.tribe == Some(tribe)
                && matches!(thing.class, ThingClass::Person(kind) if kind != PersonKind::AngelOfDeath)
        })
        .map(|thing| thing.id)
        .collect();
    for id in people {
        let busy = busy(world, id);
        if let Some(person) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.person.as_mut())
        {
            person.busy = busy;
        }
    }
}

fn busy(world: &World, id: ThingId) -> u8 {
    let Some((thing, person)) = world
        .things
        .get(id)
        .and_then(|thing| Some((thing, thing.person?)))
    else {
        return OTHERWISE;
    };
    let mut busy = OTHERWISE;
    if (person.state.looks_up() && person.held == 0) || person.kept {
        busy = FREE;
    }
    let order = person.order();
    let cancelled = person.cancelled & (1 << (person.at as usize % pop_world::person::ORDERS)) != 0;
    if matches!(
        person.state,
        pop_world::State::UNDER_ORDERS | pop_world::State(33)
    ) && matches!(order, Some(Order::Build(_)))
        && !cancelled
    {
        return BUILDING;
    }
    if !person.inside {
        return busy;
    }
    let cell = thing.pos.cell();
    let Some(building) = world
        .land
        .taken_by(cell.0 as i32, cell.1 as i32)
        .and_then(|building| world.things.get(building))
    else {
        return busy;
    };
    let ThingClass::Building(kind) = building.class else {
        return busy;
    };
    if trains(kind) {
        return IN_TRAINING;
    }
    let Some(holds) = home(kind) else {
        return busy;
    };
    if kind == BuildingKind::LargeHut {
        return IN_LARGE_HUT;
    }
    let inside = building.building.map_or(0, |record| record.people_inside());
    if inside == holds as usize {
        IN_FULL
    } else {
        IN_ROOM
    }
}
