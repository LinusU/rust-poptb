//! The spells a shaman casts on her own people, which work through the
//! people round where they come down: Invisibility (effect model 13,
//! state 14, turn at `0x50a89d`), Shield (model 82, state 68, turn at
//! `0x50aed7`) and Bloodlust (model 87, state 72, turn at `0x50af29`).

use pop_world::thing::effect;
use pop_world::{Effect, PersonKind, Thing, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::fights::distance;

/// How many cells across the square is that a charm looks through. How
/// many people each takes and for how long are the balance file's
/// (`0x5aa4d8`, `0x5aa4dc`, `0x5aa4e0`; `0x5aa4f0`, `0x5aa4f8`,
/// `0x5aa508`).
const CELLS: i32 = 3;

/// Makes a charm where the spell comes down; it works on its first turn.
pub fn make(world: &mut World, model: u8, tribe: Tribe, at: WorldPos, height: i16) {
    let ground = world.land.height_at(at);
    let Some(thing) = world
        .things
        .make(ThingClass::Marker(7, model), Some(tribe), at)
    else {
        return;
    };
    thing.height = height.max(ground);
    thing.effect = Some(Effect::Charm);
}

/// The sound of Invisibility taking people.
const INVISIBLE: u16 = 0x31;

/// A charm's turn: it works on the people round it and goes.
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (ThingClass::Marker(_, model), Some(tribe), at) = (thing.class, thing.tribe, thing.pos)
    else {
        return;
    };
    if model == effect::INVISIBILITY {
        let chosen = pick(world, tribe, at, world.rules.charm_people[0], |other| {
            other.class != ThingClass::Person(PersonKind::Shaman)
                && other.person.is_some_and(|person| person.invisible == 0)
        });
        let turns = world.rules.charm_for[0];
        // Taking anyone, it is heard (`0x50a89d`).
        if !chosen.is_empty() {
            crate::sounds::at(world, at, INVISIBLE);
        }
        for other in chosen {
            if let Some(person) = world.things.get_mut(other).and_then(|o| o.person.as_mut()) {
                person.invisible = turns;
            }
        }
    }
    // Shield takes anyone of its tribe but the shaman, the angel of
    // death and those shielded already (`0x5156b0`; and with flags `0x800`
    // or `0x4000` of `0x10`, not seen).
    if model == effect::SHIELD {
        let chosen = pick(world, tribe, at, world.rules.charm_people[1], |other| {
            !matches!(
                other.class,
                ThingClass::Person(
                    PersonKind::Shaman | PersonKind::AngelOfDeath | PersonKind::Wild
                )
            ) && other.person.is_some_and(|person| person.shielded == 0)
        });
        let turns = world.rules.charm_for[1];
        for other in chosen {
            if let Some(person) = world.things.get_mut(other).and_then(|o| o.person.as_mut()) {
                person.shielded = turns;
            }
        }
    }
    // Bloodlust takes them as Shield does, but for those in a bloodlust
    // already instead of those shielded (`0x515650`).
    if model == effect::BLOODLUST {
        let chosen = pick(world, tribe, at, world.rules.charm_people[2], |other| {
            !matches!(
                other.class,
                ThingClass::Person(
                    PersonKind::Shaman | PersonKind::AngelOfDeath | PersonKind::Wild
                )
            ) && other.person.is_some_and(|person| person.bloodlust == 0)
        });
        let turns = world.rules.charm_for[2];
        for other in chosen {
            if let Some(person) = world.things.get_mut(other).and_then(|o| o.person.as_mut()) {
                person.bloodlust = turns;
            }
        }
    }
    world.things.remove(id);
}

/// Picks the people of a tribe a charm works on (see [`pick_any`]).
pub(crate) fn pick(
    world: &mut World,
    tribe: Tribe,
    at: WorldPos,
    most: usize,
    fits: impl Fn(&Thing) -> bool,
) -> Vec<ThingId> {
    pick_any(world, at, most, |thing| {
        matches!(thing.class, ThingClass::Person(_)) && thing.tribe == Some(tribe) && fits(thing)
    })
}

/// Picks the things a spell works on (`0x515e30`): of those
/// in the three by three cells round its own (a row along x at a time,
/// each cell's list from its head) that `fits`, the `most` nearest to it
/// (`0x4503f0`, as a 16-bit number). The original strings them into a
/// list with the last found first and takes the nearest one after
/// another, the first in that list of equals; then it works on those
/// taken in that order. Everyone in that list, taken or not, has its
/// count at `0x87` (how long it has been idle), where it kept how far
/// it was, set to 0.
pub(crate) fn pick_any(
    world: &mut World,
    at: WorldPos,
    most: usize,
    fits: impl Fn(&Thing) -> bool,
) -> Vec<ThingId> {
    let (cx, cz) = ((at.x >> 9) as i32, (at.z >> 9) as i32);
    let half = CELLS / 2;
    let mut list: Vec<(ThingId, u16)> = Vec::new();
    for dz in -half..CELLS - half {
        for dx in -half..CELLS - half {
            let (x, z) = ((cx + dx).rem_euclid(128), (cz + dz).rem_euclid(128));
            for other in world.things.in_cell(x as usize, z as usize) {
                let Some(thing) = world.things.get(other) else {
                    continue;
                };
                if fits(thing) {
                    list.push((other, distance(at, thing.pos) as u16));
                }
            }
        }
    }
    list.reverse();
    let mut taken = vec![false; list.len()];
    for _ in 0..most.min(list.len()) {
        let nearest = list
            .iter()
            .enumerate()
            .filter(|&(index, _)| !taken[index])
            .min_by_key(|&(index, &(_, far))| (far, index));
        if let Some((index, _)) = nearest {
            taken[index] = true;
        }
    }
    for &(other, _) in &list {
        if let Some(person) = world.things.get_mut(other).and_then(|o| o.person.as_mut()) {
            person.idle = 0;
        }
    }
    list.iter()
        .zip(taken)
        .filter(|&(_, taken)| taken)
        .map(|(&(other, _), _)| other)
        .collect()
}

/// The sound of an invisible person coming into sight.
pub(crate) const SEEN_AGAIN: u16 = 0x35;

/// The end of a person's turn: every eighth turn of its own, an
/// invisible, shielded or bloodlusting one has an eighth less to stay so
/// (`0x4d3ba4`, `0x4d3c74`, `0x4d3c95`). One no longer invisible is
/// heard coming into sight (sound `0x35`).
pub(crate) fn fade(world: &mut World, thing: &mut Thing) {
    let (age, pos) = (thing.age, thing.pos);
    if let Some(person) = thing.person.as_mut()
        && age & 7 == 0
    {
        if person.invisible == 1 {
            crate::sounds::at(world, pos, SEEN_AGAIN);
        }
        person.invisible = person.invisible.saturating_sub(1);
        person.shielded = person.shielded.saturating_sub(1);
        person.bloodlust = person.bloodlust.saturating_sub(1);
    }
}
