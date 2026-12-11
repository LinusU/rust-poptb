//! Angel of death (effect model 19, state 20; set up at `0x5121c0`, turn
//! at `0x512240`): a beacon comes down where it is cast, and once that
//! has gone the angel (a person of model 8) is made there. The angel
//! (state 28, turn at `0x4db980`) rises, flies off to show itself to the
//! player at this machine, and then hunts the other tribes' people.
//!
//! Its rising, its flight to show itself, its hunt and its attack are
//! ported; see "Angel of death" in `docs/original-engine.md` for what
//! is not.

use pop_world::land::{Pass, Quarter, Slope};
use pop_world::person::Wings;
use pop_world::thing::{ANGEL_FIGURE, effect, scenery};
use pop_world::{
    Aim, BuildingKind, Drift, Effect, Figure, Motion, Person, PersonKind, SceneryKind, State,
    Thing, ThingClass, ThingId, Tribe, World, WorldPos,
};

use crate::motion::{bearing, cosine, sine};

/// How high the angel rises on its first turn, and how far about it the
/// two pieces of debris it throws up then may land, how far below the
/// ground they start, and how long they last.
const RISES: i16 = 100;
const DEBRIS_REACH: u32 = 0x280;
const DEBRIS_BELOW: i16 = 0x28;
const DEBRIS_LIFE: i16 = 0x12;
/// How fast debris rises (set up at `0x50bf60`).
const DEBRIS_SPEED: i32 = 0x14;

/// The models that show the angel: flying, and swooping.
const FLYING: i16 = 0x45;
const SWOOPING: i16 = 0x3e;
/// How many turns the swooping model takes to come and go.
const SWOOP_TURNS: i8 = 5;

/// The flight to show itself: how far from where the player looks from
/// (and to the side) it makes for, how many turns it may take, and how
/// near it has to come; how fast it flies there and how high, and how
/// fast it climbs.
const SHOW_FAR: i32 = 0x1a00;
const SHOW_TURNS: i8 = 0x78;
const SHOW_REACH: u32 = 0x3000;
const SHOW_NEAR: i32 = 0x237;
const SHOW_SPEED: i32 = 0x38;
const SHOW_SPEED_TO: i16 = 0xa0;
const SHOW_HEIGHT: i16 = 0xb00;
const SHOW_CLIMB: i16 = 0x1c;
/// Hovering there: for how many turns, when it breathes fire, and how
/// near the height it makes for it has to be to fly on.
const HOVER_TURNS: i16 = 0x20;
const HOVER_CLIMB: i16 = 0x18;
const BREATHES_FROM: i16 = 10;
const BREATHES_TO: i16 = 0x12;
const BREATHES_FOR: i16 = 4;
const HOVER_NEAR: i32 = 0x20;
/// Flying off: for how many turns, how fast and how high.
const OFF_TURNS: i8 = 0x20;
const OFF_SPEED: i32 = 0x20;
const OFF_HEIGHT: i16 = 0x300;
const OFF_CLIMB: i16 = 0x24;

/// How fast it flies when hovering about (`0x30` with a vehicle of flag
/// 1 in the cell, which is not ported).
const HOVER_SPEED: i16 = 8;
/// How much it flies faster or slower each turn, in 32nds, and the least
/// it speeds up from.
const SLOWS: i32 = 30;
const SPEEDS: i32 = 38;
const LEAST_SPEED: i32 = 4;
/// How fast it turns, and when swooping.
const TURNS: i32 = 0x38;
const SWOOP_TURNS_BY: i32 = 0x70;
/// The most it moves each turn along the ground and up or down (row 19
/// of the table at `0x5a7b98`).
const MOST_ALONG: i32 = 192;
const MOST_UP: i32 = 256;
/// Thrown or off its feet, the most it moves each turn along the ground
/// and up or down, and how much faster it falls each turn thrown (the
/// same row); and how much slower it drifts off its feet each turn.
const THROWN_ALONG: i32 = 80;
const THROWN_UP: i32 = 16;
const FALLS: i32 = 32;
const DRIFT_SLOWS: i32 = 8;
/// How far it keeps above the ground, or what stands on it, and how fast
/// it climbs to keep there.
const CLEARS: i16 = 100;
const CLEARS_BY: i16 = 0x40;

/// How far the figure tilts forward at most, and how fast; how far it
/// rolls at most, and how fast.
const MOST_TILT: i32 = 0x1c7;
const TILTS: i16 = 0x2d;
const HOVER_TILT: i16 = 0x700;
const HOVER_TILTS: i16 = 0x22;
const MOST_ROLL: i32 = 0x155;
const ROLLS: i16 = 0x38;
const TURNING_ROLL: i32 = 0xaa;

/// The steps of the flight to show itself (stage 9).
mod step {
    pub const OUT: u8 = 0;
    pub const HOVER: u8 = 1;
    pub const OFF: u8 = 2;
    pub const DONE: u8 = 3;
}

/// How it flies (`0x67`).
mod mode {
    pub const ON: u8 = 0;
    pub const HOVER: u8 = 1;
    pub const TO_WAYPOINT: u8 = 2;
    pub const SWOOP: u8 = 3;
    pub const TURNING: u8 = 4;
    pub const STAYS: u8 = 5;
    pub const HEADING: u8 = 6;
    pub const STILL: u8 = 7;
    pub const SPINNING: u8 = 8;
}

/// Makes an Angel of death where it comes down, in the middle of the
/// cell, on the ground there, heard as it is (`0x5121c0`, sound `0xac`).
pub fn make(world: &mut World, tribe: Tribe, at: WorldPos, height: i16) {
    let ground = world.land.height_at(at);
    let Some(thing) = world
        .things
        .make(ThingClass::Marker(7, effect::ANGEL), Some(tribe), at)
    else {
        return;
    };
    thing.height = height.max(ground);
    thing.effect = Some(Effect::Angel {
        turns: 0,
        beacon: None,
    });
    crate::sounds::at(world, at, CAST_SOUND);
}

/// What the effect hatching one has it do (`0xa8`): stir, and go.
pub(crate) const STIRRED: u8 = 4;
pub(crate) const LET_GO: u8 = 2;

/// Makes an angel to hatch out of a stone head (`0x479890`): at stage
/// 10, at a height, turned a way.
pub(crate) fn hatch(
    world: &mut World,
    tribe: Tribe,
    at: WorldPos,
    height: i16,
    way: i32,
) -> Option<ThingId> {
    let id = crate::people::make(world, PersonKind::AngelOfDeath, tribe, at, 0)?;
    let thing = world.things.get_mut(id)?;
    thing.height = height;
    let motion = thing.motion.as_mut()?;
    if let Aim::Facing(_) = motion.aim {
        motion.aim = Aim::Facing(way);
    }
    motion.heading = way;
    thing.angle = if motion.faces_backwards {
        (way + 0x400) & 0x7ff
    } else {
        way
    };
    let person = thing.person.as_mut()?;
    person.stage = 10;
    person.entered = true;
    Some(id)
}

/// The effect hatching an angel has it go on.
pub(crate) fn stir(world: &mut World, angel: ThingId, activity: u8) {
    if let Some(wings) = world
        .things
        .get_mut(angel)
        .and_then(|thing| thing.person.as_mut())
        .and_then(|person| person.wings.as_mut())
    {
        wings.step = activity;
    }
}

/// What a hatching angel does at stage 11 (`0xa8`): it waits (5), until
/// stirred (4) it sets itself to climb (3), climbs, and let go (2) it
/// hovers (1) a while, and goes on to stage 12.
mod hatching {
    pub const HOVERS: u8 = 1;
    pub const LET_GO: u8 = 2;
    pub const CLIMBS: u8 = 3;
    pub const STIRRED: u8 = 4;
    pub const WAITS: u8 = 5;
}

/// How high it hovers once hatched, how long, and how it climbs.
const HATCHED_ABOVE: i16 = 600;
const HATCHED_TURNS: i16 = 0x12;
const HATCHED_CLIMB: i16 = 4;
const LEAPS: i16 = 0x40;
const FIRST_CLIMB: i16 = 0x20;

/// Stage 11 (`0x4db980`, case 10).
fn hatched(world: &mut World, thing: &mut Thing, figure: ThingId) {
    let ground = world.land.height_at(thing.pos);
    let (Some(person), Some(motion)) = (thing.person.as_mut(), thing.motion.as_mut()) else {
        return;
    };
    let Some(wings) = person.wings.as_mut() else {
        return;
    };
    if person.entered {
        person.entered = false;
        motion.airborne = false;
        wings.step = hatching::WAITS;
        wings.mode = mode::STILL;
        thing.height = ground + HATCHED_ABOVE;
        wings.height_to = thing.height;
        wings.speed_to = 0;
        if let Some(look) = world
            .things
            .get_mut(figure)
            .and_then(|figure| figure.figure.as_mut())
        {
            look.model = FLYING;
            look.wanted = FLYING;
        }
    }
    match wings.step {
        hatching::HOVERS => {
            if person.fresh {
                person.fresh = false;
                wings.hover = 0;
                wings.mode = mode::HOVER;
                person.countdown = HATCHED_TURNS;
                wings.climb = HATCHED_CLIMB;
                wings.above = HATCHED_ABOVE;
            }
            person.countdown -= 1;
            if person.countdown <= 0 {
                person.stage = 12;
                person.entered = true;
            }
        }
        hatching::LET_GO => {
            person.fresh = true;
            wings.step = hatching::HOVERS;
        }
        hatching::CLIMBS => {
            wings.climb = ((wings.climb as u16 >> 2) as i16).max(HATCHED_CLIMB);
            thing.height += wings.climb;
        }
        hatching::STIRRED => {
            wings.step = hatching::CLIMBS;
            thing.height += LEAPS;
            wings.climb = FIRST_CLIMB;
        }
        _ => {}
    }
}

/// The angel of this tribe's with a part (`0x7c`), the first there is.
fn part_of(world: &World, tribe: Option<Tribe>, part: u8) -> Option<ThingId> {
    world.things.turn_order().into_iter().find(|&id| {
        world.things.get(id).is_some_and(|other| {
            other.class == ThingClass::Person(PersonKind::AngelOfDeath)
                && other.tribe == tribe
                && other.person.is_some_and(|person| person.until_water == part)
        })
    })
}

/// Another angel out of one (`0x4dd700`): made where it is, as it is
/// but for its age, with a part of its own, at stage 13, and taking its
/// first turn at once. The first's figure is then as the new one's.
fn split(world: &mut World, from: &mut Thing, part: u8) {
    let Some(tribe) = from.tribe else {
        return;
    };
    let Some(id) = crate::people::make(world, PersonKind::AngelOfDeath, tribe, from.pos, 0) else {
        return;
    };
    let Some(age) = world.things.get(id).map(|thing| thing.age) else {
        return;
    };
    let mut other = Thing {
        id,
        age,
        ..from.clone()
    };
    if let Some(person) = other.person.as_mut() {
        person.stage = 13;
        person.entered = true;
        person.work = None;
        person.until_water = part;
    }
    world.things.put_back(other.clone());
    let gone = turn(world, &mut other);
    let shown = other.person.and_then(|person| person.work);
    if !gone {
        world.things.put_back(other);
    }
    let Some(shown) = shown.and_then(|shown| world.things.get(shown).cloned()) else {
        return;
    };
    let Some(figure) = from.person.and_then(|person| person.work) else {
        return;
    };
    if let Some(figure) = world.things.get_mut(figure) {
        figure.figure = shown.figure;
        figure.angle = shown.angle;
        figure.height = shown.height;
    }
    world.things.move_to(figure, shown.pos);
}

/// How long a hatched angel takes over each part of letting the others
/// out (stage 12), and how far from one it moves another.
const PAUSE: i16 = 0x10;
const SPLIT_PAUSE: i16 = 8;
const APART: i32 = 0x74;
const FIRST_PAUSE: i16 = 10;
/// The parts of the angels let out of one: those it lets out, and those
/// they do.
const PARTS: std::ops::RangeInclusive<u8> = 2..=5;

/// Stage 12 (`0x4db980`, case 11): the hatched angel, part 1, lets out
/// two others (parts 2 and 3) and moves them to its sides, and they one
/// each (4 and 5). It then sends all four their ways (stage 17) and
/// goes to hunt (stage 4).
fn let_out(world: &mut World, thing: &mut Thing) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    let Some(wings) = person.wings.as_mut() else {
        return;
    };
    if person.entered {
        person.entered = false;
        person.until_water = 1;
        person.fresh = true;
        person.countdown = FIRST_PAUSE;
        wings.hover = 0;
        wings.mode = mode::HOVER;
        wings.step = 0;
        wings.climb = HATCHED_CLIMB;
        wings.above = HATCHED_ABOVE;
    }
    let step = wings.step;
    let fresh = person.fresh;
    person.fresh = false;
    if fresh {
        person.countdown = match step {
            0 | 3 | 6 => PAUSE,
            _ => SPLIT_PAUSE,
        };
    }
    // Those let out copy the pause before it is counted down.
    let left = person.countdown - 1;
    let tribe = thing.tribe;
    match step {
        1 if fresh => {
            split(world, thing, 2);
            split(world, thing, 3);
        }
        2 | 5 => {
            let first = if step == 2 { 2 } else { 4 };
            for (side, part) in [(-0x400, first), (0, first + 1)] {
                if let Some(id) = part_of(world, tribe, part)
                    && let Some(other) = world.things.get(id)
                {
                    let way = other.angle + side + 0x200;
                    let at = along(other.pos, way & 0x7ff, APART);
                    world.things.move_to(id, at);
                }
            }
        }
        4 if fresh => {
            for (from, part) in [(2, 4), (3, 5)] {
                if let Some(id) = part_of(world, tribe, from)
                    && let Some(mut other) = world.things.get(id).cloned()
                {
                    split(world, &mut other, part);
                    world.things.put_back(other);
                }
            }
        }
        6 if left == 8 => {
            for part in PARTS {
                if let Some(person) = part_of(world, tribe, part)
                    .and_then(|id| world.things.get_mut(id))
                    .and_then(|other| other.person.as_mut())
                {
                    person.stage = 17;
                    person.entered = true;
                }
            }
        }
        _ => {}
    }
    if let Some(person) = thing.person.as_mut() {
        person.countdown = left;
    }
    if left > 0 || (step == 6 && left == 8) {
        return;
    }
    let way = thing.angle + 0x200;
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    let Some(wings) = person.wings.as_mut() else {
        return;
    };
    if step == 6 {
        person.stage = 4;
        person.entered = true;
        face(world, thing, way);
    } else {
        person.fresh = true;
        wings.step = match step {
            0 => 1,
            1 => 2,
            2 => 3,
            3 => 4,
            4 => 5,
            _ => 6,
        };
    }
}

/// Stage 17, an angel let out of another (`0x4db980`, case 16): it
/// waits `0x10` turns for each part it is, and flies off a way drawn, to
/// hunt (stage 4).
fn fly_off(world: &mut World, thing: &mut Thing) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    if person.entered {
        person.entered = false;
        person.countdown = i16::from(person.until_water) << 4;
    }
    person.countdown -= 1;
    if person.countdown > 0 {
        return;
    }
    person.stage = 4;
    person.entered = true;
    let way = (world.random.next() & 0x7ff) as i32;
    face(world, thing, way);
}

/// Its route given up, it turns to a way (`0x4ea460`, flags `0x1080`).
fn face(world: &mut World, thing: &mut Thing, way: i32) {
    crate::routes::give_up(&mut world.routes, thing);
    if let Some(motion) = thing.motion.as_mut() {
        motion.aim = Aim::Facing(way & 0x7ff);
        motion.re_aim = true;
    }
}

/// The sounds of the angel's spell as it is cast, of the beacon it sends
/// down, of the angel as it is made, and of its bursting at its end.
const CAST_SOUND: u16 = 0xac;
const BEACON_SOUND: u16 = 0xd9;
const MADE_SOUND: u16 = 0xd8;
const BURST_SOUND: u16 = 0x22;

/// A turn of Angel of death (`0x512240`). On its first it sends down a
/// beacon (see [`crate::teleport::beacon`]) where it is, heard as it
/// comes. Once the beacon
/// has gone it makes the angel there and goes.
pub fn effect_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(Effect::Angel { turns, beacon }) = thing.effect else {
        return;
    };
    thing.effect = Some(Effect::Angel {
        turns: turns + 1,
        beacon,
    });
    let (at, tribe) = (thing.pos, thing.tribe);
    let Some(tribe) = tribe else {
        return;
    };
    if turns == 0 {
        let beacon = crate::teleport::beacon(world, tribe, at);
        if beacon.is_some() {
            crate::sounds::at(world, at, BEACON_SOUND);
        }
        if beacon.is_some()
            && let Some(thing) = world.things.get_mut(id)
        {
            thing.effect = Some(Effect::Angel {
                turns: turns + 1,
                beacon,
            });
        }
        return;
    }
    if beacon.is_some_and(|beacon| world.things.get(beacon).is_some()) {
        return;
    }
    crate::people::make(world, PersonKind::AngelOfDeath, tribe, at, 0);
    world.things.remove(id);
}

/// What making the angel does besides what making anyone does
/// (`0x4d23d0`, model 8): it is heard, held (flag `0x4000` of `0x0c`),
/// and faces, heads and aims a way drawn `& 0x7ff`. It is not counted in
/// its tribe until the end of the turn.
pub(crate) fn set_up(world: &mut World, thing: &mut Thing) {
    crate::sounds::at(world, thing.pos, MADE_SOUND);
    let way = (world.random.next() & 0x7ff) as i32;
    let Some(motion) = thing.motion.as_mut() else {
        return;
    };
    motion.held = true;
    if let Aim::Facing(_) = motion.aim {
        motion.aim = Aim::Facing(way);
    }
    motion.heading = way;
    thing.angle = if motion.faces_backwards {
        (way + 0x400) & 0x7ff
    } else {
        way
    };
}

/// Going into state 28 (`0x4d2e3b`): it begins at stage 0, has killed
/// nobody yet, and has `AOD_DURATION` turns left. What it was to rest at
/// is where it keeps the speed and height it makes for.
pub(crate) fn begin(rules: &pop_world::Rules, thing: &mut Thing) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    let wings = person.wings.get_or_insert_with(|| Wings {
        speed_to: person.rest.x as i16,
        height_to: person.rest.z as i16,
        ..Wings::default()
    });
    wings.kills = 0;
    wings.lasts = rules.angel_lasts;
    person.rest = WorldPos::default();
}

/// The angel shot at by a firewarrior (`0x4de570`): it counts the turn
/// as one blocked (`0x7b`, up to 200), and unless the shooter is inside
/// a building other than a guard tower, its life is down to 2 or less,
/// it is spent, or it is at stage 1, 7 or 8, or swooping or pulling up
/// at stage 6, it goes for the shooter (stage 6 afresh), if it is not
/// already going for a firewarrior.
pub(crate) fn shot_by(world: &World, thing: &mut Thing, by: ThingId) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    if person.until_tree <= 199 {
        person.until_tree += 1;
    }
    let Some(shooter) = world.things.get(by) else {
        return;
    };
    let shut_in = shooter.person.is_some_and(|them| them.inside)
        && !crate::fights::in_a_tower(world, shooter);
    let spent = person.wings.is_some_and(|wings| wings.spent);
    let step = person.wings.map_or(0, |wings| wings.step);
    if shut_in
        || person.life < 3
        || spent
        || matches!(person.stage, 1 | 7 | 8)
        || (person.stage == 6 && matches!(step, strike::SWOOP | strike::PULL_UP))
    {
        return;
    }
    let after_firewarrior = person
        .target
        .and_then(|id| world.things.get(id))
        .is_some_and(|them| them.class == ThingClass::Person(PersonKind::Firewarrior));
    if !after_firewarrior {
        person.stage = 6;
        person.entered = true;
        person.target = Some(by);
    }
}

/// The angel's turn (`0x4db980`).
///
/// It keeps the figure that shows it (type 6, model 8) with it, making
/// one should it be gone. Then:
///
/// * At stages 0, 10 and 13 it stops, and goes on to the next stage.
/// * With its life down to 2 or less it is spent; its turns left count
///   down.
/// * Struck, it leaves its stage for stage 16; thrown, for stage 2.
/// * Its stage does what it does (stages 1, 2, 4, 5 and 9 are ported).
/// * With turns left and fewer than `AOD_KILL_COUNT` killed, and not
///   spent, it flies on; otherwise, once it looks to it, it goes to
///   stage 7, or when spent bursts apart (see [`burst_apart`]) and goes
///   to stage 8.
/// * It flies (see [`fly`]), and breathes fire while it has breath left
///   (see [`breathe`]).
pub(crate) fn turn(world: &mut World, thing: &mut Thing) -> bool {
    let Some(figure) = keep_figure(world, thing) else {
        return false;
    };
    let (Some(mut person), Some(mut motion)) = (thing.person, thing.motion) else {
        return false;
    };
    let Some(mut wings) = person.wings else {
        return false;
    };
    if matches!(person.stage, 0 | 10 | 13) {
        motion.finds_way = false;
        motion.speed = 0;
        wings.hover = 0;
        person.stage += 1;
    }
    motion.shaken = false;
    if person.until_water != 0 {
        person.life = 16000;
    } else if person.life <= 2 {
        wings.spent = true;
    }
    if motion.route != 0 {
        person.life = 16000;
    } else if wings.lasts != 0 {
        wings.lasts -= 1;
    }
    let breathes = wings.breath != 0;
    if breathes {
        wings.breath -= 1;
        crate::sounds::at(world, thing.pos, BREATHING);
    }
    if wings.struck {
        wings.struck = false;
        let busy = matches!(person.stage, 1 | 7 | 8 | 11 | 12 | 14 | 16)
            || (person.stage == 6 && wings.step != 0);
        if !busy {
            person.stage = 16;
            person.entered = true;
        }
    }
    if motion.thrown {
        if !matches!(person.stage, 1 | 6 | 7 | 8 | 11 | 12 | 14 | 16) {
            person.stage = 2;
            person.entered = true;
        }
    } else if person.until_tree != 0 && thing.age & 7 == 0 {
        person.until_tree -= 1;
    }
    if person.entered || person.fresh {
        motion.faces_backwards = false;
    }
    thing.person = Some(Person {
        wings: Some(wings),
        ..person
    });
    thing.motion = Some(motion);
    let mut attack = Attack::default();
    let stage = person.stage;
    let flies_on = match person.stage {
        1 => {
            if person.entered {
                crate::sounds::at(world, thing.pos, BURSTS);
            }
            rise(world, thing, figure);
            true
        }
        2 => {
            wander(world, thing);
            true
        }
        4 => {
            pick(world, thing);
            true
        }
        5 => {
            hunt(world, thing);
            true
        }
        6 => {
            attack = attack_on(world, thing);
            attack.looks
        }
        9 => {
            show_itself(world, thing, figure);
            true
        }
        11 => {
            hatched(world, thing, figure);
            true
        }
        12 => {
            let_out(world, thing);
            true
        }
        17 => {
            fly_off(world, thing);
            true
        }
        7 => {
            fade(thing);
            false
        }
        8 => {
            crate::sounds::everywhere(world, BURSTS);
            end(world, thing);
            return true;
        }
        _ => true,
    };
    if let Some(person) = thing.person.as_mut()
        && let Some(wings) = person.wings
        && flies_on
        && person.until_water == 0
    {
        if wings.lasts == 0 || wings.kills >= world.rules.angel_kills {
            person.stage = 7;
            person.entered = true;
        } else if wings.spent {
            person.stage = 8;
            person.entered = true;
            burst_apart(world, thing.tribe, thing.pos, figure);
        }
    }
    if let (Some(person), Some(motion)) = (thing.person, thing.motion.as_mut())
        && person.until_water == 1
        && (matches!(stage, 2 | 4 | 5) || (stage == 6 && attack.looks))
        && motion.route == 0
    {
        motion.route = 1;
    }
    fly(world, thing, figure);
    if breathes {
        breathe(world, thing, figure);
    }
    hold_in_mouth(world, thing, figure, &attack);
    false
}

/// A spent angel's figure breaks into the faces of its model
/// (`0x407860`, all of them), and a wave goes out from where the angel
/// is.
fn burst_apart(world: &mut World, tribe: Option<Tribe>, at: WorldPos, figure: ThingId) {
    if let Some(shown) = world.things.get(figure).cloned()
        && let Some(look) = shown.figure
    {
        crate::pieces::break_up(
            world,
            &shown,
            look.model as usize,
            crate::pieces::How::Flung,
        );
    }
    crate::effects::wave(world, tribe, at, false, false);
}

/// The sounds of the angel breathing fire, and of it bursting forth as
/// it first rises and as it ends (every turn of its end, heard
/// everywhere). (Its wings beating, `0xdb`, go by its frames: not
/// followed.)
const BREATHING: u16 = 0xdc;
const BURSTS: u16 = 0xb2;

/// How long the angel fades for at its end, how high it hovers and how
/// fast it climbs then.
const FADING_TURNS: i16 = 0x10;
const FADING_ABOVE: i16 = 500;
const FADING_CLIMB: i16 = 0xc;

/// Stage 7, its time or its kills run out (`0x4db980`, case 6): it stops
/// and hovers `500` above the ground for `0x10` turns, then goes to stage
/// 8. (Its figure shrinks as it fades; that is for the drawing.)
fn fade(thing: &mut Thing) {
    let (Some(person), Some(motion)) = (thing.person.as_mut(), thing.motion.as_mut()) else {
        return;
    };
    let Some(wings) = person.wings.as_mut() else {
        return;
    };
    if person.entered {
        person.entered = false;
        motion.speed = 0;
        wings.speed_to = 0;
        wings.mode = mode::HOVER;
        wings.above = FADING_ABOVE;
        wings.climb = FADING_CLIMB;
        person.countdown = FADING_TURNS;
    }
    person.countdown -= 1;
    if person.countdown == 0 {
        person.stage = 8;
        person.entered = true;
    }
}

/// How the angel bursts at its end: how fast the debris flies, for how
/// many turns at most, how many pieces, and from how far above it.
const END_BURST: [i16; 4] = [0x28, 6, 0x40, 0];

/// Stage 8, its end (`0x4db980`, case 7, and `0x4d4b50`): unless it is
/// spent, it bursts where it is, `0x40` pieces of debris flying at
/// `0x28` for 7 turns each, heard as it does; and it is gone, and so is
/// its figure.
fn end(world: &mut World, thing: &mut Thing) {
    let spent = thing
        .person
        .and_then(|person| person.wings)
        .is_some_and(|wings| wings.spent);
    if !spent {
        crate::sounds::at(world, thing.pos, BURST_SOUND);
        crate::effects::burst_handed(world, thing.tribe, thing.pos, thing.height, END_BURST, true);
    }
    if let Some(figure) = thing.person.and_then(|person| person.work) {
        world.things.remove(figure);
    }
    world.things.remove(thing.id);
}

/// How far below its mouth and ahead of it the fire it breathes starts,
/// how much faster than it the fire flies, how far up the figure tilts
/// it, and how long it lasts.
const FIRE_BELOW: i16 = 0x2e;
const FIRE_AHEAD: i32 = 0x80;
const FIRE_SPEED: i32 = 0x28;
const FIRE_TILT: i32 = 0x293;
const FIRE_LIFE: i16 = 0xc;

/// Breathes fire (`0x4dd4ae`): a piece of debris `0x2e` below its mouth
/// (see [`mouth`]) and `0x80` ahead of it the way the figure faces,
/// flying `0x28` faster than the angel, the way it faces, tilted up as
/// the figure is and `0x293` more. It lasts `0xc` turns and is then gone
/// without fading.
fn breathe(world: &mut World, thing: &Thing, figure: ThingId) {
    let Some(shown) = world.things.get(figure) else {
        return;
    };
    let Some(look) = shown.figure else {
        return;
    };
    let speed = thing.motion.map_or(0, |motion| motion.speed);
    let (at, height) = mouth(&world.rules, shown, &look);
    let at = along(at, shown.angle, FIRE_AHEAD);
    let (things, land) = (&mut world.things, &world.land);
    let Some(fire) = crate::effects::make(
        things,
        land,
        effect::DEBRIS,
        thing.tribe,
        at,
        height - FIRE_BELOW,
    ) else {
        return;
    };
    fire.effect = Some(Effect::Particle {
        yaw: thing.angle,
        pitch: (look.tilt + FIRE_TILT) & 0x7ff,
        speed: speed + FIRE_SPEED,
        life: FIRE_LIFE,
        fading: false,
        drift: Drift {
            vanishes: true,
            ..Drift::default()
        },
    });
}

/// A matrix of 14-bit fixed point, row by row.
type Matrix = [i32; 9];
const ONE: i32 = 0x4000;

/// The product of two matrices (`0x47f7b0`).
fn product(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|at| {
        let (row, column) = (at / 3, at % 3);
        (a[row * 3] * b[column] + a[row * 3 + 1] * b[3 + column] + a[row * 3 + 2] * b[6 + column])
            >> 14
    })
}

/// A matrix times a vector, unscaled (`0x47f750`).
fn times(m: &Matrix, [x, y, z]: [i32; 3]) -> [i32; 3] {
    [
        m[1] * y + m[2] * z + m[0] * x,
        m[5] * z + m[3] * x + m[4] * y,
        m[7] * y + m[8] * z + m[6] * x,
    ]
}

/// The integer square root (`0x586000`): from a guess by the highest
/// bit, a step of Newton's at a time.
fn root(n: i32) -> i32 {
    if n == 0 {
        return 0;
    }
    const GUESSES: [i32; 32] = [
        1, 2, 2, 4, 5, 8, 11, 16, 22, 32, 45, 64, 90, 128, 181, 256, 362, 512, 724, 1024, 1448,
        2048, 2896, 4096, 5792, 8192, 11585, 16384, 23170, 32768, 46340, 65535,
    ];
    let mut guess = GUESSES[31 - (n as u32).leading_zeros() as usize];
    while n / guess < guess {
        guess = (guess + n / guess) >> 1;
    }
    guess
}

/// A row of a matrix brought back to length one.
fn unit(row: [i32; 3]) -> [i32; 3] {
    let length = root(row.iter().map(|axis| axis * axis).sum());
    row.map(|axis| (axis << 14) / length)
}

/// Turns a matrix about its second row by an angle (`0x47fab0` with 2):
/// its first and third rows are turned, and all three made square and of
/// length one again, the third first.
fn turned_about_up(m: &Matrix, angle: i32) -> Matrix {
    let (s, c) = (sine(angle) >> 2, cosine(angle) >> 2);
    let [x, y, z] = [m[3], m[4], m[5]];
    let square = |a: i32| {
        let a = (a * a) >> 14;
        (((ONE - a) * c) >> 14) + a
    };
    let t = ONE - c;
    let xy = (((y * x) >> 14) * t) >> 14;
    let xz = (((x * z) >> 14) * t) >> 14;
    let yz = (((y * z) >> 14) * t) >> 14;
    let (sx, sy, sz) = ((x * s) >> 14, (y * s) >> 14, (s * z) >> 14);
    let turn: Matrix = [
        square(x),
        xy - sz,
        xz + sy,
        sz + xy,
        square(y),
        yz - sx,
        xz - sy,
        yz + sx,
        square(z),
    ];
    let mut out = *m;
    for row in [0, 2] {
        let turned = times(&turn, [out[row * 3], out[row * 3 + 1], out[row * 3 + 2]]);
        out[row * 3..row * 3 + 3].copy_from_slice(&turned.map(|axis| axis >> 14));
    }
    let third = unit([out[6], out[7], out[8]]);
    let [a0, a1, a2] = [out[0], out[1], out[2]];
    let [c0, c1, c2] = third;
    let second = unit([
        (a2 * c1 - a1 * c2) >> 14,
        (a0 * c2 - a2 * c0) >> 14,
        (a1 * c0 - a0 * c1) >> 14,
    ]);
    let [b0, b1, b2] = second;
    let first = unit([
        (c2 * b1 - c1 * b2) >> 14,
        (c0 * b2 - c2 * b0) >> 14,
        (c1 * b0 - c0 * b1) >> 14,
    ]);
    [
        first[0], first[1], first[2], second[0], second[1], second[2], c0, c1, c2,
    ]
}

/// Where the angel's mouth is (`0x470780` with point 6): the point (see
/// [`pop_world::Rules::angel_mouths`]) tilted by the figure's tilt
/// (about x, `0x47f930`), rolled by its roll (about z, `0x47fa30`) and
/// turned about up by the way it faces, backwards (`0x47fab0`). Along
/// the ground it counts twice.
fn mouth(rules: &pop_world::Rules, shown: &Thing, look: &Figure) -> (WorldPos, i16) {
    let point = rules.angel_mouths[(look.model == SWOOPING) as usize];
    let (s, c) = (sine(look.tilt) >> 2, cosine(look.tilt) >> 2);
    let tilted = product(
        &[ONE, 0, 0, 0, c, -s, 0, s, c],
        &[ONE, 0, 0, 0, ONE, 0, 0, 0, ONE],
    );
    let (s, c) = (sine(look.roll) >> 2, cosine(look.roll) >> 2);
    let rolled = product(&[c, -s, 0, s, c, 0, 0, 0, ONE], &tilted);
    let m = turned_about_up(&rolled, -shown.angle);
    let [x, y, z] = point;
    let along = |row: usize| ((z * m[row + 2] + y * m[row + 1] + x * m[row]) >> 14) as i16 as i32;
    let at = shown.pos.offset(along(0) * 2, along(6) * 2);
    (at, shown.height.wrapping_add(along(3) as i16))
}

/// Finds the figure that shows the angel (`0x89`), or makes one where it
/// is, flying (`0x4de440`).
fn keep_figure(world: &mut World, thing: &mut Thing) -> Option<ThingId> {
    let person = thing.person.as_mut()?;
    if let Some(figure) = person.work
        && world.things.get(figure).is_some()
    {
        return Some(figure);
    }
    person.work = None;
    let figure = world
        .things
        .make(ThingClass::Marker(6, ANGEL_FIGURE), thing.tribe, thing.pos)?;
    figure.height = thing.height;
    figure.figure = Some(Figure {
        model: FLYING,
        wanted: FLYING,
        ..Figure::default()
    });
    let figure = figure.id;
    thing.person.as_mut()?.work = Some(figure);
    Some(figure)
}

/// Stage 1, its first turn as the angel (`0x4db980`, case 0): it rises
/// `100` above the ground (or where it is, if higher), throws up two
/// pieces of debris about it, and goes on to stage 9.
///
/// Each piece takes two draws, the way `& 0x7ff` and how far `% 0x280`,
/// and starts `0x28` below the ground there, lasting `0x12` turns. (The
/// figure grows as it rises over `0x22` turns, but the stage ends on the
/// turn it begins, so it is shown full size at once.)
fn rise(world: &mut World, thing: &mut Thing, _figure: ThingId) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    if person.entered {
        person.entered = false;
        let ground = world.land.height_at(thing.pos);
        thing.height = thing.height.max(ground) + RISES;
    }
    for _ in 0..2 {
        let way = (world.random.next() & 0x7ff) as i32;
        let far = (world.random.next() % DEBRIS_REACH) as i32;
        let at = along(thing.pos, way, far);
        let ground = world.land.height_at(at);
        let (things, land) = (&mut world.things, &world.land);
        if let Some(debris) =
            crate::effects::make(things, land, effect::DEBRIS, thing.tribe, at, ground)
        {
            debris.height -= DEBRIS_BELOW;
            debris.effect = Some(Effect::Particle {
                yaw: 0,
                pitch: 0,
                speed: DEBRIS_SPEED,
                life: DEBRIS_LIFE,
                fading: false,
                drift: Drift::default(),
            });
        }
    }
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    person.countdown -= 1;
    if person.countdown < 1 {
        // In a game of several players it goes hunting at once, with no
        // showing itself (as with `0x10` of `0x98f746`, not ported).
        person.stage = if world.several_players { 4 } else { 9 };
        person.entered = true;
    }
}

/// A place `far` from another the way `way` (`0x4e6a70`).
pub(crate) fn along(from: WorldPos, way: i32, far: i32) -> WorldPos {
    let far = far as i16 as i32;
    from.offset(
        (sine(way & 0x7ff) * far) >> 16,
        (cosine(way & 0x7ff) * far) >> 16,
    )
}

/// Stage 9, flying to show itself to the player at this machine
/// (`0x4db980`, case 8), in steps:
///
/// 0. It flies, at `0xa0` and `0xb00` high, to `0x1a00` to the side of
///    where the player looks from (the figure keeps where that was), for
///    up to `0x78` turns. Once within `0x237` of it on both axes it
///    hovers; should the player look from elsewhere, or it be more than
///    `0x3000` away, or the turns run out, it flies off.
/// 1. It hovers, `0xb00` above the ground where it came to, for `0x20`
///    turns, turned to the player, breathing fire from the 18th to the
///    10th last; once those are over and it is within `0x20` of the
///    height it makes for, it flies off.
/// 2. It flies off, a sixth or a third of a turn round from the way it
///    faces (by its age), at `0xa0` and `0x300` high, for `0x20` turns.
/// 3. It goes to stage 4, to hunt.
fn show_itself(world: &mut World, thing: &mut Thing, figure: ThingId) {
    let player = world.tribes[Tribe::Blue.index()];
    let (Some(mut person), Some(mut motion)) = (thing.person, thing.motion) else {
        return;
    };
    let Some(mut wings) = person.wings else {
        return;
    };
    if person.entered {
        wings.step = step::OUT;
        person.fresh = true;
        person.entered = false;
    }
    match wings.step {
        step::OUT => {
            if person.fresh {
                wings.count = SHOW_TURNS;
                motion.speed = SHOW_SPEED;
                person.fresh = false;
                if let Some(Figure {
                    view, view_angle, ..
                }) = world
                    .things
                    .get_mut(figure)
                    .and_then(|figure| figure.figure.as_mut())
                {
                    *view = player.view;
                    *view_angle = player.view_angle;
                }
                let to = along(player.view, player.view_angle + 0x400, SHOW_FAR);
                motion.waypoint = to;
                motion.aim = Aim::Point(to);
                motion.re_aim = true;
                wings.mode = mode::HEADING;
                wings.speed_to = SHOW_SPEED_TO;
                wings.height_to = SHOW_HEIGHT;
                wings.climb = SHOW_CLIMB;
            }
            wings.count -= 1;
            let far = crate::fights::distance(thing.pos, motion.waypoint);
            let looks_from = world
                .things
                .get(figure)
                .and_then(|figure| figure.figure)
                .map(|figure| (figure.view, figure.view_angle));
            let stays = wings.count >= 1
                && far <= SHOW_REACH
                && looks_from == Some((player.view, player.view_angle));
            if !stays {
                wings.step = step::OFF;
                person.fresh = true;
            } else if (motion.waypoint.x as i16 as i32 - thing.pos.x as i16 as i32).abs()
                <= SHOW_NEAR
                && (motion.waypoint.z as i16 as i32 - thing.pos.z as i16 as i32).abs() <= SHOW_NEAR
            {
                wings.step = step::HOVER;
                person.fresh = true;
            }
        }
        step::HOVER => {
            if person.fresh {
                person.fresh = false;
                let ground = world.land.height_at(thing.pos);
                wings.mode = mode::HOVER;
                person.countdown = HOVER_TURNS;
                wings.above = SHOW_HEIGHT - ground;
                wings.speed_to = 0;
                wings.hover = 0;
                wings.climb = HOVER_CLIMB;
            }
            let left = person.countdown;
            if (BREATHES_FROM..=BREATHES_TO).contains(&left) {
                wings.breath = BREATHES_FOR;
            }
            if left != 0 {
                person.countdown = left - 1;
            }
            if person.countdown == 0
                && (thing.height as i32 - wings.height_to as i32).abs() <= HOVER_NEAR
            {
                wings.step = step::OFF;
                person.fresh = true;
            }
            wings.mode = mode::STAYS;
            let (dx, dz) = thing
                .pos
                .delta_to(crate::build::the_player(world, Tribe::Blue));
            thing.motion = Some(motion);
            crate::routes::give_up(&mut world.routes, thing);
            motion = thing.motion.unwrap_or(motion);
            motion.aim = Aim::Facing(bearing(dx, dz) & 0x7ff);
            motion.re_aim = true;
        }
        step::OFF => {
            if person.fresh {
                wings.count = OFF_TURNS;
                wings.mode = mode::HEADING;
                wings.breath = 0;
                motion.speed = OFF_SPEED;
                wings.speed_to = SHOW_SPEED_TO;
                wings.height_to = OFF_HEIGHT;
                wings.climb = OFF_CLIMB;
                person.fresh = false;
                let round = if thing.age & 1 != 0 { 0x555 } else { 0x2ab };
                thing.motion = Some(motion);
                crate::routes::give_up(&mut world.routes, thing);
                motion = thing.motion.unwrap_or(motion);
                motion.aim = Aim::Facing((thing.angle + round) & 0x7ff);
                motion.re_aim = true;
            }
            wings.count -= 1;
            if wings.count == 0 {
                wings.step = step::DONE;
                person.fresh = true;
            }
        }
        _ => {
            person.stage = 4;
            person.entered = true;
        }
    }
    thing.person = Some(Person {
        wings: Some(wings),
        ..person
    });
    thing.motion = Some(motion);
}

/// Stage 2, hovering about (`0x4db980`, case 1): every 8 to 15 turns
/// (`& 7`, the first draw) it heads a new way (`& 0x7ff`, the second),
/// and one turn in 64 (`& 0x3f` of the third being 1) it breathes fire.
/// Begun, it hovers `600` above the ground, for `0x28` turns, then goes
/// to stage 4 to look for whom to hunt.
fn wander(world: &mut World, thing: &mut Thing) {
    let (Some(mut person), Some(mut motion)) = (thing.person, thing.motion) else {
        return;
    };
    let Some(mut wings) = person.wings else {
        return;
    };
    if person.entered {
        wings.count = 0;
    }
    wings.count -= 1;
    if wings.count <= 0 {
        wings.count = (world.random.next() & 7) as i8 + 8;
        motion.heading = (world.random.next() & 0x7ff) as i32;
    }
    if world.random.next() & 0x3f == 1 {
        wings.breath = WANDER_BREATH;
    }
    if person.entered {
        person.entered = false;
        wings.hover = 0;
        wings.mode = mode::HOVER;
        person.countdown = WANDER_TURNS;
        wings.climb = WANDER_CLIMB;
        wings.above = HUNT_ABOVE;
    }
    person.countdown -= 1;
    if person.countdown <= 0 {
        person.stage = 4;
        person.entered = true;
    }
    thing.person = Some(Person {
        wings: Some(wings),
        ..person
    });
    thing.motion = Some(motion);
}

/// How long it hovers about at stage 2, how fast it climbs then, and how
/// long it breathes fire when it does.
const WANDER_TURNS: i16 = 0x28;
const WANDER_CLIMB: i16 = 0x10;
const WANDER_BREATH: i16 = 3;
/// How high above the ground it hovers while it hunts.
const HUNT_ABOVE: i16 = 600;

/// Whether the angel has a route (`0x63`), which one flying about once
/// hatched is given as a mark.
fn marked(thing: &Thing) -> bool {
    thing.motion.is_some_and(|motion| motion.route != 0)
}

/// The shaman a marked angel goes for: the second tribe's, or the
/// first's for an angel of the second.
fn foe_shaman(world: &World, mine: Tribe) -> Option<ThingId> {
    let foe = if mine.index() == 1 { 0 } else { 1 };
    crate::spells::shaman(world, Tribe::ALL[foe])
}

/// Stage 4, picking whom to hunt (`0x4db980`, case 3): it hovers, and
/// if another tribe has an angel of death, makes for the nearest such
/// angel; else for the nearest of the other tribes' people it may see
/// (the first of equals, each tribe's newest first). It goes to stage 5
/// to hunt there, or to stage 2 if there is nobody.
///
/// With its route mark it instead makes for a foe's shaman (see
/// [`foe_shaman`]). (The spy's disguise, alliances, and flag `0x10000`
/// of `0x0c` are not ported.)
fn pick(world: &mut World, thing: &mut Thing) {
    let (Some(mut person), Some(motion)) = (thing.person, thing.motion) else {
        return;
    };
    let Some(mut wings) = person.wings else {
        return;
    };
    wings.mode = mode::HOVER;
    if marked(thing) {
        match thing
            .tribe
            .and_then(|mine| foe_shaman(world, mine))
            .and_then(|id| world.things.get(id))
        {
            Some(shaman) => {
                person.stage = 5;
                person.goal = shaman.pos;
            }
            None => person.stage = 2,
        }
        person.entered = true;
        thing.person = Some(Person {
            wings: Some(wings),
            ..person
        });
        return;
    }
    let mine = thing.tribe;
    let near = |other: &Thing| crate::fights::distance(thing.pos, other.pos);
    let order = world.things.turn_order();
    let others = |tribe: Tribe| Some(tribe) != mine;
    let angels = Tribe::ALL
        .into_iter()
        .filter(|&tribe| others(tribe))
        .any(|tribe| world.tribes[tribe.index()].people[PersonKind::AngelOfDeath as usize] != 0);
    let mut found: Option<(u32, WorldPos)> = None;
    let consider = |found: &mut Option<(u32, WorldPos)>, other: &Thing| {
        let far = near(other);
        if found.is_none_or(|(best, _)| far < best) {
            *found = Some((far, other.pos));
        }
    };
    if angels {
        for other in order.iter().filter_map(|&id| world.things.get(id)) {
            if other.class == ThingClass::Person(PersonKind::AngelOfDeath)
                && other.tribe != mine
                && !other.dormant
            {
                consider(&mut found, other);
            }
        }
    }
    if found.is_none() {
        for tribe in Tribe::ALL.into_iter().filter(|&tribe| others(tribe)) {
            for other in order.iter().filter_map(|&id| world.things.get(id)) {
                let (ThingClass::Person(kind), Some(them)) = (other.class, other.person) else {
                    continue;
                };
                if other.tribe != Some(tribe)
                    || other.dormant
                    || kind == PersonKind::AngelOfDeath
                    || them.state == State(23)
                {
                    continue;
                }
                if them.life >= 1 && them.invisible == 0 {
                    consider(&mut found, other);
                }
            }
        }
    }
    match found {
        Some((_, at)) => {
            person.stage = 5;
            person.goal = at;
        }
        None => person.stage = 2,
    }
    person.entered = true;
    thing.person = Some(Person {
        wings: Some(wings),
        ..person
    });
    thing.motion = Some(motion);
}

/// Stage 5, hunting about the place it picked (`0x4db980`, case 4), in
/// steps, `600` above the ground:
///
/// 0. It flies to a place near there (see [`approach`]) until within
///    `0x137` of it on both axes.
/// 1. It hovers about (see [`hover_about`]); once that is over, one
///    turn in 64 it breathes fire (`& 0x3f` being 1), and it looks for
///    a victim about it (see [`victim`]). With one it goes to stage 6 to
///    attack; else, with the place it picked `0x438` or more away on
///    either axis, it begins stage 5 again; else it goes to stage 2.
fn hunt(world: &mut World, thing: &mut Thing) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    let Some(wings) = person.wings.as_mut() else {
        return;
    };
    if person.entered {
        person.fresh = true;
        wings.above = HUNT_ABOVE;
        wings.step = 0;
        person.entered = false;
    }
    match wings.step {
        0 => {
            if approach(world, thing)
                && let Some(person) = thing.person.as_mut()
                && let Some(wings) = person.wings.as_mut()
            {
                wings.step = 1;
                person.fresh = true;
            }
        }
        1 => {
            if !hover_about(world, thing) {
                return;
            }
            let breathes = world.random.next() & 0x3f == 1;
            let target = victim(world, thing);
            let pos = thing.pos;
            let Some(person) = thing.person.as_mut() else {
                return;
            };
            if breathes && let Some(wings) = person.wings.as_mut() {
                wings.breath = WANDER_BREATH;
            }
            person.target = target;
            let far = (person.goal.x as i16 as i32 - pos.x as i16 as i32).abs() >= HUNT_FAR
                || (person.goal.z as i16 as i32 - pos.z as i16 as i32).abs() >= HUNT_FAR;
            person.stage = if target.is_some() {
                6
            } else if far {
                5
            } else {
                2
            };
            person.entered = true;
        }
        _ => {}
    }
}

/// How far from the place it picked it may be and hunt about it still.
const HUNT_FAR: i32 = 0x438;
/// Flying near the place it picked: how many ways it tries, how far
/// apart and from how far to its left; how far it looks along each, in
/// how many steps; how far it goes when every way is as good; how fast
/// it flies, the speed it makes for, and how high it flies above the
/// ground there; and how near it has to come.
const WAYS: usize = 8;
const WAYS_APART: i32 = 0x38;
const WAYS_FROM: i32 = 0xe3;
const LOOK_STEP: i32 = 0xc0;
const LOOK_STEPS: usize = 8;
const EVEN_FAR: i32 = 0x600;
const APPROACH_SPEED: i32 = 0x11;
const APPROACH_SPEED_TO: i16 = 0x68;
const APPROACH_ABOVE: i16 = 300;
const APPROACH_NEAR: i32 = 0x137;

/// Flies to a place near the one it picked (`0x4dd7a0`). Fresh, it tries
/// eight ways, `0x38` apart from `0xe3` left of the way there, and takes
/// the one that rises least (see [`ridge`]): of equals, a later one one
/// time in 16 (a draw, `& 0xf` being 0). If all are as good, it takes a
/// place `0x600` away the way there and up to `0x1c7` either side (a
/// draw, `% 0x1c7`). It flies at `0x11`, making for `0x68`, to `300` and
/// up to 255 more (a draw, `& 0xff`) above what stands highest there.
/// Whether it is within `0x137` of there on both axes.
fn approach(world: &mut World, thing: &mut Thing) -> bool {
    let (Some(mut person), Some(mut motion)) = (thing.person, thing.motion) else {
        return false;
    };
    let Some(mut wings) = person.wings else {
        return false;
    };
    if person.fresh {
        person.fresh = false;
        let (dx, dz) = (
            (person.goal.x as i16 as i32) - (thing.pos.x as i16 as i32),
            (person.goal.z as i16 as i32) - (thing.pos.z as i16 as i32),
        );
        let (dx, dz) = (dx as i16 as i32, dz as i16 as i32);
        let toward = bearing(dx, dz) & 0x7ff;
        let (mut best, mut most) = (0xfff_ffff, 0);
        let mut to = thing.pos;
        let mut way = toward - WAYS_FROM;
        for _ in 0..WAYS {
            let (rise, at) = ridge(world, thing, way & 0x7ff);
            if rise <= best && (rise != best || world.random.next() & 0xf == 0) {
                best = rise;
                to = at;
            }
            most = most.max(rise);
            way = (way & 0x7ff) + WAYS_APART;
        }
        if most == best {
            let off = (world.random.next() % 0x1c7) as i32;
            to = along(thing.pos, (toward + off - WAYS_FROM) & 0x7ff, EVEN_FAR);
        }
        wings.mode = mode::TO_WAYPOINT;
        wings.speed_to = APPROACH_SPEED_TO;
        motion.speed = APPROACH_SPEED;
        let more = (world.random.next() & 0xff) as i16;
        wings.height_to = top(world, to) + more + APPROACH_ABOVE;
        motion.waypoint = to;
        motion.aim = Aim::Point(to);
        motion.re_aim = true;
    }
    let near = (motion.waypoint.x as i16 as i32 - thing.pos.x as i16 as i32).abs() <= APPROACH_NEAR
        && (motion.waypoint.z as i16 as i32 - thing.pos.z as i16 as i32).abs() <= APPROACH_NEAR;
    thing.person = Some(Person {
        wings: Some(wings),
        ..person
    });
    thing.motion = Some(motion);
    near
}

/// How much the land rises along a way (`0x4dda20`): eight steps of
/// `0xc0` from where it is, what stands highest at each less its height,
/// summed, with `0x2000` more; and the step where it rises most steeply
/// (the last of equals).
fn ridge(world: &World, thing: &Thing, way: i32) -> (i32, WorldPos) {
    let height = thing.height as i32;
    let (mut at, mut steepest_at) = (thing.pos, thing.pos);
    let (mut sum, mut steepest, mut far) = (0, 0, LOOK_STEP);
    for _ in 0..LOOK_STEPS {
        at = along(at, way, LOOK_STEP);
        let rise = top(world, at) as i32 - height;
        sum += rise;
        let slope = match rise {
            0 => 0x200,
            1.. => (0x400 - (bearing(far, rise) & 0xffff)) & 0x7ff,
            _ => bearing(far, -rise) & 0x7ff,
        };
        if steepest <= slope {
            steepest = slope;
            steepest_at = at;
        }
        far += LOOK_STEP;
    }
    (sum + 0x2000, steepest_at)
}

/// How long it hovers about, how fast it climbs and makes for then, how
/// far either side of its heading it turns, and how fast.
const HOVER_ABOUT_TURNS: i16 = 0x18;
const HOVER_ABOUT_CLIMB: i16 = 0x10;
const HOVER_ABOUT_SPEED_TO: i16 = 4;
const HOVER_ABOUT_SWAY: i32 = 0x71;
const HOVER_ABOUT_TURNS_BY: i16 = 0x38;

/// Hovers about (`0x4dab60`) for `0x18` turns, `0x83` above what stands
/// highest where it is, holding its heading, its route given up; it
/// sways to one side of it and the other, `0x71`, by its age every 16
/// turns. Whether that is over.
fn hover_about(world: &mut World, thing: &mut Thing) -> bool {
    let (Some(mut person), Some(_)) = (thing.person, thing.motion) else {
        return false;
    };
    let Some(mut wings) = person.wings else {
        return false;
    };
    if person.fresh {
        person.fresh = false;
        wings.mode = mode::ON;
        wings.speed_to = HOVER_ABOUT_SPEED_TO;
        wings.climb = HOVER_ABOUT_CLIMB;
        person.countdown = HOVER_ABOUT_TURNS;
        wings.height_to = top(world, thing.pos) + wings.above;
        crate::routes::give_up(&mut world.routes, thing);
        if let Some(motion) = thing.motion.as_mut() {
            motion.aim = Aim::Facing(motion.heading);
            motion.re_aim = true;
        }
    }
    let heading = thing.motion.map_or(0, |motion| motion.heading);
    let sway = if thing.age & 0x10 != 0 {
        HOVER_ABOUT_SWAY
    } else {
        -HOVER_ABOUT_SWAY
    };
    thing.angle = ease(thing.angle, (heading + sway) & 0x7ff, HOVER_ABOUT_TURNS_BY);
    person.countdown -= 1;
    let over = person.countdown <= 0;
    thing.person = Some(Person {
        wings: Some(wings),
        ..person
    });
    over
}

/// How far about it, in half cells, the angel looks for a victim; and
/// within how far it takes the nearest person it finds.
const VICTIM_REACH: u8 = 12;
const VICTIM_NEAR: u32 = 0x480;
/// The most it finds.
const VICTIMS: usize = 64;

/// Whom the angel goes for (`0x4dac20`, through `0x51d0b0`). It looks
/// through the cells `12` half cells about its own along each axis, a
/// cell every two, row by row, for people of other tribes it may see,
/// and the other tribes' buildings someone is in; 64 at most, the
/// nearest first (the first of equals). The nearest person within
/// `0x480` is it; otherwise the first of the angels, then the shamans,
/// the firewarriors, the other people, and the buildings, that has not
/// enough set on it already, or failing that the first of them. A
/// building gives the first of those in it. The one it goes for has one
/// more set on it (`0x51fe40`).
fn victim(world: &mut World, thing: &Thing) -> Option<ThingId> {
    let mine = thing.tribe?;
    // A hatched angel flying about (with its route mark) goes for a
    // shaman wherever she is, and nothing is counted as set on her.
    if marked(thing) {
        return foe_shaman(world, mine);
    }
    let (x, z) = (
        (thing.pos.x >> 8) as u8 & 0xfe,
        (thing.pos.z >> 8) as u8 & 0xfe,
    );
    let mut found: Vec<ThingId> = Vec::new();
    'cells: for row in 0..=VICTIM_REACH {
        let hz = z.wrapping_sub(VICTIM_REACH).wrapping_add(2 * row);
        for column in 0..=VICTIM_REACH {
            let hx = x.wrapping_sub(VICTIM_REACH).wrapping_add(2 * column);
            let (cx, cz) = ((hx >> 1) as usize, (hz >> 1) as usize);
            for id in world.things.in_cell(cx, cz) {
                let Some(other) = world.things.get(id) else {
                    continue;
                };
                let (ThingClass::Person(_), Some(them)) = (other.class, other.person) else {
                    continue;
                };
                if them.inside
                    || them.state == State(23)
                    || them.life < 1
                    || them.invisible != 0
                    || other.tribe.is_none_or(|theirs| theirs == mine)
                {
                    continue;
                }
                found.push(id);
                if found.len() >= VICTIMS {
                    break 'cells;
                }
            }
            if let Some(built) = world.land.built(cx as i32, cz as i32)
                && built.tribe.is_some_and(|owner| owner != mine)
                && !found.contains(&built.building)
                && world
                    .things
                    .get(built.building)
                    .and_then(|building| building.building.as_ref())
                    .is_some_and(|building| building.inside.iter().any(Option::is_some))
            {
                found.push(built.building);
                if found.len() >= VICTIMS {
                    break 'cells;
                }
            }
        }
    }
    let mut found: Vec<(ThingId, u32)> = found
        .into_iter()
        .filter_map(|id| {
            let other = world.things.get(id)?;
            Some((id, crate::fights::distance(thing.pos, other.pos)))
        })
        .collect();
    found.sort_by_key(|&(_, far)| far);
    let class = |id: ThingId| world.things.get(id).map(|other| other.class);
    let nearest = found
        .iter()
        .take_while(|&&(_, far)| far <= VICTIM_NEAR)
        .find(|&&(id, _)| matches!(class(id), Some(ThingClass::Person(_))))
        .map(|&(id, _)| id);
    let chosen = nearest.or_else(|| {
        let rank = |id: ThingId| match class(id) {
            Some(ThingClass::Person(PersonKind::AngelOfDeath)) => 0,
            Some(ThingClass::Person(PersonKind::Shaman)) => 1,
            Some(ThingClass::Person(PersonKind::Firewarrior)) => 2,
            Some(ThingClass::Person(_)) => 3,
            _ => 4,
        };
        let beset = |id: ThingId| {
            world.things.get(id).is_some_and(|other| {
                other.person.is_some_and(|them| them.beset) || crate::siege::beset(other, false)
            })
        };
        let first = |pick: &dyn Fn(ThingId) -> bool| {
            (0..5).find_map(|at| {
                found
                    .iter()
                    .find(|&&(id, _)| rank(id) == at && pick(id))
                    .map(|&(id, _)| id)
            })
        };
        first(&|id| !beset(id)).or_else(|| first(&|_| true))
    })?;
    let chosen_class = class(chosen)?;
    if matches!(chosen_class, ThingClass::Building(_)) {
        crate::siege::count_coming(world, chosen, false);
    } else if let Some(them) = world
        .things
        .get_mut(chosen)
        .and_then(|it| it.person.as_mut())
        && !them.beset
    {
        them.attackers = them.attackers.wrapping_add(1);
        them.attacked_for = 0x30;
        if them.attackers >= 3 {
            them.beset = true;
        }
    }
    match chosen_class {
        ThingClass::Person(_) => Some(chosen),
        _ => world
            .things
            .get(chosen)?
            .building
            .as_ref()?
            .inside
            .into_iter()
            .flatten()
            .find(|&id| world.things.get(id).is_some()),
    }
}

/// What the angel's attack has it do once it has flown: whether it looks
/// to how long it has left, whom it carries in its mouth, and whether
/// blood shows there.
#[derive(Default)]
struct Attack {
    looks: bool,
    carries: Option<ThingId>,
    bleeds: bool,
}

/// The steps of stage 6.
mod strike {
    pub const CLOSE: u8 = 0;
    pub const SWOOP: u8 = 1;
    pub const PULL_UP: u8 = 2;
}

/// Swooping: how many turns until it scatters those about its victim,
/// how fast it climbs, how fast it makes for (and at a victim standing
/// still where a building is, or in a guard tower), and how near it
/// takes its victim.
const SWOOP_SCATTERS: i16 = 2;
const SWOOP_CLIMB: i16 = 0x400;
const SWOOP_SPEED_TO: i16 = 0xa0;
const SWOOP_HARD_SPEED_TO: i16 = 200;
const SWOOP_TAKES: i32 = 0x1f7;
/// How near it comes to another angel for the two to clash.
const SWOOP_CLASHES: i32 = 0x137;
/// How hard those clashing are thrown, along the way the other faces.
const CLASH: i32 = 800;
/// Pulling up: for how many turns, how fast it climbs and how much
/// higher it makes for, how far ahead it looks for room, and how far it
/// turns aside for more.
const PULL_UP_TURNS: i16 = 0x1c;
const PULL_UP_CLIMB: i16 = 0x30;
const PULL_UP_ABOVE: i16 = 800;
const PULL_UP_ROOM: i32 = 0xa00;
const PULL_UP_ASIDE: i32 = 0x16;
/// The turn left of pulling up on which it throws its victim, the one
/// after, on which it is thrown back itself, how hard, and how long it
/// breathes fire then.
const THROWS_AT: i16 = 8;
const RECOILS_AT: i16 = 7;
const RECOIL: i32 = 0x100;
const RECOIL_BREATH: i16 = 4;
/// Closing in: how many of its turns blocked (`0x7b`) it waits, and how
/// long it breathes fire then.
const CLOSE_BLOCKED: u8 = 7;
const CLOSE_BREATH: i16 = 8;
/// How far below its mouth the one it carries hangs, and the blood shows.
const CARRIED_BELOW: i16 = 0x2e;
/// How long the blood at its mouth shows.
const BLOOD_LIFE: i16 = 12;

/// Stage 6, the attack (`0x4db980`, case 5), on the victim it picked
/// (`0x72`). If that is gone, or inside where no building stands, it
/// loses it. Otherwise, in steps:
///
/// 0. It closes in (see [`close_in`]), breathing fire one turn in 64
///    (a draw, `& 0x3f` being 1). Once it is ready, or after 7 eighths
///    of its turns blocked (`0x7b`), when it breathes fire for 8, it
///    swoops.
/// 1. It swoops, flying to its waypoint (mode 2), climbing `0x400`,
///    making for `0xa0` (200 at a victim standing still where a
///    building is, or in a finished guard tower) from half that, for
///    the height of its victim's head and its place; 2 turns on it
///    scatters those about the victim (see [`scatter`]) and swoops (mode
///    3). Thrown, it stops being so. Within `0x1f7` of the victim on
///    both axes it doubles its speed, takes it in its claws (state 40,
///    unless the victim is past saving) and pulls up.
/// 2. It pulls up for `0x1c` turns, climbing `0x30` to `800` above where
///    it is, at 30 32nds of half its speed. If there is room ahead
///    (see [`room_ahead`]) it turns (mode 4) along its heading, making
///    for half its speed; else it turns about (flag `0x8000`) and stops.
///    Not turned about, it turns `0x16` to one side (to the right for a
///    victim of odd number) while there is room that way. It carries the
///    victim in its mouth until 8 turns are left, when it throws it (see
///    [`throw`]) with blood at its mouth; at 7 it is thrown back itself
///    (`0x100`, the way it faces turned about), breathing fire for 4.
///    At the end it loses the victim.
///
/// Losing the victim it looks for another (see [`victim`]), and attacks
/// that, or wanders (stage 2) without one. It looks to how long it has
/// left as it closes in and as it loses a victim.
///
/// On another angel of death it swoops at 200 without scattering anyone,
/// and within `0x137` of it the two [`clash`]; it then pulls up with
/// nothing carried.
///
/// Not ported: people in vehicles.
fn attack_on(world: &mut World, thing: &mut Thing) -> Attack {
    let mut attack = Attack::default();
    let target = thing.person.and_then(|person| person.target);
    let them = target.and_then(|id| Some((id, world.things.get(id)?.clone())));
    let lost = match them {
        None => true,
        Some((id, them)) => {
            let (cx, cz) = them.pos.cell();
            let built = world.land.built(cx as i32, cz as i32);
            if them.person.is_some_and(|person| person.inside) && built.is_none() {
                true
            } else {
                strike(world, thing, id, &them, &mut attack)
            }
        }
    };
    if lost {
        attack.looks = true;
        let found = victim(world, thing);
        if let Some(person) = thing.person.as_mut() {
            person.target = found;
            person.stage = if found.is_some() { 6 } else { 2 };
            person.entered = true;
        }
        if let Some(motion) = thing.motion.as_mut() {
            motion.faces_backwards = false;
        }
    }
    attack
}

/// The steps of the attack on a victim. Whether it loses it.
fn strike(
    world: &mut World,
    thing: &mut Thing,
    id: ThingId,
    them: &Thing,
    attack: &mut Attack,
) -> bool {
    let (Some(mut person), Some(mut motion)) = (thing.person, thing.motion) else {
        return true;
    };
    let Some(mut wings) = person.wings else {
        return true;
    };
    if person.entered {
        wings.step = strike::CLOSE;
        person.fresh = true;
        person.entered = false;
    }
    let mut lost = false;
    let angel = matches!(them.class, ThingClass::Person(PersonKind::AngelOfDeath));
    match wings.step {
        strike::CLOSE => {
            attack.looks = true;
            if world.random.next() & 0x3f == 1 {
                wings.breath = WANDER_BREATH;
            }
            let mut angle = thing.angle;
            let ready = close_in(
                world,
                (thing.pos, thing.height, &mut angle),
                (&mut person, &mut motion, &mut wings),
                them,
            );
            thing.angle = angle;
            if ready {
                wings.step = strike::SWOOP;
                person.fresh = true;
            } else if person.until_tree >= CLOSE_BLOCKED {
                person.fresh = true;
                wings.breath = CLOSE_BREATH;
                person.until_tree = 0;
                wings.step = strike::SWOOP;
            }
        }
        strike::SWOOP => {
            if person.fresh {
                person.fresh = false;
                wings.mode = mode::TO_WAYPOINT;
                person.countdown = SWOOP_SCATTERS;
                wings.climb = SWOOP_CLIMB;
                let (cx, cz) = them.pos.cell();
                let built = world.land.built(cx as i32, cz as i32);
                let in_tower = them.person.is_some_and(|person| person.inside)
                    && built.is_some_and(|built| {
                        world.things.get(built.building).is_some_and(|building| {
                            matches!(
                                building.class,
                                ThingClass::Building(BuildingKind::GuardTower)
                            ) && !built.under_way
                        })
                    });
                let still = built.is_some() && them.motion.is_some_and(|motion| motion.speed == 0);
                wings.speed_to = if angel || in_tower || still {
                    SWOOP_HARD_SPEED_TO
                } else {
                    SWOOP_SPEED_TO
                };
                motion.speed = (wings.speed_to / 2) as i32;
            }
            if person.countdown != 0 {
                person.countdown -= 1;
                if person.countdown == 0 {
                    if !angel {
                        scatter(world, thing, them);
                    }
                    wings.mode = mode::SWOOP;
                }
            }
            if motion.thrown {
                motion.thrown = false;
                motion.lost_footing = false;
                motion.velocity = [0; 3];
            }
            person.until_tree = 0;
            let their_perch = them.person.map_or(0, |person| person.perch);
            wings.height_to = their_perch.wrapping_add(them.height);
            motion.waypoint = them.pos;
            motion.aim = Aim::Point(them.pos);
            motion.re_aim = true;
            let reach = if angel { SWOOP_CLASHES } else { SWOOP_TAKES };
            let near = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs() <= reach;
            if near(them.pos.x, thing.pos.x) && near(them.pos.z, thing.pos.z) {
                motion.speed = (motion.speed as i16).wrapping_shl(1) as i32;
                if angel {
                    attack.looks = true;
                    clash(world, thing, (&mut person, &mut motion, &mut wings), id);
                } else {
                    take(world, thing.id, id);
                }
                wings.step = strike::PULL_UP;
                person.fresh = true;
            }
        }
        strike::PULL_UP => {
            if person.fresh {
                person.fresh = false;
                person.countdown = PULL_UP_TURNS;
                wings.climb = PULL_UP_CLIMB;
                wings.height_to = thing.height.wrapping_add(PULL_UP_ABOVE);
                let speed = (motion.speed as i16 / 2) as i32 * 30;
                motion.speed = (speed + ((speed >> 31) & 0x1f)) >> 5;
                let heading = motion.heading;
                let way = if room_ahead(world, thing.pos, heading) {
                    wings.mode = mode::TURNING;
                    wings.speed_to = motion.speed as i16 / 2;
                    heading
                } else {
                    motion.faces_backwards = true;
                    wings.mode = mode::ON;
                    wings.speed_to = 0;
                    (heading + 0x400) & 0x7ff
                };
                drop_route(world, &mut motion, &mut wings);
                motion.aim = Aim::Facing(way);
                motion.re_aim = true;
            }
            if !motion.faces_backwards {
                let aside = if id.0 & 1 != 0 {
                    PULL_UP_ASIDE
                } else {
                    -PULL_UP_ASIDE
                };
                let way = (motion.heading + aside) & 0x7ff;
                if room_ahead(world, thing.pos, way) {
                    drop_route(world, &mut motion, &mut wings);
                    motion.aim = Aim::Facing(way);
                    motion.re_aim = true;
                }
            }
            person.countdown -= 1;
            person.until_tree = 0;
            match person.countdown {
                _ if angel => {}
                THROWS_AT => {
                    if let Some(theirs) = world
                        .things
                        .get_mut(id)
                        .and_then(|them| them.person.as_mut())
                    {
                        theirs.stage = 1;
                    }
                    if throw(world, thing, id) {
                        wings.kills = wings.kills.wrapping_add(1);
                    }
                    attack.carries = Some(id);
                    attack.bleeds = true;
                }
                RECOILS_AT => {
                    wings.breath = RECOIL_BREATH;
                    wings.speed_to = 0;
                    motion.thrown = true;
                    motion.lost_footing = true;
                    fling(&mut motion, RECOIL, thing.angle + 0x400);
                    motion.faces_backwards = false;
                }
                left if left > THROWS_AT => attack.carries = Some(id),
                _ => {}
            }
            if person.countdown <= 0 {
                motion.faces_backwards = false;
                lost = true;
            }
        }
        _ => {}
    }
    thing.person = Some(Person {
        wings: Some(wings),
        ..person
    });
    thing.motion = Some(motion);
    lost
}

/// Two angels of death meet (`0x4e0830`). Each takes from the other as
/// much life as it has itself, a half as the level says from one in a
/// bloodlust: the one with less is spent, both with as much. The other
/// angel is thrown, flung `800` the way this one faces and `0x8a` up, and
/// with as much life this one too, the way the other faces. Each thrown
/// counts for the one that threw it as one it killed.
fn clash(
    world: &mut World,
    thing: &Thing,
    (person, motion, wings): (&mut Person, &mut Motion, &mut Wings),
    id: ThingId,
) {
    let halvings = world.rules.bloodlust_health;
    let Some(them) = world.things.get_mut(id) else {
        return;
    };
    let (their_tribe, their_angle) = (them.tribe, them.angle);
    let (Some(theirs), Some(their_motion)) = (them.person.as_mut(), them.motion.as_mut()) else {
        return;
    };
    let Some(mut their_wings) = theirs.wings else {
        return;
    };
    let (mine, other) = (person.life, theirs.life);
    let dealt = |life: i16, to_bloodlust: u8| {
        if to_bloodlust != 0 {
            life >> halvings
        } else {
            life
        }
    };
    let both = thing.tribe.is_some() && their_tribe.is_some();
    person.life = person.life.wrapping_sub(dealt(other, person.bloodlust));
    theirs.life = theirs.life.wrapping_sub(dealt(mine, theirs.bloodlust));
    if mine != other && both {
        person.killer = their_tribe;
        theirs.killer = thing.tribe;
    }
    wings.spent |= mine <= other;
    their_wings.spent |= other <= mine;
    let throw = |motion: &mut Motion, angle: i32| {
        motion.thrown = true;
        motion.lost_footing = true;
        fling(motion, CLASH, angle);
        motion.velocity[1] = THROW_UP;
    };
    if mine == other {
        throw(motion, their_angle);
        their_wings.kills = their_wings.kills.wrapping_add(1);
    }
    throw(their_motion, thing.angle);
    wings.kills = wings.kills.wrapping_add(1);
    theirs.wings = Some(their_wings);
}

/// Gives up the route the angel flies (`0x4ea460`), and with it how it
/// flew.
fn drop_route(world: &mut World, motion: &mut Motion, wings: &mut Wings) {
    if motion.route != 0 {
        world.routes.leave(motion.route);
        motion.route = 0;
        motion.route_at = 0;
        wings.mode = mode::ON;
    }
}

/// Sends the angel to a place (`0x4e9dd0`): its route given up, the
/// place is where it is going, its waypoint and its aim.
fn head_to(
    world: &mut World,
    person: &mut Person,
    motion: &mut Motion,
    wings: &mut Wings,
    to: WorldPos,
) {
    drop_route(world, motion, wings);
    person.goal = to;
    motion.waypoint = to;
    motion.aim = Aim::Point(to);
    motion.re_aim = true;
}

/// Adds to a thing's velocity along the ground, so hard the way of an
/// angle (`0x4e94f0`).
fn fling(motion: &mut Motion, force: i32, angle: i32) {
    let angle = angle & 0x7ff;
    motion.velocity[0] += ((sine(angle) * force) >> 16) as i16 as i32;
    motion.velocity[2] += ((cosine(angle) * force) >> 16) as i16 as i32;
}

/// How long it stays closing in at first, how fast it climbs, how far
/// above its victim's head it flies (more where it stands at a guard
/// tower), and how far from it it waits (further at a guard tower); how
/// far round it goes when it cannot get at it; how near the place it is
/// making for it is ready; how fast it makes for, at one moving or not;
/// and how fast it turns to face the victim.
const CLOSE_TURNS: i16 = 0x20;
const CLOSE_CLIMB: i16 = 0xc;
const CLOSE_ABOVE: i16 = 0x10;
const CLOSE_HIGHER: i16 = 0x30c;
const CLOSE_TOWER_HIGHER: i16 = 0x249;
const CLOSE_FAR: i32 = 0x500;
const CLOSE_TOWER_FAR: i32 = 0xa00;
const CLOSE_ROUND: i32 = 0x38;
const CLOSE_NEAR: i32 = 0x70;
const CLOSE_SPEED_TO: i16 = 0x3c;
const CLOSE_MOVING_SPEED_TO: i16 = 0x6e;
const CLOSE_TURNS_BY: i16 = 0x70;
/// At another angel: how long it waits, how far off it keeps, how near
/// the place it makes for it is ready, and how fast the other must go
/// for it to make for it the faster.
const CLOSE_ANGEL_TURNS: i16 = 0x80;
const CLOSE_ANGEL_FAR: i32 = 0xc00;
const CLOSE_ANGEL_NEAR: i32 = 0x437;
const CLOSE_ANGEL_FAST: i32 = 0x20;

/// Closes in on a victim (`0x4dada0`). Fresh, it
/// holds the way it faces (mode 0), climbs at `0xc`, and is to wait `0x20`
/// turns; a draw (`& 1`) says which way round it goes. It makes for
/// `0x10` above the victim's head, and `0x30c` more (`0x249` where a
/// guard tower stands), and for a place `0x500` from the victim this
/// side of it (`0xa00` at a tower). While it is waiting still, or below
/// that height by `0x10`, or there is no clear line to the victim (see
/// [`clear_line`], when it waits 4 turns more at least), it goes instead
/// for the place as far from the victim a quarter turn and `0x38` round
/// from the far side. Short of that by `0x70` on either axis it makes for
/// `0x3c` (`0x6e` at a victim moving); within, for nothing, and its speed
/// falls to a quarter. It heads for the victim and turns to face it by
/// `0x70`. Ready, it is within, with the line clear, high enough, and
/// done waiting.
///
/// At another angel it waits `0x80` turns and goes round the other way
/// from it, without a draw. It makes for the other's height and keeps
/// `0xc00` off. High enough, and with the other on its feet, it goes for
/// the place that far from the other, `0x38` round from the side it is
/// on (one way if its way round is 0, else the other), at `0x3c` (`0x6e`
/// at one going `0x20` or faster); within `0x437` of there it breathes
/// fire for 3 turns on a draw (`& 0xf` being 1).
fn close_in(
    world: &mut World,
    (pos, height, angle): (WorldPos, i16, &mut i32),
    (person, motion, wings): (&mut Person, &mut Motion, &mut Wings),
    them: &Thing,
) -> bool {
    let angel = matches!(them.class, ThingClass::Person(PersonKind::AngelOfDeath));
    if person.fresh {
        wings.mode = mode::ON;
        person.fresh = false;
        wings.climb = CLOSE_CLIMB;
        let theirs = them.person.and_then(|them| them.wings);
        match theirs.filter(|_| angel) {
            Some(theirs) => {
                person.countdown = CLOSE_ANGEL_TURNS;
                wings.count = theirs.count.wrapping_sub(1);
            }
            None => {
                person.countdown = CLOSE_TURNS;
                wings.count = (world.random.next() & 1) as i8;
            }
        }
    }
    let (cx, cz) = them.pos.cell();
    let tower = world.land.built(cx as i32, cz as i32).is_some_and(|built| {
        world.things.get(built.building).is_some_and(|building| {
            matches!(
                building.class,
                ThingClass::Building(BuildingKind::GuardTower)
            )
        })
    });
    let their_perch = them.person.map_or(0, |person| person.perch);
    let (height_to, far) = if angel {
        (them.height, CLOSE_ANGEL_FAR)
    } else {
        let above = their_perch
            .wrapping_add(them.height)
            .wrapping_add(CLOSE_ABOVE);
        if tower {
            (above.wrapping_add(CLOSE_TOWER_HIGHER), CLOSE_TOWER_FAR)
        } else {
            (above.wrapping_add(CLOSE_HIGHER), CLOSE_FAR)
        }
    };
    wings.height_to = height_to;
    let high = height as i32 >= wings.height_to as i32 - 0x10;
    let low = person.countdown != 0 || !high || (height as i32) < wings.height_to as i32 - 0x20;
    let (dx, dz) = pos.delta_to(them.pos);
    let toward = bearing(dx, dz) & 0x7ff;
    if angel && high {
        let mut ready = false;
        if let Some(motion_theirs) = them.motion.filter(|motion| !motion.lost_footing) {
            wings.speed_to = if motion_theirs.speed >= CLOSE_ANGEL_FAST {
                CLOSE_MOVING_SPEED_TO
            } else {
                CLOSE_SPEED_TO
            };
            let (from_x, from_z) = them.pos.delta_to(pos);
            let aside = if wings.count == 0 {
                -CLOSE_ROUND
            } else {
                CLOSE_ROUND
            };
            let to = along(them.pos, (bearing(from_x, from_z) + aside) & 0x7ff, far);
            head_to(world, person, motion, wings, to);
            let near =
                |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs() <= CLOSE_ANGEL_NEAR;
            if near(to.x, pos.x) && near(to.z, pos.z) {
                ready = true;
                if world.random.next() & 0xf == 1 {
                    wings.breath = WANDER_BREATH;
                }
            }
        }
        motion.heading = toward;
        *angle = ease(*angle, toward, CLOSE_TURNS_BY);
        if person.countdown != 0 {
            person.countdown -= 1;
        }
        return ready && person.countdown == 0;
    }
    let mut clear = false;
    let round = if low {
        true
    } else if !clear_line(world, pos, them) {
        if person.countdown <= 3 {
            person.countdown = 4;
        }
        true
    } else {
        clear = true;
        false
    };
    let to = if round {
        let way = ((toward + 0x400) & 0x7ff)
            + if wings.count != 0 {
                CLOSE_ROUND
            } else {
                -CLOSE_ROUND
            };
        along(them.pos, way & 0x7ff, far)
    } else {
        along(them.pos, toward, -far)
    };
    head_to(world, person, motion, wings, to);
    let short = |a: u16, b: u16| (a as i16 as i32 - b as i16 as i32).abs() >= CLOSE_NEAR;
    let mut ready = false;
    if short(to.x, pos.x) || short(to.z, pos.z) {
        let moving = them.motion.is_some_and(|motion| motion.speed != 0);
        wings.speed_to = if moving {
            CLOSE_MOVING_SPEED_TO
        } else {
            CLOSE_SPEED_TO
        };
    } else {
        ready = true;
        wings.speed_to = 0;
        motion.speed = (motion.speed as i16 >> 2) as i32;
    }
    motion.heading = toward;
    *angle = ease(*angle, toward, CLOSE_TURNS_BY);
    if person.countdown != 0 {
        person.countdown -= 1;
    }
    ready && clear && high && person.countdown == 0
}

/// Walks the half cells of a line, from one after the first to the last
/// (`0x421f30`, `0x421ff0`), a step at a time along whichever axis is
/// behind, until `on` says to stop. Whether it came to the end.
fn walk_line(from: (u8, u8), to: (u8, u8), mut on: impl FnMut(u8, u8) -> bool) -> bool {
    let (mut x, mut z) = (from.0 as i32, from.1 as i32);
    let (ex, ez) = (to.0 as i32, to.1 as i32);
    let (dx, dz) = (ex - x, ez - z);
    let (adx, adz) = (dx.abs(), dz.abs());
    let mut along_x = if dx > 0 { (1, 0) } else { (-1, 0) };
    let mut along_z = if dz > 0 { (0, 1) } else { (0, -1) };
    if x == ex {
        along_x = along_z;
    }
    if z == ez {
        along_z = along_x;
    }
    let mut left = adz / 2 + adx / 2;
    while x != ex || z != ez {
        let (sx, sz) = if adx <= left {
            left -= adx;
            along_z
        } else {
            left += adz;
            along_x
        };
        x += sx;
        z += sz;
        if !on(x as u8, z as u8) {
            return false;
        }
    }
    true
}

/// The half cell a place is in, to an even one.
fn half_cell(at: WorldPos) -> (u8, u8) {
    ((at.x >> 8) as u8 & 0xfe, (at.z >> 8) as u8 & 0xfe)
}

/// Whether the angel has a clear line to its victim (`0x4db280`): no cell
/// on the way is blocked, or has a building other than one where the
/// victim is, and the ground is fit to stand on all along.
fn clear_line(world: &World, from: WorldPos, them: &Thing) -> bool {
    let (cx, cz) = them.pos.cell();
    let theirs = world
        .land
        .built(cx as i32, cz as i32)
        .map(|built| built.building);
    walk_line(half_cell(from), half_cell(them.pos), |x, z| {
        let (cx, cz) = ((x >> 1) as i32, (z >> 1) as i32);
        if world
            .land
            .built(cx, cz)
            .is_some_and(|built| Some(built.building) != theirs)
        {
            return false;
        }
        world
            .land
            .footing_for(Quarter::new(x, z), Slope::Any, Pass::ANY)
    })
}

/// Whether there is room for the angel to fly `0xa00` a way
/// (`0x4db420`): no building and no water on the way, and the ground fit
/// to stand on all along. (Nor a vehicle: not ported.)
fn room_ahead(world: &World, from: WorldPos, way: i32) -> bool {
    let to = along(from, way, PULL_UP_ROOM);
    walk_line(half_cell(from), half_cell(to), |x, z| {
        let (cx, cz) = ((x >> 1) as i32, (z >> 1) as i32);
        if world.land.built(cx, cz).is_some() || world.filled(cx, cz) {
            return false;
        }
        world
            .land
            .footing_for(Quarter::new(x, z), Slope::Any, Pass::ANY)
    })
}

/// The cells about a victim, in half cells, that the angel scatters
/// people from.
const SCATTERED: [(u8, u8); 9] = [
    (0xfe, 2),
    (0, 2),
    (2, 2),
    (2, 0),
    (2, 0xfe),
    (0, 0xfe),
    (0xfe, 0xfe),
    (0xfe, 0),
    (0, 0),
];
/// How far either side of the way from the angel to its victim they run.
const SCATTER_SPREAD: u32 = 0x38e;

/// Scatters the people of other tribes about the angel's victim
/// (`0x4db5e0`): in the victim's cell and the 8 about it (from the one
/// before along x and after along z, on round), each that is not a
/// shaman or an angel goes into state 26 again or anew, unless past
/// saving, and runs off up to `0x1c7` either side of the way from the
/// angel to the victim (a draw, `% 0x38e`, drawn first).
fn scatter(world: &mut World, thing: &Thing, them: &Thing) {
    let (x, z) = half_cell(them.pos);
    let (dx, dz) = thing.pos.delta_to(them.pos);
    let toward = bearing(dx, dz) & 0x7ff;
    for (ox, oz) in SCATTERED {
        let (hx, hz) = (x.wrapping_add(ox), z.wrapping_add(oz));
        let there: Vec<ThingId> = world
            .things
            .in_cell((hx >> 1) as usize, (hz >> 1) as usize)
            .collect();
        for other in there {
            let Some(mut other) = world.things.get(other).cloned() else {
                continue;
            };
            let (ThingClass::Person(kind), Some(person)) = (other.class, other.person) else {
                continue;
            };
            if other.tribe == thing.tribe
                || matches!(kind, PersonKind::Shaman | PersonKind::AngelOfDeath)
            {
                continue;
            }
            let draw = world.random.next();
            if !crate::people::past_saving(person.state) {
                crate::people::enter(world, &mut other, State::STUNG);
            }
            crate::routes::give_up(&mut world.routes, &mut other);
            if let Some(motion) = other.motion.as_mut() {
                let off = (draw % SCATTER_SPREAD) as i32 - (SCATTER_SPREAD / 2) as i32;
                motion.aim = Aim::Facing((off + toward) & 0x7ff);
                motion.re_aim = true;
            }
            world.things.put_back(other);
        }
    }
}

/// Takes a victim in the angel's claws (in `0x4db980`): the victim
/// knows its angel, and unless past saving goes into state 40.
fn take(world: &mut World, angel: ThingId, id: ThingId) {
    let Some(mut them) = world.things.get(id).cloned() else {
        return;
    };
    let Some(person) = them.person.as_mut() else {
        return;
    };
    person.target = Some(angel);
    if !crate::people::past_saving(person.state) {
        crate::people::enter(world, &mut them, State::CARRIED);
    }
    world.things.put_back(them);
}

/// How hard the angel throws its victim along the way it faces, and how
/// fast up.
const THROW: i32 = 400;
const THROW_UP: i32 = 0x8a;

/// The angel throws its victim (`0x4e0a30`): off its feet, flung `400`
/// the way the angel faces and `0x8a` up, it loses all its life (half,
/// or as the level says, in a bloodlust), the angel's tribe being its
/// killer. Whether it counts as one the angel killed (a ghost does not).
fn throw(world: &mut World, thing: &Thing, id: ThingId) -> bool {
    let halvings = world.rules.bloodlust_health;
    let Some(them) = world.things.get_mut(id) else {
        return false;
    };
    let (Some(person), Some(motion)) = (them.person.as_mut(), them.motion.as_mut()) else {
        return false;
    };
    motion.airborne = true;
    motion.thrown = true;
    motion.lost_footing = true;
    fling(motion, THROW, thing.angle);
    motion.velocity[1] = THROW_UP;
    let kills = !person.ghost;
    let lost = if person.bloodlust != 0 {
        person.life >> halvings
    } else {
        person.life
    };
    person.life -= lost;
    if them.tribe.is_some() && thing.tribe.is_some() {
        person.killer = thing.tribe;
    }
    crate::fights::pose(them);
    kills
}

/// A turn of one in the angel's claws (state 40, `0x4e0760`). Once
/// thrown, or with the angel gone, it is let go, knocked off its feet,
/// and burns. (A ghost is gone instead: not ported.)
pub(crate) fn carried(world: &World, thing: &mut Thing) -> Option<State> {
    let person = thing.person?;
    let angel = person.target.and_then(|id| world.things.get(id));
    if person.stage == 0 && angel.is_some() {
        return None;
    }
    if let Some(motion) = thing.motion.as_mut() {
        motion.held = false;
        motion.knocked = true;
    }
    Some(State::BURNING)
}

/// After it has flown, the angel carries its victim at its mouth (see
/// [`mouth`]), `0x2e` below it but not below the ground, and blood shows
/// there (effect model 39, unless the game says not).
fn hold_in_mouth(world: &mut World, thing: &Thing, figure: ThingId, attack: &Attack) {
    if attack.carries.is_none() && !attack.bleeds {
        return;
    }
    let Some(shown) = world.things.get(figure) else {
        return;
    };
    let Some(look) = shown.figure else {
        return;
    };
    let (at, height) = mouth(&world.rules, shown, &look);
    let height = height.wrapping_sub(CARRIED_BELOW);
    if let Some(id) = attack.carries {
        let ground = world.land.height_at(at);
        world.things.move_to(id, at);
        if let Some(them) = world.things.get_mut(id) {
            them.height = height.max(ground);
        }
    }
    // (No blood in a game of several players.)
    if attack.bleeds
        && !world.several_players
        && let Some(blood) =
            world
                .things
                .make(ThingClass::Marker(7, effect::BLOOD), thing.tribe, at)
    {
        blood.height = height;
        blood.effect = Some(Effect::Passing { life: BLOOD_LIFE });
    }
}

/// Gives the blood a level puts down, outside any trigger, the time it
/// is there, as any set up has.
pub(crate) fn blood_loaded(world: &mut World) {
    let held: Vec<ThingId> = world
        .things
        .iter()
        .filter_map(|thing| thing.trigger)
        .flat_map(|trigger| trigger.links.into_iter().flatten())
        .collect();
    let blood: Vec<ThingId> = world
        .things
        .iter()
        .filter(|thing| thing.class == ThingClass::Marker(7, effect::BLOOD))
        .map(|thing| thing.id)
        .filter(|id| !held.contains(id))
        .collect();
    for id in blood {
        if let Some(thing) = world.things.get_mut(id) {
            thing.effect = Some(Effect::Passing { life: BLOOD_LIFE });
        }
    }
}

/// The height of what stands highest in the cell a place is in
/// (`0x44e860`): the ground's, and half the height of the model of the
/// building standing there, or else of the first of the cell's scenery
/// that is not low (flag `0x10000` of its model clear).
fn top(world: &World, at: WorldPos) -> i16 {
    let ground = world.land.height_at(at);
    let (cx, cz) = at.cell();
    let standing = match world.land.built(cx as i32, cz as i32) {
        Some(built) => world.things.get(built.building),
        None => world
            .things
            .in_cell(cx, cz)
            .filter_map(|id| world.things.get(id))
            .find(|thing| match thing.class {
                ThingClass::Scenery(kind) => world.rules.scenery_flags(kind) & scenery::LOW == 0,
                _ => false,
            }),
    };
    let Some(model) = standing.and_then(model_record) else {
        return ground;
    };
    ground + world.rules.model_height(model) / 2
}

/// The model that shows a building or a piece of scenery (`0x33`).
fn model_record(thing: &Thing) -> Option<usize> {
    let tribe = thing.tribe.map_or(0, |tribe| tribe.index());
    Some(match thing.class {
        ThingClass::Building(kind) => kind.model(tribe, thing.look),
        ThingClass::Scenery(kind) => match kind {
            SceneryKind::Tree(species) => 13 + species as usize,
            // The look of one an angel hatches from does not move.
            SceneryKind::StoneHead if thing.head.is_some_and(|head| head.kind == 5) => 0x9d,
            SceneryKind::StoneHead => 45,
            SceneryKind::ReincarnationPillar => 30,
            SceneryKind::Decoration(model) => model as usize,
            _ => return None,
        },
        _ => return None,
    })
}

/// Turns one angle towards another by no more than a step
/// (`0x4e6c80`). The angles are kept as the original keeps them, as
/// shorts: one it reaches is kept as it was given, even below zero.
pub(crate) fn ease(from: i32, to: i32, by: i16) -> i32 {
    let (from, to, by) = (from as i16 as i32, to as i16 as i32, by as i32);
    let mut apart = to - from;
    let mut size = apart.abs();
    if size > 0x400 {
        size = 0x800 - size;
    }
    let mut way = 0;
    if apart != 0 {
        if apart.abs() > 0x400 {
            apart += if apart >= 0 { -0x800 } else { 0x800 };
        }
        way = if apart < 0 { -1 } else { 1 };
    }
    if by < size as i16 as i32 {
        (way * by + from) & 0x7ff
    } else {
        to
    }
}

/// Which way one angle lies from another (`0x4e9ba0`): 1, -1, or 0 when
/// they are the same.
pub(crate) fn side(from: i32, to: i32) -> i32 {
    let mut apart = from as i16 as i32 - to as i16 as i32;
    if apart == 0 {
        return 0;
    }
    if apart.abs() > 0x400 {
        apart += if apart >= 0 { -0x800 } else { 0x800 };
    }
    if apart < 0 { -1 } else { 1 }
}

/// How far apart two angles are, the shorter way (`0x4e9b70`).
pub(crate) fn apart(a: i32, b: i32) -> i32 {
    let size = (a as i16 as i32 - b as i16 as i32).abs();
    if size > 0x400 { 0x800 - size } else { size }
}

/// The angle's flight (`0x4ddb30`). What it does first goes by how it
/// flies:
///
/// * 0: it holds the way it faces.
/// * 1 and 5: it holds the way it faces and makes for speed 8. Every 8 to
///   23 turns (`& 0xf` and 8, the third draw) it makes for a height `0x83`
///   above what stands highest where it is and up to 31 more (the
///   second, `& 0x1f`); in mode 1 it first aims a new way (the first,
///   `& 0x7ff`).
/// * 2 and 3: it climbs or sinks at the rate that brings it to the
///   height it makes for as it comes to its waypoint.
/// * 4: it rolls while it turns.
/// * 7: it does not move.
/// * 8: it spins by its count of `0x1c`.
///
/// It then comes up to the speed it makes for by 38 32nds (from 4 at
/// least), or down by 30 32nds. Moving, it heads for its aim, turns
/// towards that by `0x38` (`0x70` swooping) unless it holds the way it
/// faces, and flies at its speed along the ground, keeping what it rose
/// or sank last turn, no more than 192 along each axis and 256 up or
/// down. It climbs or sinks towards the height it makes for at no more
/// than its climb (halved within twice that, and again within it), and
/// keeps 100 above what stands where it is (the ground swooping), coming
/// up by `0x40` a turn; it is on the ground if it would go below it.
///
/// The figure that shows it goes where it is and faces as it faces. It
/// swoops in mode 3, and otherwise flies. Speeding up to its speed it
/// tilts forward the more the further it is short of that (at most
/// `0x1c7`, by `0x2d` a turn); hovering at stage 9 it tilts `0x700`
/// (by `0x22`), and otherwise it tilts back by 1 a turn. Turning in mode
/// 4 it rolls `0xaa` the way it turns, facing more than a quarter turn
/// from where it heads it rolls a third of that (at most `0x155`) the way
/// it faces, and otherwise it rolls back, by `0x38` a turn.
///
/// Thrown (flag `0x2000` of `0x0c`, `0x4e9530`), it first moves as it
/// was thrown, no more than 80 along each axis and 16 up or down, and
/// falls 32 faster. Off its feet (`0x80000`) it does not steer: it slows
/// by 8 along each axis and moves so, nothing up or down, until it
/// stops, when it is on its feet again.
///
/// Not ported: the cells it shows the player of its own tribe.
fn fly(world: &mut World, thing: &mut Thing, figure: ThingId) {
    let (Some(person), Some(mut motion)) = (thing.person, thing.motion) else {
        return;
    };
    let Some(mut wings) = person.wings else {
        return;
    };
    let swoops = wings.mode == mode::SWOOP;
    let stooping = person.stage == 6 && wings.step == 2;
    let mut rate = wings.climb as i32;
    let mut turning = false;
    let mut turning_way = 0;
    let mut still = false;
    // The speed and the height it makes for this turn are the ones it
    // had before how it flies sets others.
    let speed_to = wings.speed_to as i32;
    let height_to = wings.height_to as i32;
    motion.facing_held = false;
    match wings.mode {
        mode::ON => motion.facing_held = true,
        mode::HOVER | mode::STAYS => {
            motion.facing_held = true;
            wings.speed_to = HOVER_SPEED;
            if wings.hover != 0 {
                wings.hover -= 1;
            } else {
                if wings.mode != mode::STAYS {
                    let way = (world.random.next() & 0x7ff) as i32;
                    thing.motion = Some(motion);
                    crate::routes::give_up(&mut world.routes, thing);
                    motion = thing.motion.unwrap_or(motion);
                    motion.aim = Aim::Facing(way);
                    motion.re_aim = true;
                }
                let more = (world.random.next() & 0x1f) as i16;
                wings.height_to = wings.above + top(world, thing.pos) + more;
                wings.hover = (world.random.next() & 0xf) as u8 + 8;
            }
        }
        mode::TO_WAYPOINT | mode::SWOOP => {
            rate = 2;
            if motion.speed != 0 {
                let turns = (crate::fights::distance(thing.pos, motion.waypoint) as i32
                    / motion.speed)
                    .max(1);
                rate = ((height_to - thing.height as i32) / turns).abs();
            }
        }
        mode::TURNING => {
            if let Aim::Facing(aim) = motion.aim
                && aim != motion.heading
            {
                turning = true;
                turning_way = side(motion.heading, aim);
            }
        }
        mode::STILL => {
            motion.facing_held = true;
            still = true;
        }
        mode::SPINNING => {
            let heading = (thing.angle + wings.count as i32 * 0x1c) & 0x7ff;
            motion.heading = heading;
            thing.angle = heading;
        }
        _ => {}
    }
    if !still {
        let (speed, to) = (motion.speed, speed_to);
        if speed != to {
            motion.speed = if to <= speed {
                (speed * SLOWS / 32).max(to)
            } else if speed >= LEAST_SPEED {
                (speed * SPEEDS / 32).min(to)
            } else {
                LEAST_SPEED
            };
        }
        let (mut x, mut z, mut height) =
            (thing.pos.x as i32, thing.pos.z as i32, thing.height as i32);
        if motion.thrown {
            // Thrown, it goes as it was thrown, and falls (`0x4e9530`).
            motion.thrown = false;
            let [vx, vy, vz] = &mut motion.velocity;
            *vx = (*vx).clamp(-THROWN_ALONG, THROWN_ALONG);
            *vz = (*vz).clamp(-THROWN_ALONG, THROWN_ALONG);
            *vy = (*vy).clamp(-THROWN_UP, THROWN_UP);
            x += *vx;
            z += *vz;
            height += *vy;
            *vy -= FALLS;
            let at = WorldPos::new(x as u16, z as u16);
            height = height.max(world.land.height_at(at) as i32);
        }
        if motion.lost_footing {
            // Off its feet it drifts on, slowing, until it stops.
            let [vx, vy, vz] = &mut motion.velocity;
            *vy = 0;
            let slow = |v: i32| {
                if v.abs() < DRIFT_SLOWS {
                    0
                } else {
                    v - DRIFT_SLOWS * v.signum()
                }
            };
            *vx = slow(*vx);
            *vz = slow(*vz);
            let (along, up) = if wings.mode == mode::SPINNING {
                (MOST_ALONG, MOST_UP)
            } else {
                (THROWN_ALONG, THROWN_UP)
            };
            *vx = (*vx).clamp(-along, along);
            *vz = (*vz).clamp(-along, along);
            *vy = (*vy).clamp(-up, up);
            if *vx != 0 || *vz != 0 {
                x += *vx;
                z += *vz;
            } else {
                motion.lost_footing = false;
            }
        } else if motion.speed != 0 {
            let heading = match motion.aim {
                Aim::Facing(heading) => heading,
                Aim::Point(to) => {
                    let (dx, dz) = thing.pos.delta_to(to);
                    bearing(dx, dz) & 0x7ff
                }
            };
            motion.heading = heading;
            if !motion.facing_held {
                let to = if motion.faces_backwards {
                    (heading + 0x400) & 0x7ff
                } else {
                    heading
                };
                let by = if swoops { SWOOP_TURNS_BY } else { TURNS };
                thing.angle = ease(thing.angle, to, by as i16);
            }
            let [vx, vy, vz] = &mut motion.velocity;
            *vx = 0;
            *vz = 0;
            *vy = (*vy).max(0);
            *vx += ((sine(heading) * motion.speed) >> 16) as i16 as i32;
            *vz += ((cosine(heading) * motion.speed) >> 16) as i16 as i32;
            *vx = (*vx).clamp(-MOST_ALONG, MOST_ALONG);
            *vz = (*vz).clamp(-MOST_ALONG, MOST_ALONG);
            *vy = (*vy).clamp(-MOST_UP, MOST_UP);
            x += *vx;
            height += *vy;
            z += *vz;
        }
        let off = height_to - height;
        if off.abs() <= rate * 2 {
            rate /= 2;
        }
        if off.abs() <= rate {
            rate /= 2;
        }
        let by = off.abs().min(rate);
        height += if off <= 0 { -by } else { by };
        let at = WorldPos::new(x as u16, z as u16);
        let ground = world.land.height_at(at) as i32;
        let clears = if swoops || stooping {
            ground
        } else {
            top(world, at) as i32
        } + CLEARS as i32;
        if height <= clears {
            height = if clears - height >= CLEARS_BY as i32 {
                height + CLEARS_BY as i32
            } else {
                clears
            };
        }
        if height <= ground {
            motion.airborne = false;
            height = ground;
        } else {
            motion.airborne = true;
        }
        thing.pos = at;
        thing.height = height as i16;
    }
    // The figure that shows it.
    let wanted = if person.stage != 7 && person.stage != 8 && (swoops || stooping) {
        SWOOPING
    } else {
        FLYING
    };
    let backwards = motion.facing_held || motion.faces_backwards;
    let (mut tilt_to, mut tilts) = (0, 1);
    if !backwards && !swoops && !stooping && motion.speed < wings.speed_to as i32 {
        let speed_to = wings.speed_to as i32;
        let short = if motion.speed > speed_to / 3 {
            speed_to - motion.speed
        } else {
            100
        };
        tilt_to = short.clamp(0, 100) * MOST_TILT / 100;
        tilts = TILTS;
    }
    if person.stage == 9 && wings.step == step::HOVER {
        tilt_to = HOVER_TILT as i32;
        tilts = HOVER_TILTS;
    }
    let mut roll_to = 0;
    if (!backwards && !swoops) || turning {
        let (mut size, mut way) = (TURNING_ROLL, turning_way);
        if !turning {
            size = apart(thing.angle, motion.heading);
            way = 0;
            if size > 0x200 {
                size /= 3;
                way = side(thing.angle, motion.heading);
            }
        }
        roll_to = size.min(MOST_ROLL) * way;
    }
    let (pos, height, angle) = (thing.pos, thing.height, thing.angle);
    world.things.move_to(figure, pos);
    if let Some(shown) = world.things.get_mut(figure) {
        shown.height = height;
        shown.angle = angle;
        if let Some(figure) = shown.figure.as_mut() {
            morph(figure, wanted);
            figure.tilt = ease(figure.tilt, tilt_to, tilts);
            figure.roll = ease(figure.roll, roll_to, ROLLS);
        }
    }
    thing.person = Some(Person {
        wings: Some(wings),
        ..person
    });
    thing.motion = Some(motion);
}

/// Has the figure change to another model (`0x4de440`): to swoop it
/// counts up 5 turns first, and back down again to fly.
fn morph(figure: &mut Figure, wanted: i16) {
    if figure.model != wanted {
        figure.wanted = wanted;
    }
    if figure.wanted == figure.model {
        return;
    }
    let changes = match figure.wanted {
        SWOOPING if figure.morph >= SWOOP_TURNS => true,
        SWOOPING => {
            figure.morph += 1;
            false
        }
        FLYING if figure.morph <= 0 => true,
        FLYING => {
            figure.morph -= 1;
            false
        }
        _ => true,
    };
    if changes {
        figure.model = figure.wanted;
    }
}
