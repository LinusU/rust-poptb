//! Convert (effect model 73, state 60; set up at `0x5122e0`, turn at
//! `0x512350`): for as long as it keeps finding wild men round where it
//! was cast it turns them, one at a time, into braves of its tribe, and
//! sparkles all the while.

use pop_world::thing::effect;
use pop_world::{Effect, PersonKind, State, Thing, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::census;
use crate::melee::distance_squared;
use crate::queue::moved;

/// How many turns it waits for the next wild man after the last, or
/// after it is cast; a computer player's waits longer after it is cast.
const WAITS: i16 = 0x12;
const COMPUTER_WAITS: i16 = 0x16;
/// How many cells round its own it looks, and a computer player's.
const REACH: i32 = 2;
const COMPUTER_REACH: i32 = 3;
/// A tribe with more people than this converts no one.
const MOST_PEOPLE: i32 = 199;
/// How many sparkles it makes a turn, how far out, how far below the
/// ground, and how long each lasts at least (plus a draw of up to 3).
const SPARKLES: usize = 4;
const SPARKLE_OUT: i32 = 0x500;
const SPARKLE_BELOW: i16 = 0x18;
const SPARKLE_FOR: i16 = 4;
/// How long the halo over one just converted lasts.
const HALO_FOR: i16 = 8;
/// The stage a wild man at sea it reaches is put in.
const AT_SEA: u8 = 3;

/// Makes a Convert where the spell comes down, heard as it is (sound
/// `0xb4`; what the original then does to its channel, `0x48a810`, is
/// not followed).
pub fn make(world: &mut World, tribe: Tribe, at: WorldPos, height: i16) {
    let turns = waits(world, tribe);
    let ground = world.land.height_at(at);
    let Some(thing) = world
        .things
        .make(ThingClass::Marker(7, effect::CONVERT), Some(tribe), at)
    else {
        return;
    };
    thing.height = height.max(ground);
    thing.effect = Some(Effect::Converting { turns });
    crate::sounds::at(world, at, CAST_SOUND);
}

/// The sound of Convert as it is cast.
const CAST_SOUND: u16 = 0xb4;

fn computer(world: &World, tribe: Tribe) -> bool {
    world.tribes[tribe.index()].player == 1
}

fn waits(world: &World, tribe: Tribe) -> i16 {
    if computer(world, tribe) {
        COMPUTER_WAITS
    } else {
        WAITS
    }
}

/// A turn of Convert (`0x512350`). Its turns go down. Every eighth turn
/// of its own, if its tribe has no more than 199 people, it looks through
/// the cells within two of its own (three for a computer player), row by
/// row, for the nearest wild man standing in a cell that is not all sea;
/// one in such a cell is put to roaming in stage 3 instead. With one, it
/// waits 18 turns again, even for a computer player, and converts him. With no turns left it
/// goes; otherwise it makes four sparkles, each `0x500` from the middle
/// of its cell a drawn way.
///
/// The original also stops at once, converting no one, with bit `0x40`
/// of the tribe's byte at `0x941`, which nothing seen sets; and a cell
/// with flag 4 is never taken for the sea.
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Converting { mut turns }) = thing.effect else {
        return;
    };
    let (at, age) = (thing.pos, thing.age);
    let Some(tribe) = thing.tribe else {
        return;
    };
    if turns != 0 {
        turns -= 1;
    }
    if census::everyone(world, tribe) <= MOST_PEOPLE && age & 7 == 0 {
        let reach = if computer(world, tribe) {
            COMPUTER_REACH
        } else {
            REACH
        };
        if let Some(wild) = nearest(world, at, reach) {
            turns = WAITS;
            convert(world, wild, tribe);
        }
    }
    if turns == 0 {
        world.things.remove(id);
        return;
    }
    if let Some(Thing { effect, .. }) = world.things.get_mut(id) {
        *effect = Some(Effect::Converting { turns });
    }
    let middle = WorldPos::new((at.x & 0xfe00) + 0x100, (at.z & 0xfe00) + 0x100);
    for _ in 0..SPARKLES {
        let way = (world.random.next() & 0x7ff) as i32;
        let spot = moved(middle, way, SPARKLE_OUT);
        let ground = world.land.height_at(spot);
        let Some(spark) =
            world
                .things
                .make(ThingClass::Marker(7, effect::SPARK), Some(tribe), spot)
        else {
            continue;
        };
        let spark = spark.id;
        let life = (world.random.next() & 3) as i16 + SPARKLE_FOR;
        if let Some(spark) = world.things.get_mut(spark) {
            spark.height = ground - SPARKLE_BELOW;
            spark.effect = Some(Effect::Passing { life });
        }
    }
}

/// The nearest wild man within `reach` cells, looking through the cells
/// row by row and each from the one that came last; on the way a wild
/// man in a cell that is not land all over is set roaming (stage 3).
fn nearest(world: &mut World, at: WorldPos, reach: i32) -> Option<ThingId> {
    let (cx, cz) = ((at.x >> 9) as i32, (at.z >> 9) as i32);
    let mut best: Option<(i32, ThingId)> = None;
    for dz in -reach..=reach {
        for dx in -reach..=reach {
            let (x, z) = ((cx + dx).rem_euclid(128), (cz + dz).rem_euclid(128));
            let here: Vec<ThingId> = world.things.in_cell(x as usize, z as usize).collect();
            for other in here {
                let Some(mut wild) = world.things.get(other).cloned() else {
                    continue;
                };
                if wild.class != ThingClass::Person(PersonKind::Wild) {
                    continue;
                }
                let (wx, wz) = ((wild.pos.x >> 9) as i32, (wild.pos.z >> 9) as i32);
                let at_sea = world.land.built(wx, wz).is_none() && !world.land.is_all_land(wx, wz);
                if !at_sea {
                    let apart = distance_squared(at, wild.pos);
                    if best.is_none_or(|(least, _)| apart < least) {
                        best = Some((apart, other));
                    }
                    continue;
                }
                let Some(person) = wild.person else {
                    continue;
                };
                if person.state != State::ROAMING {
                    if !crate::people::past_saving(person.state) {
                        crate::people::enter(world, &mut wild, State::ROAMING);
                    }
                    let person = wild.person.as_mut().expect("a person");
                    person.stage = AT_SEA;
                    person.entered = true;
                }
                let person = wild.person.as_mut().expect("a person");
                if person.stage != AT_SEA {
                    person.stage = AT_SEA;
                    person.entered = true;
                }
                world.things.put_back(wild);
            }
        }
    }
    best.map(|(_, id)| id)
}

/// Converts a wild man (`0x4d7fd0`): a brave of the tribe takes his place,
/// facing his way, with a halo over it (model 58, of no tribe), heard as
/// it is made (sound 5), and he is gone. The brave walks back towards its tribe the first time it
/// looks for something to do.
///
/// One the level's script spared does not send the brave back. (The
/// original also notes where it happened for the interface.)
pub(crate) fn convert(world: &mut World, wild: ThingId, tribe: Tribe) {
    let Some(man) = world.things.get(wild) else {
        return;
    };
    let (at, angle) = (man.pos, man.angle);
    let spared = man.person.is_some_and(|person| person.spared);
    let Some(brave) = crate::people::make(world, PersonKind::Brave, tribe, at, angle) else {
        return;
    };
    if let Some(person) = world.things.get_mut(brave).and_then(|b| b.person.as_mut()) {
        person.go_back = !spared;
    }
    if halo(world, None, at, Some(brave)) {
        crate::sounds::at(world, at, CONVERTED);
    }
    world.things.remove(wild);
    world.wild_men = (world.wild_men - 1).max(0);
}

/// The sound of one converted, as its halo is made.
pub(crate) const CONVERTED: u16 = 5;

/// Makes a halo (model 58) on the ground, over one or nobody. Whether it
/// was made.
pub(crate) fn halo(
    world: &mut World,
    tribe: Option<Tribe>,
    at: WorldPos,
    over: Option<ThingId>,
) -> bool {
    let ground = world.land.height_at(at);
    if let Some(halo) = world
        .things
        .make(ThingClass::Marker(7, effect::HALO), tribe, at)
    {
        halo.height = ground;
        halo.effect = Some(Effect::Halo {
            turns: HALO_FOR,
            over,
        });
        return true;
    }
    false
}

/// A turn of the halo over one just converted (`0x5138b0`, state 45): it
/// counts down to going, and goes along with the one it is over, on the
/// ground there.
pub fn halo_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(Effect::Halo { mut turns, over }) = thing.effect else {
        return;
    };
    if turns >= 0 {
        turns -= 1;
        if turns <= 0 {
            world.things.remove(id);
            return;
        }
    }
    thing.effect = Some(Effect::Halo { turns, over });
    let Some(to) = over
        .and_then(|over| world.things.get(over))
        .map(|over| over.pos)
    else {
        return;
    };
    world.things.move_to(id, to);
    let ground = world.land.height_at(to);
    if let Some(thing) = world.things.get_mut(id) {
        thing.height = ground;
    }
}

/// A turn of a wild man being won over (state 32, `0x4d9420`; nothing in
/// the original puts him in it): every fourth turn he counts down and
/// turns `0xaa` one way or the other by whether the count is odd, and at
/// 0 he is to be converted to the tribe winning him (`0x85`) as the
/// spell converts one, heard as the brave is made (sound 5). (The original also
/// has the brave take after whoever won him, `0x89`, with `0x43b180`: not
/// followed.)
pub(crate) fn won_over(thing: &mut pop_world::Thing) -> Option<Tribe> {
    if thing.age & 3 != 0 {
        return None;
    }
    let person = thing.person.as_mut()?;
    person.countdown -= 1;
    let turn: i32 = if person.countdown & 1 == 0 {
        -0xaa
    } else {
        0xaa
    };
    thing.angle = (thing.angle + turn) & 0x7ff;
    if person.countdown <= 0 {
        person.won_by
    } else {
        None
    }
}
