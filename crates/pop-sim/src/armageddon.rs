//! Armageddon (effect model 86, state 71; set up at `0x477060`, turn at
//! `0x4772e0`): the world is cleared of all but the tribes' fighters and
//! their shamans, who are gathered at their reincarnation sites, while an
//! arena is raised where it came down; then they are brought there to
//! fight it out.
//!
//! Ported: its setting up, raising the arena, bringing everyone into it
//! (state 39), and the fight, where everyone but the shamans guards the
//! arena (see [`crate::guard`]), the shamans cast at each other, and the
//! player's winning ends it. See "Armageddon" in `docs/original-engine.md`.

use pop_world::person::State;
use pop_world::thing::{effect, scenery};
use pop_world::{
    Aim, Armageddon, BuildingKind, Effect, Order, PersonKind, SceneryKind, Thing, ThingClass,
    ThingId, Tribe, World, WorldPos,
};

use crate::{census, downfall, effects, heads, people};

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
    let state = &world.tribes[tribe.index()];
    state.in_play && state.out <= OUT_AWHILE
}

/// How long a beaten tribe is still in play as Armageddon sees it: until
/// its count of being out has gone past this (see `defeat`).
const OUT_AWHILE: i32 = 0x60;

/// Makes Armageddon (`0x477060`). Unless two tribes or more are in play,
/// it is made but does nothing. Otherwise it goes to the middle of its
/// cell, and:
///
/// * The tribes in play are given their order.
/// * Wild men and angels are taken out with a light where they stood;
///   every other thing but the people, trees, fires, stones and the
///   kindling goes, and those in buildings come out.
/// * Every building becomes one of its tribe's people where it stood
///   (see [`becomes`]) and is gone.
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
    thing.effect = Some(Effect::Armageddon(Armageddon {
        waiting: -1,
        ..Armageddon::default()
    }));
    let playing = Tribe::ALL
        .into_iter()
        .filter(|&tribe| in_play(world, tribe))
        .count();
    if playing <= 1 {
        return;
    }
    let at = WorldPos::new((at.x & 0xfe00) + 0x100, (at.z & 0xfe00) + 0x100);
    world.things.move_to(id, at);
    world.armageddon = Some(id);
    for tribe in &mut world.tribes {
        tribe.all_in_arena = false;
    }
    let mut armageddon = Armageddon {
        waiting: -1,
        ..Armageddon::default()
    };
    let mut next = 0;
    for tribe in Tribe::ALL {
        if in_play(world, tribe) {
            armageddon.order[tribe.index()] = next;
            next += 1;
        }
    }
    clear(world, id);
    pull_down_all(world);
    gather(world, &mut armageddon);
    number(world);
    armageddon.fresh = true;
    if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Armageddon(armageddon));
    }
    if let Some(thing) = world.things.get(id).cloned() {
        crate::sounds::going_on(world, &thing, MADE, 2);
    }
}

/// The slots buildings are looked for in.
const BUILDING_SLOTS: u32 = 0x280;

/// Every building, by its slot, is made one of its tribe's people where
/// it stands and removed (after `0x477b90` in `0x477060`).
fn pull_down_all(world: &mut World) {
    let mut buildings: Vec<ThingId> = world
        .things
        .iter()
        .filter(|thing| {
            matches!(thing.class, ThingClass::Building(_)) && thing.id.0 < BUILDING_SLOTS
        })
        .map(|thing| thing.id)
        .collect();
    buildings.sort_by_key(|id| id.0);
    for id in buildings {
        let Some(thing) = world.things.get(id) else {
            continue;
        };
        if let ThingClass::Building(kind) = thing.class
            && let (Some(person), Some(tribe)) = (becomes(kind), thing.tribe)
        {
            let at = thing.pos;
            people::make(world, person, tribe, at, 0);
        }
        downfall::remove(world, id);
    }
}

/// The person a building becomes (`0x40` and `0x41` of its row): who it
/// trains, or else a brave for a hut, a tower or a boat or balloon hut.
fn becomes(kind: BuildingKind) -> Option<PersonKind> {
    kind.trains().or(match kind {
        BuildingKind::SmallHut
        | BuildingKind::MediumHut
        | BuildingKind::LargeHut
        | BuildingKind::GuardTower
        | BuildingKind::BoatHut
        | BuildingKind::BalloonHut => Some(PersonKind::Brave),
        _ => None,
    })
}

/// Takes a person out of the world at once, with a light where it was
/// (`0x4d4d10`).
fn take_out(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (tribe, at, height) = (thing.tribe, thing.pos, thing.height);
    take_out_at(world, tribe, at, height);
}

/// One cleared away is heard going (`0x4d4d10` with its flag).
fn heard_going(world: &mut World, id: ThingId) {
    if let Some(at) = world.things.get(id).map(|thing| thing.pos) {
        crate::sounds::at(world, at, GOES);
    }
}

/// The sound of a thing cleared away.
const GOES: u16 = 0x22;

/// The light where one is taken out of the world, or comes into it.
fn take_out_at(world: &mut World, tribe: Option<Tribe>, at: WorldPos, height: i16) {
    let (things, land) = (&mut world.things, &world.land);
    if let Some(light) = effects::make(things, land, effect::PASSING_LIGHT, tribe, at, height) {
        light.effect = Some(Effect::Passing {
            life: PASSING_LIGHT_LIFE,
        });
    }
}

/// Clears the world (`0x477b90`), going through the things newest first.
fn clear(world: &mut World, itself: ThingId) {
    for id in world.things.turn_order() {
        let Some(thing) = world.things.get(id) else {
            continue;
        };
        let goes = match thing.class {
            ThingClass::Person(kind) => {
                // They go as people go.
                if matches!(kind, PersonKind::Wild | PersonKind::AngelOfDeath) {
                    take_out(world, id);
                    heard_going(world, id);
                    people::remove(world, id);
                }
                false
            }
            // Buildings are emptied, one at a time.
            ThingClass::Building(_) => {
                downfall::everyone_out(world, id);
                false
            }
            // Scenery goes with a light where it stood, as people do; all
            // but trees, fires and stones. A stone head that is the only
            // one in its cell sinks instead (`0x4a6e20`).
            ThingClass::Scenery(kind) => {
                let goes = world.rules.scenery_flags(kind) & scenery::GROWS == 0
                    && !matches!(kind, SceneryKind::Fire | SceneryKind::ReincarnationPillar);
                if goes {
                    take_out(world, id);
                    heard_going(world, id);
                }
                goes && !(kind == SceneryKind::StoneHead && heads::sinks(world, id))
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
            people::remove(world, id);
        }
    }
    world.things.relist();
    census::count(world);
    crate::mana::counted(world, world.tick);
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
    crate::mana::counted(world, world.tick);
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

/// Gives each of the tribes' people in play its place in the arena
/// (`0x4782d0`): its warriors first, then braves, preachers, spies and
/// firewarriors, each kind from the head of the tribe's list (the oldest
/// first), counting from 1.
fn number(world: &mut World) {
    let order = world.things.turn_order();
    for tribe in Tribe::ALL {
        if !in_play(world, tribe) {
            continue;
        }
        let mut place = 1;
        for kind in [
            PersonKind::Warrior,
            PersonKind::Brave,
            PersonKind::Preacher,
            PersonKind::Spy,
            PersonKind::Firewarrior,
        ] {
            for &id in order.iter().rev() {
                let Some(thing) = world.things.get_mut(id) else {
                    continue;
                };
                if thing.class != ThingClass::Person(kind) || thing.tribe != Some(tribe) {
                    continue;
                }
                if let Some(person) = thing.person.as_mut() {
                    person.arena_place = place;
                    place += 1;
                }
            }
        }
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

/// A turn of Armageddon (`0x4772e0`). Stage 0 raises the arena; stage 1
/// brings everyone there; stage 2 waits for the fight to begin and sees
/// to it until the player has won.
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Armageddon(mut armageddon)) = thing.effect else {
        return;
    };
    let (at, age) = (thing.pos, thing.age);
    let mut cheer = false;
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
    } else if armageddon.stage == 1 {
        if armageddon.fresh {
            armageddon.waiting = WAITING;
            armageddon.lingering = LINGERING;
            armageddon.fresh = false;
            bring_shamans(world, id, &armageddon);
        }
        if armageddon.waiting != 0 {
            armageddon.waiting -= 1;
            if armageddon.waiting == 0 {
                armageddon.sending = true;
            }
        }
        if armageddon.sending {
            armageddon.sending = !send_in(world, &armageddon);
        }
        if armageddon.waiting == 0 && !armageddon.sending && armageddon.lingering != 0 {
            armageddon.lingering -= 1;
            if armageddon.lingering == 0 {
                armageddon.stage = 2;
                armageddon.fresh = true;
            }
        }
    } else if armageddon.stage == 2 {
        if armageddon.fresh {
            armageddon.fresh = false;
            let draw = world.random.next();
            armageddon.starting = STARTING;
            armageddon.cheering = CHEERING;
            armageddon.stirring = (draw & 0x1f) as i16 + 0x20;
        }
        if armageddon.starting != 0 {
            armageddon.starting -= 1;
            if armageddon.starting == 0 {
                release(world, at);
                cheer = true;
            }
        }
        if armageddon.starting == 0 {
            stir(world, &mut armageddon);
            if armageddon.cheering != 0 {
                armageddon.cheering -= 1;
            }
        }
    }
    if armageddon.showing != 0 && age & 0x1f == 0 && armageddon.showing <= 3 {
        armageddon.showing += 1;
    }
    // While they are sent in, a tribe with some in the arena now and then
    // cheers, the louder the more of them are there (`0x2d`, from 6
    // `0x2e`, from 18 `0x2f`). As the fight begins every tribe cheers
    // (`0x30`), and while the crowd cheers on, a tribe does on an even
    // draw, and so then do all the tribes after it. Each is heard at one
    // of its people.
    for tribe in Tribe::ALL {
        if !in_play(world, tribe) {
            continue;
        }
        let heard_at = one_of(world, tribe);
        if armageddon.stage == 1 {
            let there = world.tribes[tribe.index()].in_arena as i32;
            if there >= 1 {
                let sound = match there {
                    18.. => 0x2f,
                    6.. => 0x2e,
                    _ => 0x2d,
                };
                let rest = census::everyone(world, tribe) - there;
                if world.random.next() % (rest / 4).max(2) as u32 == 1
                    && let Some(at) = heard_at
                {
                    crate::sounds::at(world, at, sound);
                }
            }
        } else if armageddon.stage == 2
            && armageddon.starting == 0
            && armageddon.cheering != 0
            && world.random.next() & 1 == 0
        {
            cheer = true;
        }
        if cheer && let Some(at) = heard_at {
            crate::sounds::at(world, at, CHEER);
        }
    }
    if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Armageddon(armageddon));
    }
    // Every eighth turn of its own it sees whether the player has won.
    if age & 7 == 0 && world.won && !world.several_players {
        end(world, id);
    }
}

/// Armageddon is over, the player having won (`0x477780`): each tribe's
/// shaman is to walk to where it stands, first in her queue, and those
/// in the arena are in their default states again.
fn end(world: &mut World, id: ThingId) {
    let Some(at) = world.things.get(id).map(|thing| thing.pos) else {
        return;
    };
    world.armageddon = None;
    for tribe in Tribe::ALL {
        if !in_play(world, tribe) {
            continue;
        }
        if let Some(shaman) = world.tribes[tribe.index()].shaman
            && let Some(thing) = world.things.get_mut(shaman)
            && let Some(person) = thing.person.as_mut()
        {
            person.queue(0, Order::Walk(at));
        }
        // Newest first, as the tribe's list goes.
        for id in world.things.turn_order() {
            let Some(mut thing) = world.things.get(id).cloned() else {
                continue;
            };
            let ThingClass::Person(kind) = thing.class else {
                continue;
            };
            if thing.tribe != Some(tribe)
                || thing.person.is_none_or(|person| person.state != State::ARMAGEDDON)
            {
                continue;
            }
            if let Some(motion) = thing.motion.as_mut() {
                crate::people::settle(motion);
            }
            if thing
                .person
                .is_some_and(|person| !crate::people::past_saving(person.state))
            {
                let state = crate::people::default_state(world, kind);
                crate::people::enter(world, &mut thing, state);
            }
            world.things.put_back(thing);
        }
    }
    world.things.remove(id);
}

/// The sound of a tribe cheering the fight on.
const CHEER: u16 = 0x30;

/// Where one of a tribe's people is, to hear it at.
fn one_of(world: &World, tribe: Tribe) -> Option<WorldPos> {
    world
        .things()
        .find(|thing| thing.tribe == Some(tribe) && matches!(thing.class, ThingClass::Person(_)))
        .map(|thing| thing.pos)
}

/// How long stage 2 waits before the fight begins, and how long the
/// crowd goes on cheering after.
const STARTING: i16 = 0x26;
const CHEERING: i16 = 0x80;

/// The fight begins (`0x478500`): everyone in play but the shamans is
/// told to guard the arena's cell, 14 half cells about it along each
/// axis, each tribe with an order of its own, first in its queue, and to
/// drop what it was doing. (Four orders are taken first, and with none
/// free nothing happens; not kept here.)
fn release(world: &mut World, at: WorldPos) {
    let cell = ((at.x >> 8) as u8 & 0xfe, (at.z >> 8) as u8 & 0xfe);
    let order = Order::Guard {
        cell,
        reach: (GUARD_REACH, GUARD_REACH),
        post: None,
    };
    let order_of_turns = world.things.turn_order();
    for tribe in Tribe::ALL {
        if !in_play(world, tribe) {
            continue;
        }
        for &id in order_of_turns.iter().rev() {
            let Some(thing) = world.things.get_mut(id) else {
                continue;
            };
            if thing.tribe != Some(tribe)
                || !matches!(thing.class, ThingClass::Person(_))
                || thing.class == ThingClass::Person(PersonKind::Shaman)
            {
                continue;
            }
            if let Some(person) = thing.person.as_mut() {
                person.new_order = true;
                person.queue(0, order);
            }
        }
    }
}

/// How far about the arena's cell its people guard, in half cells.
const GUARD_REACH: u8 = 0xe;

/// Stirs the shamans up now and then (`0x478610`): every 32 to 63 turns
/// (drawn afresh each time), if two tribes in play or more have their
/// shaman, each is shielded for 100 eighths of her turns while her tribe
/// has two people or more (flag `0x20000` of `0x14` too), and is not
/// otherwise. Then the shaman of the tribe with the fewest is cast at,
/// by the one after her in the order of the tribes, counted on from the
/// Armageddon's `0x89` (always 0): with Blast if she is shielded,
/// Lightning if not. One whose shield is taken away so is left with 1
/// life (`0x6e`), for the Lightning to kill.
fn stir(world: &mut World, armageddon: &mut Armageddon) {
    armageddon.stirring -= 1;
    if armageddon.stirring > 0 {
        return;
    }
    let draw = world.random.next();
    armageddon.stirring = (draw & 0x1f) as i16 + 0x20;
    let shamans: Vec<(Tribe, ThingId, i32)> = Tribe::ALL
        .into_iter()
        .filter(|&tribe| in_play(world, tribe))
        .filter_map(|tribe| {
            let shaman = crate::spells::shaman(world, tribe)?;
            Some((tribe, shaman, census::everyone(world, tribe)))
        })
        .collect();
    if shamans.len() < 2 {
        return;
    }
    for &(_, shaman, everyone) in &shamans {
        if let Some(person) = world
            .things
            .get_mut(shaman)
            .and_then(|it| it.person.as_mut())
        {
            if everyone >= 2 {
                person.shielded = SHIELDED;
            } else {
                if person.shielded != 0 {
                    person.life = 1;
                }
                person.shielded = 0;
            }
        }
    }
    let mut weakest = None;
    let mut fewest = 2000;
    for (index, &(_, _, everyone)) in shamans.iter().enumerate() {
        if everyone < fewest {
            fewest = everyone;
            weakest = Some(index);
        }
    }
    let Some(weakest) = weakest else {
        return;
    };
    let caster = (1..=shamans.len())
        .map(|step| step % shamans.len())
        .find(|&index| index != weakest);
    if let Some(caster) = caster {
        let (_, target, everyone) = shamans[weakest];
        let spell = if everyone >= 2 { BLAST } else { LIGHTNING };
        crate::spells::cast_at(world, shamans[caster].0, spell, target);
    }
}

/// How long the shamans are shielded for, in eighths of their turns, and
/// the spells they cast at each other.
const SHIELDED: u8 = 100;
const BLAST: u8 = 2;
const LIGHTNING: u8 = 3;

/// The sounds of Armageddon made and of its arena beginning to rise.
const MADE: u16 = 0xaf;
const RISES: u16 = 0xb0;

/// How much the player's view shakes while the arena is raised.
const ARENA_SHAKES: u8 = 0x10;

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
    // The player's view shakes the while.
    world.shake = ARENA_SHAKES;
    let (cx, cz) = at.cell();
    let (cx, cz) = (cx as i32, cz as i32);
    let first = -(ARENA_CELLS / 2 - 1);
    let cells = || {
        (0..ARENA_CELLS).flat_map(move |row| {
            (0..ARENA_CELLS).map(move |column| (row, column, cx + first + column, cz + first + row))
        })
    };
    if armageddon.raising == RAISING {
        crate::sounds::at(world, at, RISES);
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
                    && world.rules.scenery_flags(kind) & scenery::GROWS != 0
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

/// Sets each tribe in play but a forsaken one to have its stones sink
/// (`0x4781d0`). A tribe's ghosts go.
fn sink_stones(world: &mut World) {
    for tribe in Tribe::ALL {
        if !in_play(world, tribe) {
            continue;
        }
        if !world.tribes[tribe.index()].forsaken() {
            sink(world, tribe);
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

/// Has a tribe's stones sink, the last first: an effect of model 77 at
/// 0, 0 (state 63) that sees to it.
pub(crate) fn sink(world: &mut World, tribe: Tribe) {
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
    // The tribe keeps the slots of its stones, and whatever is in one now
    // is put into stage 2, as a stone that sinks is. (Of what is not a
    // stone, only a soul is ported: it fades again.)
    if let Some(thing) = stone.and_then(|id| world.things.get_mut(id)) {
        if let Some(stone) = thing.stone.as_mut() {
            stone.sinking = true;
            stone.rising = false;
            stone.entered = true;
        } else if let Some(soul) = thing.soul.as_mut() {
            crate::souls::fade(soul);
        }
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

/// How long stage 1 waits before sending the people into the arena, and
/// lingers once all are there.
const WAITING: i16 = 0x18;
const LINGERING: i16 = 100;
/// How far from the middle of the arena a tribe's people stand, the
/// rows behind the first, and its shaman; and how far out one wanders.
const FRONT: i32 = 0xa00;
const ROWS_APART: i32 = 0xa0;
const SHAMAN_STANDS: i32 = 0xd40;
const WANDERS: i32 = 0xec0;

/// Where in the arena one of a tribe's people stands (`0x4783a0`), by
/// its place: 0 the shaman, at `0xd40` from the middle a little to the
/// left of the tribe's way (0, a half, a quarter or three quarters of a
/// turn, by its order); from 1 on, in rows `0xa00` out across a twelfth
/// of a turn, an eighth of the tribe in each (at least 6), each row
/// `0xa0` further out; below 0, a place drawn about where the shaman is.
fn arena_spot(
    world: &mut World,
    at: WorldPos,
    armageddon: &Armageddon,
    tribe: Tribe,
    place: i16,
) -> WorldPos {
    let way = match armageddon.order[tribe.index()] {
        0 => 0,
        1 => 0x400,
        2 => 0x200,
        _ => 0x600,
    };
    let place = place as i32;
    let (from, way, far) = if place >= 1 {
        let in_a_row = (census::everyone(world, tribe) / 8).max(6);
        let row = (place - 1) / in_a_row;
        let across = ((place - 1) % in_a_row) * (0xaa / in_a_row) + way - 0x55;
        let from = crate::angel::along(at, across & 0x7ff, FRONT);
        (from, way, (row * ROWS_APART) as i16 as i32)
    } else if place == 0 {
        (at, (way - 0x8e) & 0x7ff, SHAMAN_STANDS)
    } else {
        let drawn = (world.random.next() % 0x11c) as i32;
        (at, way - drawn - 0x8e, WANDERS)
    };
    crate::angel::along(from, way, far)
}

/// Brings each tribe's shaman into the arena (`0x478860`), with a light
/// where she comes. (One is made for a tribe that has none: not
/// ported.)
fn bring_shamans(world: &mut World, id: ThingId, armageddon: &Armageddon) {
    let Some(at) = world.things.get(id).map(|thing| thing.pos) else {
        return;
    };
    for tribe in Tribe::ALL {
        if !in_play(world, tribe) {
            continue;
        }
        let Some(shaman) = crate::spells::shaman(world, tribe) else {
            continue;
        };
        let spot = arena_spot(world, at, armageddon, tribe, 0);
        world.things.move_to(shaman, spot);
        let ground = world.land.height_at(spot);
        if let Some(thing) = world.things.get_mut(shaman) {
            thing.height = ground;
        }
        take_out(world, shaman);
    }
}

/// Sends a share of each tribe's people into the arena (`0x4780e0`),
/// every fourth turn of the world: that many of those in its list (from
/// the head) that are not there already go into state 39. A tribe with
/// none left to send is done (bit `0x100` of `0x93d`). Whether all are.
fn send_in(world: &mut World, armageddon: &Armageddon) -> bool {
    if (world.tick + 1) & 3 != 0 {
        return false;
    }
    let mut done = true;
    let order = world.things.turn_order();
    for tribe in Tribe::ALL {
        if !in_play(world, tribe) || world.tribes[tribe.index()].all_in_arena {
            continue;
        }
        done = false;
        let share = armageddon.shares[tribe.index()] as i32;
        let (mut sent, mut any) = (0, false);
        for &id in order.iter().rev() {
            if sent >= share {
                break;
            }
            let Some(thing) = world.things.get(id) else {
                continue;
            };
            if thing.tribe != Some(tribe) || thing.dormant {
                continue;
            }
            let Some(person) = thing.person else {
                continue;
            };
            if matches!(
                thing.class,
                ThingClass::Person(PersonKind::Wild | PersonKind::AngelOfDeath)
            ) || person.state == State::ARMAGEDDON
            {
                continue;
            }
            any = true;
            sent += 1;
            let mut thing = thing.clone();
            people::enter(world, &mut thing, State::ARMAGEDDON);
            world.things.put_back(thing);
        }
        if !any {
            world.tribes[tribe.index()].all_in_arena = true;
        }
    }
    done
}

/// Going into state 39 (`0x4dfac0`): one not the shaman is put in its
/// place in the arena, on the ground, with a light there, and begins at
/// stage 1; the shaman at stage 3. Either is let go (flag `0x4000` of
/// `0x0c` cleared), gives up its route and turns to face the middle of
/// the arena, standing. (It is first brought out of a vehicle: not
/// ported.)
pub(crate) fn begin(world: &mut World, thing: &mut Thing) {
    let Some(id) = world.armageddon else {
        return;
    };
    let Some((at, armageddon)) = world.things.get(id).and_then(|it| match it.effect {
        Some(Effect::Armageddon(armageddon)) => Some((it.pos, armageddon)),
        _ => None,
    }) else {
        return;
    };
    let (Some(tribe), Some(person)) = (thing.tribe, thing.person) else {
        return;
    };
    if thing.class != ThingClass::Person(PersonKind::Shaman) {
        let spot = arena_spot(world, at, &armageddon, tribe, person.arena_place);
        thing.pos = spot;
        thing.height = world.land.height_at(spot);
        take_out_at(world, Some(tribe), spot, thing.height);
        set_stage(thing, 1);
    } else {
        set_stage(thing, 3);
    }
    let (dx, dz) = thing.pos.delta_to(at);
    let angle = crate::motion::bearing(dx, dz) & 0x7ff;
    if let Some(motion) = thing.motion.as_mut() {
        motion.held = false;
    }
    crate::routes::give_up(&mut world.routes, thing);
    if let Some(motion) = thing.motion.as_mut() {
        motion.aim = Aim::Facing(angle);
        motion.speed = 0;
        motion.re_aim = true;
    }
    show(thing, look::STAND);
}

fn set_stage(thing: &mut Thing, stage: u8) {
    if let Some(person) = thing.person.as_mut() {
        person.stage = stage;
        person.entered = true;
    }
}

/// What people in the arena are shown doing (rows of `0x5a6d50`, turned
/// into first frames by `0x5a6858`): followers, then the shaman.
pub(crate) mod look {
    pub const STAND: [u16; 2] = [0x30, 0x1a8];
    pub const WALK: [u16; 2] = [0x28, 0x268];
    pub const STAND_WITH_WOOD: [u16; 2] = [0x50, 0x1a8];
    pub const WALK_WITH_WOOD: [u16; 2] = [0x48, 0x268];
    pub const FALLEN: [u16; 2] = [0x128, 0x248];
}

/// Shows one standing or walking (`0x4d3ff0`), with wood if it has some,
/// or fallen if it has lost its footing.
pub(crate) fn show(thing: &mut Thing, how: [u16; 2]) {
    let shaman = usize::from(thing.class == ThingClass::Person(PersonKind::Shaman));
    let fallen = thing.motion.is_some_and(|motion| motion.lost_footing);
    if fallen && let Some(motion) = thing.motion.as_mut() {
        motion.faces_backwards = false;
    }
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    let how = if fallen {
        look::FALLEN
    } else if person.wood != 0 && how == look::STAND {
        look::STAND_WITH_WOOD
    } else if person.wood != 0 && how == look::WALK {
        look::WALK_WITH_WOOD
    } else {
        how
    };
    person.anim = how[shaman];
}

/// How far from the arena's middle one may be thrown, squared
/// (`0x478820`).
const THROWN_OUT_BEYOND: i64 = 0x144_0000;

/// Once the fight is on, anyone of a tribe's thrown out of the arena
/// loses all its life: the last thing of a person's turn.
pub(crate) fn thrown_out(world: &World, thing: &mut Thing) {
    if thing.tribe.is_none() {
        return;
    }
    let Some(arena) = world.armageddon.and_then(|id| world.things.get(id)) else {
        return;
    };
    let Some(Effect::Armageddon(record)) = arena.effect else {
        return;
    };
    if record.stage < 2 || record.starting != 0 {
        return;
    }
    let (dx, dz) = arena.pos.delta_to(thing.pos);
    let apart = (dx as i64).pow(2) + (dz as i64).pow(2);
    if apart > THROWN_OUT_BEYOND
        && let Some(person) = thing.person.as_mut()
    {
        person.life = 0;
    }
}

/// A turn in the arena (`0x4dfcc0`), by stage:
///
/// * 0: fidgeting for 8 to 23 turns, then again, or once the fight is
///   on, stage 1.
/// * 1: standing for 32 to 63 turns, then stage 0.
/// * 2: standing.
/// * 3: the shaman standing, facing the middle, for 24 to 55 turns, then
///   stage 5.
/// * 4: wandering about for 32 to 63 turns, to a place drawn every 24 to
///   39, then stage 3.
/// * 5: the shaman walking to a place drawn, and once within `0x238` of
///   it, stage 3.
pub(crate) fn person_turn(world: &mut World, thing: &mut Thing) {
    let Some(person) = thing.person else {
        return;
    };
    let fresh = person.entered;
    if let Some(person) = thing.person.as_mut() {
        person.entered = false;
    }
    let draw = |world: &mut World| world.random.next();
    match person.stage {
        0 => {
            if fresh {
                crate::fights::fidget(world, thing, 1);
                let countdown = (draw(world) & 0xf) as i16 + 8;
                set_countdown(thing, countdown);
            }
            if count_down(thing) {
                let started = arena(world).is_some_and(|(_, armageddon)| armageddon.starting != 0);
                set_stage(thing, if started { 1 } else { 0 });
            }
        }
        1 => {
            if fresh {
                let countdown = (draw(world) & 0x1f) as i16 + 0x20;
                stop(thing);
                set_countdown(thing, countdown);
                show(thing, look::STAND);
            }
            if count_down(thing) {
                set_stage(thing, 0);
            }
        }
        2 => {
            if fresh {
                stop(thing);
                show(thing, look::STAND);
            }
        }
        3 => {
            if fresh {
                let countdown = (draw(world) & 0x1f) as i16 + 0x18;
                stop(thing);
                set_countdown(thing, countdown);
                show(thing, look::STAND);
                if let Some((at, _)) = arena(world) {
                    let (dx, dz) = thing.pos.delta_to(at);
                    let angle = crate::motion::bearing(dx, dz) & 0x7ff;
                    crate::routes::give_up(&mut world.routes, thing);
                    if let Some(motion) = thing.motion.as_mut() {
                        motion.aim = Aim::Facing(angle);
                        motion.re_aim = true;
                    }
                }
            }
            if count_down(thing) {
                set_stage(thing, 5);
            }
        }
        4 => {
            if fresh {
                set_off(world, thing);
                show(thing, look::WALK);
                if let Some(person) = thing.person.as_mut() {
                    person.wander = 0;
                }
                let countdown = (draw(world) & 0x1f) as i16 + 0x20;
                set_countdown(thing, countdown);
            }
            if count_down(thing) {
                set_stage(thing, 3);
                return;
            }
            let wander = thing.person.map_or(0, |person| person.wander) - 1;
            if let Some(person) = thing.person.as_mut() {
                person.wander = wander;
            }
            if wander <= 0 {
                let again = (draw(world) & 0xf) as i8 + 0x18;
                if let Some(person) = thing.person.as_mut() {
                    person.wander = again;
                }
                wander_off(world, thing);
            }
        }
        5 => {
            if fresh {
                set_off(world, thing);
                show(thing, look::WALK);
                wander_off(world, thing);
            }
            let goal = thing.person.map_or(thing.pos, |person| person.goal);
            let along = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs();
            if along(goal.x, thing.pos.x) < THERE && along(goal.z, thing.pos.z) < THERE {
                set_stage(thing, 3);
            }
        }
        _ => {}
    }
}

/// How near the place it walks to the shaman is there.
const THERE: i32 = 0x238;

/// Stops one where it is (speed `0x5f`).
fn stop(thing: &mut Thing) {
    if let Some(motion) = thing.motion.as_mut() {
        motion.speed = 0;
    }
}

/// Armageddon's place and what it keeps.
fn arena(world: &World) -> Option<(WorldPos, Armageddon)> {
    let id = world.armageddon?;
    let thing = world.things.get(id)?;
    match thing.effect {
        Some(Effect::Armageddon(armageddon)) => Some((thing.pos, armageddon)),
        _ => None,
    }
}

fn set_countdown(thing: &mut Thing, countdown: i16) {
    if let Some(person) = thing.person.as_mut() {
        person.countdown = countdown;
    }
}

/// Counts down; whether it is done.
fn count_down(thing: &mut Thing) -> bool {
    let Some(person) = thing.person.as_mut() else {
        return false;
    };
    person.countdown -= 1;
    person.countdown <= 0
}

/// Sets off at a newly drawn speed for walking (`0x4d6660`).
fn set_off(world: &mut World, thing: &mut Thing) {
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    let bloodlust = thing.person.is_some_and(|person| person.bloodlust != 0);
    let speed = world
        .rules
        .roll_speed_for(kind, bloodlust, &mut world.random);
    if let Some(motion) = thing.motion.as_mut() {
        motion.speed = speed;
    }
}

/// Goes straight to a place drawn about where the shaman stands, turned
/// to face it there and then.
fn wander_off(world: &mut World, thing: &mut Thing) {
    let (Some((at, armageddon)), Some(tribe)) = (arena(world), thing.tribe) else {
        return;
    };
    let to = arena_spot(world, at, &armageddon, tribe, -1);
    crate::build::go_straight(world, thing, to);
    let (dx, dz) = thing.pos.delta_to(to);
    let angle = crate::motion::bearing(dx, dz) & 0x7ff;
    if let Some(motion) = thing.motion.as_mut() {
        if let Aim::Facing(_) = motion.aim {
            motion.aim = Aim::Facing(angle);
        }
        motion.heading = angle;
        thing.angle = if motion.faces_backwards {
            (angle + 0x400) & 0x7ff
        } else {
            angle
        };
    }
}
