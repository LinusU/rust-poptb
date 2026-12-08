//! Armageddon (effect model 86, state 71; set up at `0x477060`, turn at
//! `0x4772e0`): the world is cleared of all but the tribes' fighters and
//! their shamans, who are gathered at their reincarnation sites, while an
//! arena is raised where it came down; then they are brought there to
//! fight it out.
//!
//! Only its setting up and its first stage, raising the arena, are
//! ported; see "Armageddon" in `docs/original-engine.md`.

use pop_world::thing::{effect, scenery};
use pop_world::{
    Armageddon, Effect, PersonKind, SceneryKind, ThingClass, ThingId, Tribe, World, WorldPos,
};

use crate::{census, effects, people};

/// How many tribes there may be.
const TRIBES: usize = 4;

/// How long the arena takes to rise: it is begun with this many turns to
/// go, and the land moves from half way.
const RAISING: i16 = 0x80;
const LAND_MOVES: i16 = 0x40;
/// How far from it the land is raised, and the side of the square of
/// cells looked through, round its own.
const ARENA_REACH: u32 = 0x1600;
const ARENA_CELLS: i32 = pop_world::rules::ARENA_CELLS as i32;

/// No tribe of more than this many is gathered whole: the biggest is cut
/// down to it and the rest alike.
const MOST_GATHERED: i32 = 120;
/// How many of a tribe's people make one of its shares.
const SHARE: i32 = 180;
/// How long the light lasts where one is taken out of the world.
const PASSING_LIGHT_LIFE: i16 = 15;
/// How many stones a site has, which sink one after the other.
const STONES: i16 = 7;

/// Whether a tribe is in play as Armageddon sees it (`0x419480`).
fn in_play(world: &World, tribe: Tribe) -> bool {
    world.tribes[tribe.index()].in_play
}

/// Makes Armageddon (`0x477060`). Unless two tribes or more are in play,
/// it is made but does nothing. Otherwise it goes to the middle of its
/// cell, and:
///
/// * The tribes in play are given their order.
/// * Wild men and angels are taken out with a light where they stood;
///   every other thing but the people, trees, fires, stones and the
///   kindling goes.
/// * Each tribe in play is gathered at its reincarnation site, its
///   people made anew there, held (see [`gather`]).
/// * It begins at stage 0.
pub fn make(world: &mut World, tribe: Tribe, at: WorldPos, height: i16) {
    let Some(thing) = world
        .things
        .make(ThingClass::Marker(7, effect::ARMAGEDDON), Some(tribe), at)
    else {
        return;
    };
    thing.height = height;
    let id = thing.id;
    thing.effect = Some(Effect::Armageddon(Armageddon::default()));
    let playing = Tribe::ALL
        .into_iter()
        .filter(|&tribe| in_play(world, tribe))
        .count();
    if playing <= 1 {
        return;
    }
    let at = WorldPos::new((at.x & 0xfe00) + 0x100, (at.z & 0xfe00) + 0x100);
    world.things.move_to(id, at);
    world.armageddon = true;
    let mut armageddon = Armageddon::default();
    let mut next = 0;
    for tribe in Tribe::ALL {
        if in_play(world, tribe) {
            armageddon.order[tribe.index()] = next;
            next += 1;
        }
    }
    clear(world, id);
    gather(world, &mut armageddon);
    armageddon.fresh = true;
    if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Armageddon(armageddon));
    }
}

/// Takes a person out of the world at once, with a light where it was
/// (`0x4d4d10`).
fn take_out(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (tribe, at, height) = (thing.tribe, thing.pos, thing.height);
    let (things, land) = (&mut world.things, &world.land);
    if let Some(light) = effects::make(things, land, effect::PASSING_LIGHT, tribe, at, height) {
        light.effect = Some(Effect::Passing {
            life: PASSING_LIGHT_LIFE,
        });
    }
}

/// Whether a stone head is the only one in its cell.
fn lone_head(world: &World, id: ThingId) -> bool {
    let Some(thing) = world.things.get(id) else {
        return false;
    };
    let (cx, cz) = thing.pos.cell();
    world
        .things
        .in_cell(cx, cz)
        .filter(|&there| {
            world
                .things
                .get(there)
                .is_some_and(|thing| thing.class == ThingClass::Scenery(SceneryKind::StoneHead))
        })
        .count()
        <= 1
}

/// Clears the world (`0x477b90`), going through the things newest first.
fn clear(world: &mut World, itself: ThingId) {
    for id in world.things.turn_order() {
        let Some(thing) = world.things.get(id) else {
            continue;
        };
        let goes = match thing.class {
            ThingClass::Person(kind) => {
                if matches!(kind, PersonKind::Wild | PersonKind::AngelOfDeath) {
                    take_out(world, id);
                    true
                } else {
                    false
                }
            }
            // Buildings are emptied (not ported).
            ThingClass::Building(_) => false,
            // Scenery goes with a light where it stood, as people do; all
            // but trees, fires and stones. A stone head that is the only
            // one in its cell sinks instead (state 12, `0x4a6e20`; its
            // sinking is not ported).
            ThingClass::Scenery(kind) => {
                let goes = kind.flags() & scenery::GROWS == 0
                    && !matches!(kind, SceneryKind::Fire | SceneryKind::ReincarnationPillar);
                if goes {
                    take_out(world, id);
                }
                goes && !(kind == SceneryKind::StoneHead && lone_head(world, id))
            }
            ThingClass::Marker(7, model) => {
                id != itself && model != effect::ARMAGEDDON && model != effect::KINDLING
            }
            // A shape no one has begun is given up (not ported).
            ThingClass::Shape => false,
            _ => true,
        };
        if goes {
            world.things.remove(id);
        }
    }
    world.things.relist();
}

/// Gathers the tribes in play (`0x477890`). For each, how many of its
/// people there are of each kind is cut down, so that the biggest tribe
/// in play has no more than 120 in all: each kind by the same share, but
/// one at least of each kind it had. Wild men, shamans and angels are
/// not gathered. Then all of the tribes' people but the shamans go, and
/// they are made anew at their tribe's reincarnation site in that
/// number, a kind at a time, held there. Each tribe's shaman is brought
/// there too, with a light where she comes.
fn gather(world: &mut World, armageddon: &mut Armageddon) {
    let playing: Vec<Tribe> = Tribe::ALL
        .into_iter()
        .filter(|&tribe| in_play(world, tribe))
        .collect();
    let biggest = playing
        .iter()
        .map(|&tribe| census::everyone(world, tribe))
        .fold(1, i32::max);
    let share = if biggest > MOST_GATHERED {
        (MOST_GATHERED << 12) / biggest
    } else {
        0x1000
    };
    let mut counts = [[0i32; 8]; TRIBES];
    for tribe in Tribe::ALL {
        for (index, count) in counts[tribe.index()].iter_mut().enumerate() {
            *count = world.tribes[tribe.index()].people[index] as i32;
        }
    }
    for &tribe in &playing {
        for (index, count) in counts[tribe.index()].iter_mut().enumerate() {
            let kind = KINDS[index];
            if matches!(
                kind,
                PersonKind::Wild | PersonKind::Shaman | PersonKind::AngelOfDeath
            ) {
                *count = 0;
            } else if *count >= 1 {
                *count = ((*count * share) >> 12).max(1);
            }
        }
    }
    for id in world.things.turn_order() {
        if let Some(thing) = world.things.get(id)
            && let ThingClass::Person(kind) = thing.class
            && thing.tribe.is_some()
            && kind != PersonKind::Shaman
        {
            world.things.remove(id);
        }
    }
    world.things.relist();
    census::count(world);
    for &tribe in &playing {
        let site = world.tribes[tribe.index()].site;
        for (index, &count) in counts[tribe.index()].iter().enumerate() {
            for _ in 0..count {
                let Some(id) = people::make(world, KINDS[index], tribe, site, 0) else {
                    continue;
                };
                if let Some(motion) = world.things.get_mut(id).and_then(|t| t.motion.as_mut()) {
                    motion.held = true;
                }
            }
        }
    }
    census::count(world);
    for &tribe in &playing {
        armageddon.shares[tribe.index()] = (census::everyone(world, tribe) / SHARE).max(1) as u8;
        let site = world.tribes[tribe.index()].site;
        // A tribe without a shaman is given one (`0x4da0f0`; not ported).
        let Some(shaman) = crate::spells::shaman(world, tribe) else {
            continue;
        };
        world.things.move_to(shaman, site);
        if let Some(thing) = world.things.get_mut(shaman) {
            thing.height = world.land.height_at(site);
        }
        take_out(world, shaman);
    }
}

/// The kinds of people, by their index in a tribe's count.
const KINDS: [PersonKind; 8] = [
    PersonKind::Wild,
    PersonKind::Brave,
    PersonKind::Warrior,
    PersonKind::Preacher,
    PersonKind::Spy,
    PersonKind::Firewarrior,
    PersonKind::Shaman,
    PersonKind::AngelOfDeath,
];

/// A turn of Armageddon (`0x4772e0`). Stage 0 raises the arena; then,
/// in stage 1, everyone is to be brought there (not ported).
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Armageddon(mut armageddon)) = thing.effect else {
        return;
    };
    let (at, age) = (thing.pos, thing.age);
    if armageddon.stage == 0 {
        if armageddon.fresh {
            armageddon.fresh = false;
            armageddon.showing = 0;
            armageddon.raises = true;
            armageddon.shows = true;
            armageddon.sinks_stones = true;
            armageddon.raising = RAISING;
        }
        if armageddon.raises {
            armageddon.raises = !raise(world, at, &mut armageddon);
        }
        if armageddon.sinks_stones {
            sink_stones(world);
            armageddon.sinks_stones = false;
        }
        if !armageddon.raises {
            armageddon.stage = 1;
            armageddon.fresh = true;
        }
    }
    if armageddon.showing != 0 && age & 0x1f == 0 && armageddon.showing <= 3 {
        armageddon.showing += 1;
    }
    if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Armageddon(armageddon));
    }
}

/// Raises the arena a turn further (`0x477d50`); whether it is done.
///
/// It goes through the cells of a square 24 across round its own, by
/// rows along x from the lowest z, those whose corner is within `0x1600`
/// of it. On its first turn, a tree in one of them (but one that has
/// flag 4 at `0x90`) is set alight there (kindling of its owner's), and
/// a building is destroyed (not ported). From half way on each of those
/// cells' heights comes the rest of the way to the arena's by the share
/// of the turns left, and the land round it is set up afresh.
fn raise(world: &mut World, at: WorldPos, armageddon: &mut Armageddon) -> bool {
    let (cx, cz) = at.cell();
    let (cx, cz) = (cx as i32, cz as i32);
    let first = -(ARENA_CELLS / 2 - 1);
    let cells = || {
        (0..ARENA_CELLS).flat_map(move |row| {
            (0..ARENA_CELLS).map(move |column| (row, column, cx + first + column, cz + first + row))
        })
    };
    if armageddon.raising == RAISING {
        for (_, _, x, z) in cells() {
            let corner = WorldPos::new(((x & 0x7f) << 9) as u16, ((z & 0x7f) << 9) as u16);
            if crate::fights::distance(corner, at) > ARENA_REACH {
                continue;
            }
            let there: Vec<ThingId> = world
                .things
                .in_cell(x.rem_euclid(128) as usize, z.rem_euclid(128) as usize)
                .collect();
            for id in there {
                let Some(thing) = world.things.get(id) else {
                    continue;
                };
                if let ThingClass::Scenery(kind) = thing.class
                    && kind.flags() & scenery::GROWS != 0
                {
                    let tribe = thing.tribe;
                    let (things, land) = (&mut world.things, &world.land);
                    if let Some(kindling) =
                        effects::make(things, land, effect::KINDLING, tribe, corner, 0)
                    {
                        kindling.effect = Some(Effect::Kindling);
                    }
                }
            }
        }
    }
    if armageddon.raising <= LAND_MOVES {
        if armageddon.raising == LAND_MOVES {
            armageddon.showing = 1;
        }
        let heights = std::mem::take(&mut world.rules.arena_heights);
        for (row, column, x, z) in cells() {
            let corner = WorldPos::new(((x & 0x7f) << 9) as u16, ((z & 0x7f) << 9) as u16);
            if crate::fights::distance(corner, at) > ARENA_REACH {
                continue;
            }
            // The heights are taken from the last back.
            let Some(&wanted) = heights
                .len()
                .checked_sub(1 + (row * ARENA_CELLS + column) as usize)
                .and_then(|index| heights.get(index))
            else {
                continue;
            };
            let wanted = wanted as i32;
            let now = world.land.height(x, z) as i16 as i32;
            let height = (wanted - now) / armageddon.raising as i32 + now;
            world.land.write_height(x, z, height as u16);
        }
        world.rules.arena_heights = heights;
        world.land.set_up_later(cx, cz, 0x10);
        effects::shake_within(world, cx, cz, 0x10);
    }
    armageddon.raising -= 1;
    armageddon.raising <= 0
}

/// Sets each tribe in play to have its stones sink (`0x4781d0`). (Unless
/// it is a computer player's: not ported.) A tribe's ghosts go.
fn sink_stones(world: &mut World) {
    for tribe in Tribe::ALL {
        if !in_play(world, tribe) {
            continue;
        }
        let (things, land) = (&mut world.things, &world.land);
        if let Some(sinking) = effects::make(
            things,
            land,
            effect::SINKING,
            Some(tribe),
            WorldPos::new(0, 0),
            0,
        ) {
            sinking.effect = Some(Effect::Sinking {
                tribe,
                next: STONES,
            });
        }
        if world.tribes[tribe.index()].ghosts != 0 {
            let ghosts: Vec<ThingId> = world
                .things
                .iter()
                .filter(|thing| {
                    thing.tribe == Some(tribe) && thing.person.is_some_and(|person| person.ghost)
                })
                .map(|thing| thing.id)
                .collect();
            for ghost in ghosts {
                world.things.remove(ghost);
            }
        }
    }
}

/// A turn of what has a tribe's stones sink (`0x515110`): every eighth
/// turn of its own it sets the next of them sinking, and once past the
/// first it goes.
pub fn sinking_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Sinking { tribe, next }) = thing.effect else {
        return;
    };
    if thing.age & 7 != 0 {
        return;
    }
    let stone = world.tribes[tribe.index()]
        .stones
        .get(next as usize)
        .copied()
        .flatten();
    if let Some(stone) = stone
        && let Some(stone) = world.things.get_mut(stone).and_then(|t| t.stone.as_mut())
    {
        stone.sinking = true;
        stone.rising = false;
        stone.entered = true;
    }
    if next - 1 < 0 {
        world.things.remove(id);
    } else if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Sinking {
            tribe,
            next: next - 1,
        });
    }
}
