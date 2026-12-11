//! Volcano (effect model 15, state 16; set up in `0x509c10`, turn at
//! `0x50e060`): it rumbles for 80 turns, then raises a cone with a crater
//! round where it was cast over the next 59, throwing up rocks and fire,
//! and lies quiet for its last 20.

use pop_world::thing::{effect, shot};
use pop_world::{Effect, PersonKind, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::downfall;

use crate::effects::{
    kindling, landing_dust, left_behind, passing, shake_within, wave,
};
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
/// On which of the turns it works it throws up cinders or a bomb, and
/// how much higher a bomb starts.
const SHOTS_FROM: i16 = 35;
const SHOTS_UNTIL: i16 = 70;
const BOMB_HIGHER: i16 = 100;
/// From which of the turns it works it pours out fire (model 64), and
/// how long each lasts.
const FLOWS_FROM: i16 = 40;
const FLOWS_FOR: i16 = 8;
/// How long what lies where cinders and a bomb come down lasts, and what
/// trails a bomb.
const SCORCH_FOR: i16 = 14;
const BLAZE_FOR: i16 = 16;
const EMBER_FOR: i16 = 16;
/// A shot it throws: how fast at least, how fast it rises at least, and
/// how much less it rises every turn; how many things trail it, and how
/// much less each further back rises.
const LOB_SPEED: i16 = 0x60;
const LOB_RISE: i32 = 0x100;
const LOB_FALL: i32 = 0x20;
const TRAILING: usize = 4;
const TRAIL_FALLS: i32 = 0x10;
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
pub(crate) fn half_cells(at: WorldPos) -> (u8, u8) {
    (((at.x >> 8) as u8) & 0xfe, ((at.z >> 8) as u8) & 0xfe)
}

/// The cell of a half cell.
pub(crate) fn cell((x, z): (u8, u8)) -> (i32, i32) {
    ((x >> 1) as i32, (z >> 1) as i32)
}

/// How far apart two half cells are, in units, the short way round
/// (`0x450370`).
pub(crate) fn apart(a: (u8, u8), b: (u8, u8)) -> i32 {
    let short = |a: u8, b: u8| {
        let way = (b as i32 - a as i32).abs();
        if way >= 0x81 { 0x100 - way } else { way }
    };
    let (dx, dz) = (short(a.0, b.0) * 0x100, short(a.1, b.1) * 0x100);
    crate::fights::square_root((dx * dx + dz * dz) as u32) as i32
}

/// The sounds of a volcano rumbling, and bursting.
const RUMBLING: u16 = 0xaf;
const BURSTING: u16 = 0xb0;

/// What its mouth does as it opens to what is in a cell: each person but
/// the shaman of its tribe is scorched, and each building comes down.
fn open_over(world: &mut World, (cx, cz): (i32, i32), tribe: Option<Tribe>) {
    let (cx, cz) = (cx.rem_euclid(128) as usize, cz.rem_euclid(128) as usize);
    let there: Vec<ThingId> = world.things.in_cell(cx, cz).collect();
    for id in there {
        let Some(thing) = world.things.get_mut(id) else {
            continue;
        };
        match thing.class {
            ThingClass::Person(kind) => {
                let own_shaman = kind == PersonKind::Shaman && thing.tribe == tribe;
                if let Some(motion) = thing.motion.as_mut()
                    && !own_shaman
                {
                    motion.scorched = true;
                    // Whose it was is the tribe that made the volcano.
                    if let (Some(person), Some(_), Some(made)) =
                        (thing.person.as_mut(), thing.tribe, tribe)
                    {
                        person.killer = Some(made);
                    }
                }
            }
            ThingClass::Building(_)
                if thing.building.is_some_and(|record| record.coming_down.is_none()) =>
            {
                downfall::come_down(world, id, downfall::OFF_ITS_GROUND);
            }
            _ => {}
        }
    }
}

/// A turn of a volcano (`0x50e060`). Its turns go down; at 0 it is
/// removed. It rumbles (sound `0xaf`, while it is not sounding; the
/// player's view shakes, most half way through: see
/// [`crate::effects::rumble`]), and on its 80th turn it is heard bursting (sound `0xb0`).
/// For its first 80 it only rumbles, and in its last 20 it does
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
/// * From the 35th turn to the 70th it throws up, `2 * (r & 0x7f)` away
///   the way of the next draw, by a third draw `& 7`: for 2 or 3 a bomb
///   (shot model 8) 100 higher than itself; for 0 or 1, as many cinders
///   (shot model 7) as a fourth draw `& 7`. See [`lob`].
/// * From the 40th turn on it pours out fire (model 64), two draws away
///   as for the shots, on the ground, for 8 turns.
/// * On the 30th turn, each person in the cells 3 back to 2 on from its
///   own (but the shaman of its tribe) is scorched, and each building
///   there comes down as one off its ground does. Nothing else there is
///   touched: its trees are not set alight.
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
    let heard = thing.clone();
    crate::sounds::going_on(world, &heard, RUMBLING, 2);
    let by = crate::effects::rumble(turns, VOLCANO_TURNS as i32, 0x80);
    crate::effects::shake_view(world, by);
    let gone = VOLCANO_TURNS - turns;
    if gone == RUMBLES {
        crate::sounds::at(world, pos, BURSTING);
    }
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

    if (SHOTS_FROM..=SHOTS_UNTIL).contains(&working) {
        let far = (world.random.next() & 0x7f) as i32 * 2;
        let way = world.random.next() as i32;
        let to = thrown(pos, way, far);
        let what = world.random.next() & 7;
        if (2..=3).contains(&what) {
            if let Some(bomb) = lob(world, shot::BOMB, tribe, to, height) {
                bomb.height += BOMB_HIGHER;
            }
        } else if what < 2 {
            for _ in 0..world.random.next() & 7 {
                lob(world, shot::CINDER, tribe, to, height);
            }
        }
    }

    if working >= FLOWS_FROM {
        let far = (world.random.next() & 0x7f) as i32 * 2;
        let way = world.random.next() as i32;
        let to = thrown(pos, way, far);
        passing(world, effect::SHIMMER, tribe, (to, height), FLOWS_FOR, true);
    }

    if working == OPENS {
        let (cx, cz) = cell(at);
        let reach = (OPENING / 2) as i32;
        for dz in -reach..reach {
            for dx in -reach..reach {
                open_over(world, (cx + dx, cz + dz), tribe);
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

/// Throws up a shot (model 7 or 8, set up at `0x4bc500`) from a place, at
/// a height: three draws give how fast it goes, `0x60` and `& 0x7f`, the
/// way, `& 0x7ff`, and how fast it rises, `0x100` and `& 0x7f`. It is
/// heard as it goes (sound `0xbc`).
fn lob(
    world: &mut World,
    model: u8,
    tribe: Option<Tribe>,
    at: WorldPos,
    height: i16,
) -> Option<&mut pop_world::Thing> {
    let speed = (world.random.next() & 0x7f) as i16 + LOB_SPEED;
    let way = (world.random.next() & 0x7ff) as i32;
    let rise = (world.random.next() & 0x7f) as i32 + LOB_RISE;
    let thing = world.things.make(ThingClass::Marker(8, model), tribe, at)?;
    thing.height = height;
    thing.effect = Some(Effect::Lobbed {
        speed,
        velocity: [
            (sine(way) * speed as i32) >> 16,
            rise,
            (cosine(way) * speed as i32) >> 16,
        ],
        stage: 0,
    });
    let id = thing.id;
    crate::sounds::at(world, at, LOBBED);
    world.things.get_mut(id)
}

/// The sound of a shot a volcano throws up.
const LOBBED: u16 = 0xbc;

/// A turn of a shot a volcano threw (`0x4bc660`): it moves by its
/// velocity, rising by less every turn, until it is under the ground,
/// where it is put on the ground and comes down. On the turn after it
/// is gone.
///
/// Where it comes down it makes, of Blue: kindling; debris (cinders) or
/// an ember (a bomb), for 16 turns; a wave as a Blast's, of its own
/// tribe; and a scorch (cinders, 14 turns) or a blaze (a bomb, 16), on
/// the ground. Until then it leaves four things behind it: each half its
/// velocity further back along x and z, and higher by half its fall,
/// and by `0x10` less each further back. Cinders leave debris that fades
/// at once, a bomb embers that are gone on their first turn.
pub fn lob_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Lobbed {
        speed,
        mut velocity,
        stage,
    }) = thing.effect
    else {
        return;
    };
    if stage >= 2 {
        world.things.remove(id);
        return;
    }
    let (tribe, model) = (
        thing.tribe,
        match thing.class {
            ThingClass::Marker(_, model) => model,
            _ => return,
        },
    );
    let mut stage = stage.max(1);
    velocity[1] -= LOB_FALL;
    let at = thing.pos.offset(velocity[0], velocity[2]);
    let mut height = thing.height as i32 + velocity[1];
    let ground = world.land.height_at(at) as i32;
    let landed = height < ground;
    if landed {
        height = ground;
        stage += 1;
    }
    let height = height as i16;
    world.things.move_to(id, at);
    if let Some(thing) = world.things.get_mut(id) {
        thing.height = height;
        thing.effect = Some(Effect::Lobbed {
            speed,
            velocity,
            stage,
        });
    }
    let cinders = model == shot::CINDER;
    if landed {
        let blue = Some(Tribe::Blue);
        kindling(world, blue, at, height);
        if cinders {
            landing_dust(world, blue, at, height);
        } else {
            passing(world, effect::EMBER, blue, (at, height), EMBER_FOR, false);
        }
        wave(world, tribe, at, false, true);
        let (lies, life) = if cinders {
            (effect::SCORCH, SCORCH_FOR)
        } else {
            (effect::BLAZE, BLAZE_FOR)
        };
        passing(world, lies, blue, (at, height), life, true);
        return;
    }
    let mut rise = -(velocity[1] / 2);
    let (mut back, mut up) = (at, height as i32);
    for _ in 0..TRAILING {
        up += rise;
        back = back.offset(-(velocity[0] / 2), -(velocity[2] / 2));
        if cinders {
            left_behind(world, tribe, back, up as i16);
        } else {
            passing(world, effect::EMBER, tribe, (back, up as i16), 0, false);
        }
        rise -= TRAIL_FALLS;
    }
}
