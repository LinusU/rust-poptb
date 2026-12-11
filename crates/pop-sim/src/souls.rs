//! What rises from one who has died (type 10, model 12; set up at
//! `0x502910`, turn at `0x5029d0`): a wild man's, as one dies for every
//! brave a hut makes, and the soul of one of a tribe's people who fell.
//! See "Making braves" under "Building" in `docs/original-engine.md`.

use pop_world::thing::unseen;
use pop_world::{Effect, PersonKind, Soul, Thing, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::{census, effects, people, spells};

/// The stages of a soul (`0x2d`).
mod stage {
    /// Falling, as one of a tribe's people who fell on land does.
    pub const FALLING: u8 = 0;
    /// Lying where it fell.
    pub const LYING: u8 = 1;
    /// Fading away.
    pub const FADING: u8 = 2;
    /// Rising from where the person fell.
    pub const RISING: u8 = 3;
    /// Waiting where it rose to.
    pub const WAITING: u8 = 4;
    /// Done waiting: made again, or gone.
    pub const DONE: u8 = 5;
}

/// How many turns a soul falls for, lies for, and fades for.
const FALLING_FOR: i16 = 4;
const LYING_FOR: i16 = 0x80;
const FADING_FOR: i16 = 3;
/// How many turns a soul rises for, and how far in a turn.
const RISING_FOR: i16 = 0x20;
const RISE: i16 = 40;
/// How far a wild man's soul turns as it rises.
const SPIN: i32 = 0x5b;
/// How many turns it waits before it may be made again.
const WAITING_FOR: i16 = 300;
/// How many turns before a shaman comes back the land of her tribe's
/// site is levelled.
const LEVELLED_BEFORE: i16 = 5;

/// A person's soul rises where it fell: a wild man's, or that of one who
/// drowned (`0x4eeff0`), there and then; one of a tribe's people who fell
/// on land first falls, lies there and fades. It has taken its first
/// turn by the end of the turn it rose in. What one carried falls from
/// it as it rises ([`drop_wood`]).
pub fn rise(world: &mut World, person: &Thing) {
    let ThingClass::Person(kind) = person.class else {
        return;
    };
    let class = ThingClass::Marker(10, unseen::SOUL);
    let Some(soul) = world.things.make(class, person.tribe, person.pos) else {
        return;
    };
    // One still off its feet has not drowned, whatever is under it.
    let drowned = !person.motion.is_some_and(|motion| motion.lost_footing)
        && person.height <= world.land.height_at(person.pos)
        && !world.land.is_ground(person.pos);
    soul.angle = person.angle;
    soul.height = person.height;
    soul.soul = Some(Soul {
        stage: if kind == PersonKind::Wild || drowned {
            stage::RISING
        } else {
            stage::FALLING
        },
        begun: true,
        countdown: 0,
        of: kind,
        wood: person.person.map_or(0, |person| person.wood as u8),
    });
    let id = soul.id;
    turn(world, id);
}

/// Puts a soul into stage 2, to fade, whatever stage it had reached.
pub(crate) fn fade(soul: &mut Soul) {
    soul.stage = stage::FADING;
    soul.begun = true;
}

/// A soul's turn.
pub fn turn(world: &mut World, id: ThingId) {
    let room = census::room_to_come_back(world);
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(mut soul) = thing.soul else {
        return;
    };
    let was = soul.stage;
    let pos = thing.pos;
    let mut levels = false;
    let mut splashes = false;
    let mut drops = 0;
    match soul.stage {
        stage::FALLING | stage::LYING | stage::FADING => {
            if soul.stage == stage::LYING {
                thing.height = world.land.height_at(pos);
            }
            if soul.begun {
                soul.begun = false;
                soul.countdown = match soul.stage {
                    stage::FALLING => FALLING_FOR,
                    stage::LYING => LYING_FOR,
                    _ => FADING_FOR,
                };
            }
            soul.countdown -= 1;
            if soul.countdown <= 0 {
                soul.stage += 1;
                soul.begun = true;
            }
            // Fading over the sea, it splashes every turn.
            splashes = was == stage::FADING && !world.land.is_set_up_ground(pos);
        }
        stage::RISING => {
            if soul.begun {
                soul.begun = false;
                soul.countdown = RISING_FOR;
            }
            thing.height += RISE;
            // Well clear of the ground, what it carried falls.
            if soul.wood != 0 && world.land.height_at(pos) + DROPS_ABOVE <= thing.height {
                drops = std::mem::take(&mut soul.wood);
            }
            soul.countdown -= 1;
            if soul.countdown <= 0 {
                soul.stage = stage::WAITING;
                soul.begun = true;
            }
            if soul.of == PersonKind::Wild {
                thing.angle = (thing.angle + SPIN) & 0x7ff;
            }
        }
        stage::WAITING => {
            if soul.begun {
                soul.begun = false;
                soul.countdown = WAITING_FOR;
            }
            levels = soul.countdown == LEVELLED_BEFORE && soul.of == PersonKind::Shaman;
            soul.countdown -= 1;
            if soul.countdown < 1 {
                soul.stage = stage::DONE;
                soul.begun = true;
            }
        }
        _ => {}
    }
    let done = was == stage::DONE;
    thing.soul = Some(soul);
    let (tribe, height) = (thing.tribe, thing.height);
    if splashes {
        effects::splash(world, tribe, (pos, world.land.height_at(pos)));
    }
    if drops != 0 {
        drop_wood(world, pos, height, drops);
    }
    if levels && let Some(tribe) = tribe {
        level_for(world, tribe);
    }
    if !done {
        return;
    }
    if soul.of == PersonKind::Shaman {
        if let Some(tribe) = tribe {
            come_back(world, id, tribe);
        }
    } else if room {
        let place = place_to_come_back(world, pos);
        if people::make_for(world, PersonKind::Wild, None, place, 0).is_some() {
            effects::burst(world, Some(Tribe::Blue), place, 0);
        }
        world.things.remove(id);
    } else {
        world.things.remove(id);
    }
}

/// How far above the ground a rising soul lets fall the wood it carried.
const DROPS_ABOVE: i16 = 0x200;

/// The wood a soul carried falls as piles of a log each, every one
/// placed as a pile is but at the soul's height, shaken so that it comes
/// down, and heard (`0x5029d0`).
fn drop_wood(world: &mut World, at: WorldPos, height: i16, wood: u8) {
    let mut wood = wood as i32;
    while wood > 0 {
        let Some(pile) = crate::wood::pile(world, at) else {
            break;
        };
        wood -= 100;
        if let Some(pile) = world.things.get_mut(pile) {
            pile.height = height;
            if let Some(timber) = pile.timber.as_mut() {
                timber.shaken = true;
            }
        }
        crate::sounds::at(world, at, crate::wood::LAID_DOWN);
    }
}

/// How a place for a wild man to come back to is looked for, in half
/// cells: four ways to step, and how many steps each way.
const STEPS: [(u8, u8); 4] = [(0, 2), (2, 2), (2, 0), (2, 0xfe)];
const STEPS_EACH_WAY: usize = 0x80;

/// Where a wild man comes back (`0x5022d0`): from a cell drawn (the low
/// bytes of a draw), it steps one of four ways, starting at one drawn,
/// cell by cell round the world, for the first cell it may rest in
/// (`0x518200`), and failing that tries the next way from the same cell;
/// in the middle of that cell. With none, it is where the soul is.
fn place_to_come_back(world: &mut World, soul: WorldPos) -> WorldPos {
    let start = world.random.next();
    let mut way = (world.random.next() & 3) as usize;
    for _ in 0..STEPS.len() {
        let (dx, dz) = STEPS[way % STEPS.len()];
        let (mut x, mut z) = (start as u8, (start >> 8) as u8);
        for _ in 0..STEPS_EACH_WAY {
            let place = WorldPos::new(((x & 0xfe) as u16 + 1) << 8, ((z & 0xfe) as u16 + 1) << 8);
            if crate::followers::free_to_rest(world, place) {
                return place;
            }
            x = x.wrapping_add(dx);
            z = z.wrapping_add(dz);
        }
        way += 1;
    }
    soul
}

/// Five turns before a shaman comes back, the land of her tribe's site
/// is levelled, if it has no shaman and has people: and the levelling
/// stings and hurts other tribes' people in its reach.
fn level_for(world: &mut World, tribe: Tribe) {
    if spells::shaman(world, tribe).is_some() || census::everyone(world, tribe) == 0 {
        return;
    }
    let state = &world.tribes[tribe.index()];
    let (site, height) = (state.site, state.site_height);
    let Some(levelling) = effects::start_levelling(world, tribe, site, height) else {
        return;
    };
    if let Some(Effect::Levelling { hurts, .. }) = world
        .things
        .get_mut(levelling)
        .and_then(|thing| thing.effect.as_mut())
    {
        *hurts = true;
    }
}

/// The sound of a shaman coming back, for her own player.
const SHAMAN_BACK: u16 = 0x6b;

/// A shaman comes back at her tribe's site (`0x4da0f0`), facing north,
/// with a burst, and her soul goes, she her tribe's shaman again: unless
/// her tribe has a shaman, when it waits on.
fn come_back(world: &mut World, id: ThingId, tribe: Tribe) {
    if spells::shaman(world, tribe).is_some() {
        return;
    }
    let state = &world.tribes[tribe.index()];
    let (site, height) = (state.site, state.site_height);
    let Some(shaman) = people::make(world, PersonKind::Shaman, tribe, site, 0) else {
        return;
    };
    world.tribes[tribe.index()].shaman = Some(shaman);
    // Her own player hears her come back (`0x502e4c`).
    crate::sounds::to_its_player_everywhere(world, tribe, SHAMAN_BACK);
    effects::burst(world, Some(tribe), site, height);
    world.things.remove(id);
}
