//! Making a tribe's reincarnation site.
//!
//! A shaman starts a level with one order: to make the site where she
//! stands. She waits a little, has the land round her levelled, and then
//! calls up the stones that stand round the site, one every other turn.
//! Each call is a shot to where the stone is to stand, and the stone
//! comes out of the ground where it lands. See "The reincarnation site"
//! in `docs/original-engine.md`.

use pop_world::thing::effect;
use pop_world::{
    Aim, Brings, FULL_TURN, Land, MAP_SIZE, SITE_STONES, SceneryKind, Stone, Thing, ThingClass,
    ThingId, Tribe, World, WorldPos, person,
};

use crate::effects::{self, level_height};
use crate::people::go_to;
use crate::{motion, rings, shots};

/// How near the place, on both axes, she has to be to begin.
const AT_THE_PLACE: i32 = 0x78;
/// Turns she stands there before she starts on the land.
const GATHERING: i16 = 12;
/// The least turns she gives the levelling.
const LEVELLING: i16 = 10;
/// She takes the lie of the land from a square of this many cells a side,
/// which starts this many cells before hers.
const SURVEYED: i32 = 10;
const SURVEYED_FROM: i32 = -3;
/// How much higher than the land lies the site is to be.
const RAISED: i32 = 10;

/// Where the stones stand, in cells from the site's. They are raised
/// from the last to the first.
const STONE_CELLS: [(i32, i32); SITE_STONES] = [
    (0, 3),
    (2, 2),
    (3, 0),
    (2, -2),
    (0, -3),
    (-2, -2),
    (-3, 0),
    (-2, 2),
];

/// Turns a stone takes to come out of the ground, how deep it starts and
/// how much it rises a turn.
const RISING: i16 = 16;
const STONE_DEPTH: i16 = 0x100;
const STONE_RISE: i16 = 0x10;
/// How much less of it counts as buried each turn.
const UNBURIED: i16 = 0x20;
/// Sinking (stage 2), a stone goes down 8 a turn for 32 turns, showing 16
/// less of itself each turn until all of it is hidden, and is then gone.
const SINKING: i16 = 0x20;
const SINKS: i16 = 8;
const SINKS_FROM_SIGHT: i16 = 0x10;

/// The stages of the order.
mod stage {
    pub const GOING: u8 = 0;
    pub const GATHERING: u8 = 1;
    pub const LEVELLING: u8 = 2;
    pub const RAISING: u8 = 3;
}

/// How far apart two places are along an axis, the short way round the
/// map.
fn apart(a: u16, b: u16) -> i32 {
    let apart = (a as i16 as i32 - b as i16 as i32).abs();
    if apart >= 0x8000 {
        0xffff - apart
    } else {
        apart
    }
}

fn within(a: WorldPos, b: WorldPos, reach: i32) -> bool {
    apart(a.x, b.x) < reach && apart(a.z, b.z) < reach
}

/// How high the land lies round a place: the mean height of the cells of
/// a square about it, each cell counted by the corner it is numbered by.
fn lie_of_land(land: &Land, place: WorldPos) -> i32 {
    let (cx, cz) = place.cell();
    let (cx, cz) = (cx as i32 + SURVEYED_FROM, cz as i32 + SURVEYED_FROM);
    let heights: i32 = (0..SURVEYED)
        .flat_map(|dz| (0..SURVEYED).map(move |dx| (dx, dz)))
        .map(|(dx, dz)| land.height(cx + dx, cz + dz) as i32)
        .sum();
    heights / (SURVEYED * SURVEYED)
}

/// The height a site at a place is to be made from: how the land lies
/// round it, and some more (`0x44eb40` and 10, kept at `0xa0b`).
pub(crate) fn raised_lie_of_land(land: &Land, place: WorldPos) -> i16 {
    (lie_of_land(land, place) + RAISED) as i16
}

/// Where a stone of a site stands.
fn stone_place(site: WorldPos, index: usize) -> WorldPos {
    let (cx, cz) = site.cell();
    let (dx, dz) = STONE_CELLS[index];
    WorldPos::cell_center(
        (cx as i32 + dx).rem_euclid(MAP_SIZE as i32) as usize,
        (cz as i32 + dz).rem_euclid(MAP_SIZE as i32) as usize,
    )
}

/// Has all the stones of a tribe's site stand about it at once, with no
/// shaman to call them up.
pub(crate) fn stand_stones(world: &mut World, tribe: Tribe) {
    let site = world.tribes[tribe.index()].site;
    for index in 0..SITE_STONES {
        let stone = stand_stone(world, tribe, stone_place(site, index));
        if let Some(stone) = stone.and_then(|id| world.things.get_mut(id))
            && let Some(record) = stone.stone.as_mut()
        {
            record.rising = false;
            record.entered = false;
            record.countdown = 0;
            record.buried = 0;
        }
        world.tribes[tribe.index()].stones[index] = stone;
    }
}

/// How far round a site, in rings of cells, the cells about it lie,
/// with those next to them.
const ABOUT_A_SITE: usize = 3;

/// Marks the cells about a reincarnation site as a tribe's, or as nobody's
/// (`0x44ff80`): those of the rings round the site's cell and the cells
/// next to them, but not those a building has taken.
pub fn mark(land: &mut Land, site: WorldPos, tribe: Option<Tribe>) {
    let (cx, cz) = site.cell();
    for (dx, dz) in rings::cells(0, ABOUT_A_SITE) {
        for (nx, nz) in (-1..=1).flat_map(|nz| (-1..=1).map(move |nx| (nx, nz))) {
            let (x, z) = (cx as i32 + dx + nx, cz as i32 + dz + nz);
            if land.taken_by(x, z).is_none() {
                land.mark_site(x, z, tribe);
            }
        }
    }
}

/// Marks the cells about every tribe's site that has been made, as they
/// would be: for a world put together from parts, where the land does not
/// know. A tribe that is to have no site of its own has none marked.
pub fn mark_all(world: &mut World) {
    for tribe in Tribe::ALL {
        let state = &world.tribes[tribe.index()];
        if state.site_made && !state.no_site {
            let site = state.site;
            mark(&mut world.land, site, Some(tribe));
        }
    }
}

/// A turn of a shaman's order to make her tribe's reincarnation site at a
/// place. Says whether that is done.
pub(crate) fn make(world: &mut World, thing: &mut Thing, place: WorldPos) -> bool {
    let (ThingClass::Person(kind), Some(tribe)) = (thing.class, thing.tribe) else {
        return true;
    };
    let (Some(person), Some(motion)) = (thing.person.as_mut(), thing.motion.as_mut()) else {
        return true;
    };
    let reach = person::reach(kind);
    match person.stage {
        stage::GOING => {
            if person.entered {
                person.entered = false;
                motion.held = false;
                motion.speed =
                    world
                        .rules
                        .roll_speed_for(kind, person.bloodlust != 0, &mut world.random);
                go_to(world, thing, place);
            }
            if !within(thing.pos, place, AT_THE_PLACE) {
                return false;
            }
            // A tribe that is not to have a site of its own has it made
            // there and then.
            let state = &mut world.tribes[tribe.index()];
            if state.no_site {
                state.site_made = true;
                if let Some(motion) = thing.motion.as_mut() {
                    motion.held = false;
                }
                return true;
            }
            if let Some(person) = thing.person.as_mut() {
                person.stage = stage::GATHERING;
                person.entered = true;
            }
            false
        }
        stage::GATHERING => {
            if person.entered {
                person.entered = false;
                motion.velocity = [0; 3];
                motion.speed = 0;
                person.countdown = GATHERING;
            }
            if person.countdown != 0 {
                person.countdown -= 1;
            }
            // (The original waits on here while she is in water.)
            if person.countdown == 0 {
                person.stage = stage::LEVELLING;
                person.entered = true;
            }
            false
        }
        stage::LEVELLING => {
            let there = within(thing.pos, place, reach);
            if person.entered {
                person.entered = false;
                person.countdown = LEVELLING;
                motion.held = true;
                let height = lie_of_land(&world.land, place) + RAISED;
                world.tribes[tribe.index()].lie_of_land = height as i16;
                if there {
                    let levelling =
                        effects::start_levelling(world, tribe, place, level_height(height));
                    // It turns wild men to the tribe.
                    if let Some(pop_world::Effect::Levelling { converts, .. }) = levelling
                        .and_then(|levelling| world.things.get_mut(levelling))
                        .and_then(|levelling| levelling.effect.as_mut())
                    {
                        *converts = true;
                    }
                    if let (Some(levelling), Some(person)) = (levelling, thing.person.as_mut()) {
                        person.work = Some(levelling);
                    }
                }
            }
            let ground = world.land.height_at(thing.pos);
            let Some(person) = thing.person.as_mut() else {
                return true;
            };
            if !there {
                person.stage = stage::GOING;
                person.entered = true;
                return false;
            }
            thing.height = ground;
            if person.countdown != 0 {
                person.countdown -= 1;
            }
            // She goes on once the levelling is over.
            let levelling = person
                .work
                .and_then(|levelling| world.things.get(levelling));
            if person.countdown <= 0 && levelling.is_none() {
                person.stage = stage::RAISING;
                person.entered = true;
            }
            false
        }
        stage::RAISING => {
            if person.entered {
                person.entered = false;
                // The cells about the old site are no longer the tribe's,
                // and those about the new one are.
                let old = world.tribes[tribe.index()].site;
                mark(&mut world.land, old, None);
                mark(&mut world.land, place, Some(tribe));
                let state = &mut world.tribes[tribe.index()];
                state.site = place;
                state.site_height = level_height(state.lie_of_land as i32);
                person.countdown = SITE_STONES as i16;
            }
            let state = &mut world.tribes[tribe.index()];
            if thing.age & 1 != 0 {
                return false;
            }
            if person.countdown == 0 {
                motion.held = false;
                state.site_made = true;
                return true;
            }
            // She turns at once to where the next stone is to stand and
            // calls it up.
            let index = (person.countdown - 1) as usize;
            person.countdown -= 1;
            let to = stone_place(state.site, index);
            let (dx, dz) = thing.pos.delta_to(to);
            let angle = motion::bearing(dx, dz);
            if let Aim::Facing(_) = motion.aim {
                motion.aim = Aim::Facing(angle);
            }
            motion.heading = angle;
            thing.angle = if motion.faces_backwards {
                (angle + FULL_TURN / 2) & (FULL_TURN - 1)
            } else {
                angle
            };
            let stone = Brings::Stone {
                index: index as u8,
                at: to,
            };
            shots::call(world, tribe, thing.pos, thing.height, to, stone);
            false
        }
        _ => false,
    }
}

/// Raises one of the stones of a tribe's site at a place: what the shot
/// a shaman calls it up with does where it lands.
pub fn raise_stone(world: &mut World, tribe: Tribe, index: usize, at: WorldPos, landed: WorldPos) {
    // What does it is an effect of its own. It is gone again at once, but
    // it takes a slot while it is at it.
    let class = ThingClass::Marker(7, effect::RAISING);
    let Some(raising) = world.things.make(class, Some(tribe), landed) else {
        return;
    };
    let raising = raising.id;
    // A stone already standing there goes in a burst.
    let standing = world.tribes[tribe.index()]
        .stones
        .get(index)
        .copied()
        .flatten();
    if let Some(old) = standing.and_then(|old| world.things.get(old)) {
        let (id, tribe, at, height) = (old.id, old.tribe, old.pos, old.height);
        world.tribes[tribe.map_or(0, Tribe::index)].stones[index] = None;
        effects::burst(world, tribe, at, height);
        world.things.remove(id);
    }
    // And the new one comes up in another.
    if let Some(stone) = stand_stone(world, tribe, at)
        && let Some(stone) = world.things.get(stone)
    {
        let (id, at, height) = (stone.id, stone.pos, stone.height);
        if let Some(place) = world.tribes[tribe.index()].stones.get_mut(index) {
            *place = Some(id);
        }
        effects::burst(world, Some(tribe), at, height);
    }
    world.things.remove(raising);
}

/// Makes a stone of a tribe's site in the cell of a place, still in the
/// ground, turned away from the site. It takes its first turn of rising
/// there and then.
fn stand_stone(world: &mut World, tribe: Tribe, at: WorldPos) -> Option<ThingId> {
    let (cx, cz) = at.cell();
    let at = WorldPos::cell_center(cx, cz);
    let (dx, dz) = world.tribes[tribe.index()].site.delta_to(at);
    let class = ThingClass::Scenery(SceneryKind::ReincarnationPillar);
    let stone = world.things.make(class, Some(tribe), at)?;
    stone.angle = motion::bearing(dx, dz);
    stone.stone = Some(Stone {
        fills: false,
        rising: true,
        entered: true,
        countdown: 0,
        buried: 0,
        shaken: false,
        sinking: false,
    });
    // (The original also closes the cell to walkers here.)
    let id = stone.id;
    stone_turn(world, id);
    Some(id)
}

/// The sounds of a stone as it begins to rise, every other one, and to
/// sink.
const STONE_RISES: u16 = 0x9f;
const STONE_SINKS: u16 = 0xc5;

/// Takes a stone through one turn (`0x4a7eb0`). Rising, it comes a bit
/// further out of the ground. Standing, it does nothing but keep to the
/// ground when that changes. Sinking, as Armageddon has it, it goes a bit
/// further down, throwing up dust that lasts twice as long as it begins,
/// and is gone at the end.
pub fn stone_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(mut stone) = thing.stone else {
        return;
    };
    let (at, tribe, mut height) = (thing.pos, thing.tribe, thing.height);
    let ground = world.land.height_at(at);
    if stone.sinking {
        if stone.entered {
            crate::sounds::at(world, at, STONE_SINKS);
            stone.entered = false;
            stone.countdown = SINKING;
            height = ground;
            effects::dust_lasting(world, tribe, at, 2);
        }
        if stone.buried <= 0xff {
            stone.buried += SINKS_FROM_SIGHT;
        }
        height -= SINKS;
        stone.countdown -= 1;
        if stone.countdown == 0 {
            world.things.remove(id);
            return;
        }
    } else if !stone.rising {
        if stone.shaken {
            height = ground;
            stone.shaken = false;
        }
    } else {
        if stone.entered {
            world.stones_risen = world.stones_risen.wrapping_add(1);
            if world.stones_risen & 1 == 1 {
                crate::sounds::at(world, at, STONE_RISES);
            }
            stone.entered = false;
            stone.countdown = RISING;
            stone.buried = STONE_DEPTH;
            height = ground - STONE_DEPTH;
            effects::dust(world, tribe, at);
        }
        if stone.buried != 0 {
            stone.buried -= UNBURIED;
        }
        height += STONE_RISE;
        stone.countdown -= 1;
        if stone.countdown == 0 {
            // Next turn it settles on the ground as it then is.
            stone.rising = false;
            stone.shaken = true;
            stone.entered = true;
        }
    }
    if let Some(thing) = world.things.get_mut(id) {
        thing.height = height;
        thing.stone = Some(stone);
    }
}
