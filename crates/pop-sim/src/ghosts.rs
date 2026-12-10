//! Ghost army (effect model 12, state 13; turn at `0x50d1a0`): it throws
//! up debris where it comes down, and a few turns later makes ghosts of
//! the strongest kind of its tribe's people round it.

use pop_world::thing::effect;
use pop_world::{Effect, MAP_SIZE, PersonKind, State, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::volcano::half_cells;

/// The turn it makes its ghosts on.
const MAKES_ON: i16 = 5;
/// The most ghosts a tribe keeps: past it, the furthest go.
const MOST_GHOSTS: i32 = 60;
/// How far either way of it along x and z a ghost may be made.
const SPREAD: u16 = 0x100;

/// Makes a Ghost army where it comes down.
pub fn make(world: &mut World, tribe: Tribe, at: WorldPos, height: i16) {
    let ground = world.land.height_at(at);
    let Some(thing) = world
        .things
        .make(ThingClass::Marker(7, effect::GHOST_ARMY), Some(tribe), at)
    else {
        return;
    };
    thing.height = height.max(ground);
    thing.effect = Some(Effect::GhostArmy { turns: 0 });
}

/// How strong a kind of person is, as Ghost army goes by it (the byte at
/// `0x1d` of its row of the people table).
fn rank(kind: PersonKind) -> u8 {
    match kind {
        PersonKind::Brave => 1,
        PersonKind::Warrior => 2,
        PersonKind::Spy => 3,
        PersonKind::Preacher => 4,
        PersonKind::Firewarrior => 5,
        PersonKind::Shaman => 6,
        PersonKind::Wild | PersonKind::AngelOfDeath => 0,
    }
}

/// A turn of Ghost army (`0x50d1a0`). Its turns go up. On the first it
/// throws up 81 pieces of debris in its cell, as Teleport does. On the
/// fifth:
///
/// * Unless its tribe is a computer player's, it looks through its own
///   cell and the eight round it for its tribe's people, and takes the
///   strongest kind among them (see [`rank`]); with none, braves.
/// * It makes 6 braves, 3 warriors, preachers, spies or firewarriors, or
///   1 shaman, each two draws (`& 0x1ff`) from `0x100` before it along x
///   and z, as ghosts (flag `0x800` of `0x10`).
/// * Before that, if the tribe would then have more than 60 ghosts, for
///   each over it the ghost furthest from it that is not dying is put
///   straight into dying (state 3), braves first, then the shaman, then
///   the rest.
///
/// Then it goes.
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(Effect::GhostArmy { turns }) = thing.effect else {
        return;
    };
    let turns = turns + 1;
    thing.effect = Some(Effect::GhostArmy { turns });
    let (at, tribe) = (thing.pos, thing.tribe);
    let Some(tribe) = tribe else {
        return;
    };
    if turns == 1 {
        crate::teleport::debris_in_cell(world, tribe, at);
    }
    if turns != MAKES_ON {
        return;
    }
    let kind = if world.tribes[tribe.index()].player == 1 {
        PersonKind::Brave
    } else {
        strongest_round(world, tribe, at).unwrap_or(PersonKind::Brave)
    };
    let ghosts = match kind {
        PersonKind::Brave => 6,
        PersonKind::Shaman => 1,
        _ => 3,
    };
    let over = ghosts + world.tribes[tribe.index()].ghosts - MOST_GHOSTS;
    for _ in 0..over {
        lay_one(world, tribe, at);
    }
    for _ in 0..ghosts {
        let x = (world.random.next() & 0x1ff) as u16;
        let z = (world.random.next() & 0x1ff) as u16;
        let place = WorldPos::new(
            x.wrapping_add(at.x).wrapping_sub(SPREAD),
            z.wrapping_add(at.z).wrapping_sub(SPREAD),
        );
        let Some(ghost) = crate::people::make(world, kind, tribe, place, 0) else {
            continue;
        };
        if let Some(person) = world.things.get_mut(ghost).and_then(|g| g.person.as_mut()) {
            person.ghost = true;
        }
    }
    world.things.remove(id);
}

/// The strongest kind of the tribe's people in the cell a place is in and
/// the eight round it; none if there are none, or only wild men or the
/// angel.
fn strongest_round(world: &World, tribe: Tribe, at: WorldPos) -> Option<PersonKind> {
    let (cx, cz) = ((at.x >> 9) as usize, (at.z >> 9) as usize);
    let mut best = None::<PersonKind>;
    for dz in [0, 1, 2] {
        for dx in [0, 1, 2] {
            let (x, z) = ((cx + MAP_SIZE + dx - 1), (cz + MAP_SIZE + dz - 1));
            for other in world.things.in_cell(x, z) {
                let Some(other) = world.things.get(other) else {
                    continue;
                };
                let ThingClass::Person(kind) = other.class else {
                    continue;
                };
                if other.tribe == Some(tribe) && best.is_none_or(|best| rank(kind) > rank(best)) {
                    best = Some(kind);
                }
            }
        }
    }
    best.filter(|&kind| rank(kind) > 0)
}

/// Puts the tribe's ghost furthest from a place into dying, of the braves
/// if there are any, else the shaman, else the rest (`0x450590`, the
/// first of equals in the tribe's list). One past saving is chosen but
/// left as it is.
fn lay_one(world: &mut World, tribe: Tribe, at: WorldPos) {
    let from = half_cells(at);
    let mut furthest: [Option<(i32, ThingId)>; 3] = [None; 3];
    for id in world.things.turn_order().into_iter().rev() {
        let Some(thing) = world.things.get(id) else {
            continue;
        };
        let (ThingClass::Person(kind), Some(person)) = (thing.class, thing.person) else {
            continue;
        };
        if thing.tribe != Some(tribe) || thing.dormant || !person.ghost {
            continue;
        }
        if person.state == State::DYING {
            continue;
        }
        let which = match kind {
            PersonKind::Brave => 0,
            PersonKind::Shaman => 1,
            _ => 2,
        };
        let far = apart_squared(from, half_cells(thing.pos));
        if furthest[which].is_none_or(|(most, _)| most < far) && far > 0 {
            furthest[which] = Some((far, id));
        }
    }
    let Some((_, id)) = furthest.into_iter().flatten().next() else {
        return;
    };
    if let Some(person) = world.things.get_mut(id).and_then(|t| t.person.as_mut())
        && !crate::people::past_saving(person.state)
    {
        person.came_from = person.state;
        person.state = State::DYING;
    }
}

/// How far apart two half cells are, squared, in half cells the short
/// way round (`0x450590`).
pub(crate) fn apart_squared(a: (u8, u8), b: (u8, u8)) -> i32 {
    let short = |a: u8, b: u8| {
        let way = (b as i32 - a as i32).abs();
        if way >= 0x81 { 0x100 - way } else { way }
    };
    let (dx, dz) = (short(a.0, b.0), short(a.1, b.1));
    dx * dx + dz * dz
}
