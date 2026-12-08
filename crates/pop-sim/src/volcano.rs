//! Volcano (effect model 15, state 16; set up in `0x509c10`, turn at
//! `0x50e060`): it rumbles for 80 turns, then raises a cone with a crater
//! round where it was cast over the next 59, throwing up rocks and fire,
//! and lies quiet for its last 20.

use pop_world::thing::effect;
use pop_world::{Effect, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::effects::{scorch_within, shake_within};
use crate::motion::{cosine, sine};

/// How many turns a volcano lasts; how many it rumbles first, and how
/// many after that it works for.
const VOLCANO_TURNS: i16 = 0xa0;
const RUMBLES: i16 = 0x50;
const WORKS: i16 = 0x3c;
/// How many grid points across its cone is, and how far out it reaches;
/// where its rim is highest, and how far in its crater begins.
const CONE_POINTS: u8 = 14;
const CONE_REACH: i32 = 0xa00;
const RIM: i32 = 0x500;
const CRATER: i32 = 0x280;
const HIGHEST: i32 = 0x400;
/// On which of the turns it works its mouth opens: what is near it is
/// scorched and its buildings fall, and a vent opens in it.
const OPENS: i16 = 0x1e;
/// How many cells round its own its opening reaches, in half cells.
const OPENING: u8 = 6;
/// How much hotter its own cell gets a turn once it is open, and the
/// cells round it as they are raised; how high those are raised, by
/// `0x3b0` over 30 turns.
const MOUTH_HEATS_BY: u32 = 10;
const RING_HEATS_BY: u32 = 0x10;
const RING_RISE: i32 = 0x3b0;
/// On which of the turns it works it throws a rock, and how near.
const ROCKS_FROM: i16 = 25;
const ROCKS_UNTIL: i16 = 50;
const ROCKS_NEAREST: i32 = 0x600;
/// How far round it the land is set up again every turn it works, and
/// jolted.
const REACH: i32 = 7;

/// Makes a volcano where the spell comes down: it notes its half cell,
/// rounded down to a grid point (`0x72`, `0x404c50`).
pub fn make(world: &mut World, tribe: Tribe, at: WorldPos, height: i16) {
    let ground = world.land.height_at(at);
    let Some(thing) = world
        .things
        .make(ThingClass::Marker(7, effect::VOLCANO), Some(tribe), at)
    else {
        return;
    };
    thing.height = height.max(ground);
    thing.effect = Some(Effect::Volcano {
        turns: VOLCANO_TURNS,
    });
}

/// Where something thrown `far` from a place the way `way` comes down
/// (`0x4e6a70`).
fn thrown(at: WorldPos, way: i32, far: i32) -> WorldPos {
    let far = far as i16 as i32;
    if far == 0 {
        return at;
    }
    at.offset(
        (sine(way & 0x7ff) * far) >> 16,
        (cosine(way & 0x7ff) * far) >> 16,
    )
}

/// The half cell a place is in, rounded down to a grid point.
fn half_cells(at: WorldPos) -> (u8, u8) {
    (((at.x >> 8) as u8) & 0xfe, ((at.z >> 8) as u8) & 0xfe)
}

/// The cell of a half cell.
fn cell((x, z): (u8, u8)) -> (i32, i32) {
    ((x >> 1) as i32, (z >> 1) as i32)
}

/// How far apart two half cells are, in units, the short way round
/// (`0x450370`).
fn apart(a: (u8, u8), b: (u8, u8)) -> i32 {
    let short = |a: u8, b: u8| {
        let way = (b as i32 - a as i32).abs();
        if way >= 0x81 { 0x100 - way } else { way }
    };
    let (dx, dz) = (short(a.0, b.0) * 0x100, short(a.1, b.1) * 0x100);
    crate::fights::square_root((dx * dx + dz * dz) as u32) as i32
}

/// A turn of a volcano (`0x50e060`). Its turns go down; at 0 it is
/// removed. For its first 80 it only rumbles, and in its last 20 it does
/// nothing; in between, on the `n`th turn it works (1 to 59):
///
/// * Each grid point of the 14 by 14 round its half cell (from 7 before
///   it) within `0xa00` of it (`0x450370`) is brought nearer the cone's
///   height there by the difference over `60 - n`, rounded towards 0, and
///   kept within 0 and `0x400`, written straight into the height map.
///   From `0x500` out the cone falls straight from `0x400` to 0 at
///   `0xa00`, and a point is only ever raised to it; within `0x500` it
///   is `0x400` times the cosine of the way in from `0x500` (a quarter
///   turn at `0x280`), and 1 nearer than that, and a point is raised or
///   lowered to it.
/// * From the 25th turn to the 50th it throws a rock (see
///   [`crate::rocks::make`]) `0x600` and twice a draw `& 0x1ff` away, the
///   way of the next draw, at its own height.
/// * What else it throws up: not yet ported.
/// * On the 30th turn, each person in the cells within 3 of its own (but
///   the shaman of its tribe) is scorched, and each building there falls
///   (state 3, stage 1; not ported, there being none).
/// * From the 30th turn on its own cell gets 10 hotter, held, and each
///   of the eight round it, and then its own, that is lower than `0x3b0`
///   over 30 for each turn from the 30th is raised to that, and gets
///   `0x10` hotter, held.
///   On the 30th a vent opens where it is (model 34) and a model 35,
///   which is gone as it is made.
/// * The land 7 round it is set up again at the end of the turn, and
///   jolted.
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(Effect::Volcano { turns }) = thing.effect else {
        return;
    };
    let turns = turns - 1;
    if turns == 0 {
        world.things.remove(id);
        return;
    }
    thing.effect = Some(Effect::Volcano { turns });
    let (at, pos, height, tribe) = (half_cells(thing.pos), thing.pos, thing.height, thing.tribe);
    let gone = VOLCANO_TURNS - turns;
    if gone <= RUMBLES || gone >= RUMBLES + WORKS {
        return;
    }
    let working = gone - RUMBLES;

    let back = CONE_POINTS;
    for row in 0..CONE_POINTS {
        for column in 0..CONE_POINTS {
            let point = (
                at.0.wrapping_sub(back).wrapping_add(column * 2),
                at.1.wrapping_sub(back).wrapping_add(row * 2),
            );
            let far = apart(at, point);
            if far >= CONE_REACH {
                continue;
            }
            let (gx, gz) = cell(point);
            let now = world.land.height(gx, gz) as i16 as i32;
            let out = far - RIM;
            let cone = if out >= 0 {
                ((RIM - out) * HIGHEST) / RIM
            } else if -out <= CRATER {
                (cosine((-out * HIGHEST) / RIM) << 10) >> 16
            } else {
                1
            };
            let rises = if out >= 0 { now < cone } else { now != cone };
            let mut next = now;
            if rises {
                next += (cone - now) / (WORKS - working) as i32;
            }
            let next = (next as i16 as i32).clamp(0, HIGHEST);
            if next != now || rises {
                world.land.write_height(gx, gz, next as u16);
            }
        }
    }

    if (ROCKS_FROM..=ROCKS_UNTIL).contains(&working) {
        let far = (world.random.next() & 0x1ff) as i32 * 2 + ROCKS_NEAREST;
        let way = world.random.next() as i32;
        crate::rocks::make(world, thrown(pos, way, far), height);
    }

    if working == OPENS {
        let (cx, cz) = cell(at);
        let reach = (OPENING / 2) as i32;
        for dz in -reach..reach {
            for dx in -reach..reach {
                scorch_within(world, cx + dx, cz + dz, 0, tribe);
            }
        }
    }

    if working >= OPENS {
        let (cx, cz) = cell(at);
        let rise = ((working - OPENS) as i32 * RING_RISE) / 30;
        let heat = |world: &mut World, cx: i32, cz: i32, by: u32| {
            let hotter = (world.land.steepness(cx, cz) as u32 + by).min(0xff) as u8;
            world.land.hold_steepness(cx, cz, hotter);
        };
        heat(world, cx, cz, MOUTH_HEATS_BY);
        for (dx, dz) in [
            (-1, 1),
            (0, 1),
            (1, 1),
            (1, 0),
            (1, -1),
            (0, -1),
            (-1, -1),
            (-1, 0),
            (0, 0),
        ] {
            let (x, z) = (cx + dx, cz + dz);
            if (world.land.height(x, z) as i16 as i32) < rise {
                world.land.write_height(x, z, rise as u16);
                heat(world, x, z, RING_HEATS_BY);
            }
        }
        if working == OPENS {
            crate::quake::open_vent(world, tribe, pos);
            if let Some(gone) =
                world
                    .things
                    .make(ThingClass::Marker(7, effect::OPENING), tribe, pos)
            {
                let gone = gone.id;
                world.things.remove(gone);
            }
        }
    }

    let (cx, cz) = cell(at);
    world.land.set_up_later(cx, cz, REACH);
    shake_within(world, cx, cz, REACH);
}
