//! What each tribe has: how many of its people there are of each kind,
//! and which of its buildings stand finished; and the wild men. The
//! original counts it all anew at the end of every turn (`0x4ecac0`),
//! which is the same as at the start of the next, and counts a person up
//! as it is made. See "The tribe's numbers" under "Building" in
//! `docs/original-engine.md`.

use pop_world::{BuildingKind, PersonKind, Thing, ThingClass, Tribe, World, WorldPos};

/// The most room a tribe can have for people.
const MOST_ROOM: i32 = 200;

/// Counts everything anew.
pub fn count(world: &mut World) {
    for tribe in &mut world.tribes {
        tribe.people = [0; 8];
        tribe.finished = [0; 20];
        tribe.standing = [0; 20];
        tribe.ghosts = 0;
        tribe.in_arena = 0;
    }
    world.wild_men = 0;
    world.last_wild_man = None;
    // The things newest first, so the wild man listed last is the oldest.
    for id in world.things.turn_order() {
        let Some(thing) = world.things.get(id) else {
            continue;
        };
        if thing.dormant {
            continue;
        }
        // The tribes' people are counted by state too (`0x4ecb9b`): here
        // only those in the arena.
        if let (ThingClass::Person(kind), Some(tribe), Some(person)) =
            (thing.class, thing.tribe, thing.person)
            && !matches!(kind, PersonKind::Wild | PersonKind::AngelOfDeath)
            && person.state == pop_world::person::State::ARMAGEDDON
        {
            world.tribes[tribe.index()].in_arena += 1;
        }
        match (thing.class, thing.tribe) {
            (ThingClass::Person(PersonKind::Wild), _) => {
                world.wild_men += 1;
                world.last_wild_man = Some(id);
            }
            // The angel is counted, but on its own (`0x4ecf02`).
            (ThingClass::Person(PersonKind::AngelOfDeath), Some(tribe)) => {
                world.tribes[tribe.index()].people[PersonKind::AngelOfDeath as usize] += 1;
            }
            // A ghost is counted on its own (`0x4eceb7`).
            (ThingClass::Person(_), Some(tribe)) if thing.person.is_some_and(|p| p.ghost) => {
                world.tribes[tribe.index()].ghosts += 1;
            }
            (ThingClass::Person(kind), Some(tribe)) => {
                world.tribes[tribe.index()].people[kind as usize] += 1;
            }
            // Vaults of knowledge and prisons are not counted.
            (ThingClass::Building(BuildingKind::VaultOfKnowledge | BuildingKind::Prison), _) => {}
            (ThingClass::Building(kind), Some(tribe)) => {
                let state = &mut world.tribes[tribe.index()];
                let number = kind.number() as usize;
                // One riding on the island of Atlantis (state 6) is not.
                if thing.building.is_some_and(|record| record.finished())
                    && thing.riding.is_none()
                    && let Some(count) = state.finished.get_mut(number)
                {
                    *count += 1;
                }
                if let Some(count) = state.standing.get_mut(number) {
                    *count += 1;
                }
            }
            _ => {}
        }
    }
}

/// The square of 16 cells by 16 a place is in, 8 along x to a row.
pub(crate) fn zone(at: WorldPos) -> usize {
    (at.x >> 13) as usize + ((at.z >> 10) & 0x38) as usize
}

/// Counts the wild men in each square of the world anew, at the end of
/// every eighth turn (`0x4ed3fd`).
pub fn count_zones(world: &mut World) {
    if world.tick & 7 == 0 {
        zones_now(world);
    }
}

/// Counts the wild men in each square of the world as they stand.
pub fn zones_now(world: &mut World) {
    world.wild_zones = [0; 64];
    for thing in world.things.iter() {
        if thing.class == ThingClass::Person(PersonKind::Wild) && !thing.dormant {
            let count = &mut world.wild_zones[zone(thing.pos)];
            *count = count.wrapping_add(1);
        }
    }
}

/// Counts a person removed (`0x4d4b50`) out at once: its tribe has one
/// fewer of its kind, or for a wild man there is one fewer, if any. (A
/// ghost, counted apart, is passed over.)
pub fn removed(world: &mut World, thing: &Thing) {
    match (thing.class, thing.tribe) {
        (ThingClass::Person(PersonKind::Wild), _) => {
            if world.wild_men > 0 {
                world.wild_men -= 1;
            }
        }
        (ThingClass::Person(_), _) if thing.person.is_some_and(|person| person.ghost) => {}
        (ThingClass::Person(kind), Some(tribe)) => {
            let count = &mut world.tribes[tribe.index()].people[kind as usize];
            *count = count.wrapping_sub(1);
        }
        _ => {}
    }
}

/// Counts a person just made.
pub fn born(world: &mut World, tribe: Tribe, kind: PersonKind) {
    world.tribes[tribe.index()].people[kind as usize] += 1;
}

/// What a tribe's people count for, each by its kind.
pub fn heads(world: &World, tribe: Tribe) -> i32 {
    let state = &world.tribes[tribe.index()];
    state
        .people
        .iter()
        .zip(world.rules.head_count)
        .map(|(&people, count)| people as i32 * count as i32)
        .sum()
}

/// How many of a tribe's people there are, of every kind but its angels
/// of death (`0x91d`, which the count passes over for an angel,
/// `0x4ecf02`).
pub fn everyone(world: &World, tribe: Tribe) -> i32 {
    world.tribes[tribe.index()]
        .people
        .iter()
        .enumerate()
        .filter(|&(kind, _)| kind != PersonKind::AngelOfDeath as usize)
        .map(|(_, &people)| people as i32)
        .sum()
}

/// Whether a tribe has room for more people (`0x41b240`): what its people
/// count for, and one more, against the room its finished huts make and
/// what it has besides, which is never more than 200.
pub fn has_room(world: &World, tribe: Tribe) -> bool {
    let state = &world.tribes[tribe.index()];
    // One that has made its last stand grows no more.
    if state.last_stand {
        return false;
    }
    let huts: i32 = [
        BuildingKind::SmallHut,
        BuildingKind::MediumHut,
        BuildingKind::LargeHut,
    ]
    .iter()
    .map(|kind| {
        let number = kind.number() as usize;
        state.finished[number] as i32 * world.rules.hut_room[number] as i32
    })
    .sum();
    heads(world, tribe) + 1 < (huts + state.room).min(MOST_ROOM)
}

/// Whether there is room for one who has died to be made again
/// (`0x4da9e0`): fewer wild men and tribes' people in all than there were
/// wild men to begin with and room besides for each tribe in the game.
pub fn room_to_come_back(world: &World) -> bool {
    let (mut cap, mut all) = (world.wild_men_at_start, world.wild_men);
    for tribe in Tribe::ALL {
        if world.tribes[tribe.index()].in_play {
            cap += world.tribes[tribe.index()].room;
            all += everyone(world, tribe);
        }
    }
    all < cap
}
