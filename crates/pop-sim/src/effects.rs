//! What effects do in a turn.
//!
//! "Effect" is the original's word for a thing that is there to do
//! something for a while: what a spell does to the world, but also the
//! lights and smoke that go with it. They are things like any other, with
//! slots and turns, because some of them change the world.

use pop_world::thing::effect;
use pop_world::{
    CELL_UNITS, Drift, Effect, Land, PersonKind, State, Thing, ThingClass, ThingId, Things, Tribe,
    World, WorldPos,
};

use crate::motion::{self, bearing, cosine, sine};
use crate::{fights, melee, people, rings};

/// How much further a levelling reaches each turn, and its sparks circle.
const WIDENING: i16 = 0xa0;
/// The turns it widens for, the furthest it reaches and they circle.
const WIDENING_TURNS: u8 = 0x10;
const FURTHEST_REACH: i16 = 0xa00;
const WIDEST_ORBIT: i16 = 0x800;
/// How many turns a levelling runs.
const LEVELLING_TURNS: u8 = 0x15;
/// It only looks at the cells this many rings out, however far it reaches.
const LEVELLING_RINGS: usize = 3;
/// The most a grid point is raised or lowered in a turn.
const LEVELLING_STEP: i16 = 0x80;
const SPARKS: i32 = 32;
/// How far below the levelling its sparks start; once they circle they
/// are level with it.
const SPARKS_BELOW: i16 = 0x28;
/// How far round the circle a spark goes in a turn.
const SPARK_TURN: i32 = 0x5b;
const TRAIL_LIFE: i16 = 6;

/// How far above where it is made a burst is, how many pieces of debris
/// it throws out, how fast they fly and how long the burst is there.
const BURST_HEIGHT: i16 = 0x5a;
const BURST_DEBRIS: usize = 32;
const DEBRIS_SPEED: i32 = 60;
const BURST_LIFE: i16 = 2;
/// How far below the ground the dust round a rising stone is put, and how
/// long it is there.
const DUST_DEPTH: i16 = 0x70;
const DUST_LIFE: i16 = 20;
/// How long the spark at a hut that makes a brave shows.
const SPARKLE_LIFE: i16 = 16;
/// Turns a particle takes to fade.
const FADING: i16 = 3;
/// How much a particle slows along the land every turn, and the most it
/// moves in one, along the land and in height.
const DRAG: i32 = 2;
const LONGEST_STEP: i32 = 192;
const FASTEST_RISE: i32 = 512;
/// How much faster a thrown particle falls every turn; how fast it is to
/// come down to bounce back up, by a quarter of that; how much it slows
/// on the ground; and how slow it is to be to come to rest (the first
/// field of its row of movement, 10, at `0x5a7b94`).
const THROWN_GRAVITY: i32 = 32;
const BOUNCING: i32 = 0x40;
const REST_PACE: i32 = 100;

/// Makes an effect. No effect starts out below the ground.
pub(crate) fn make<'a>(
    things: &'a mut Things,
    land: &Land,
    model: u8,
    tribe: Option<Tribe>,
    at: WorldPos,
    height: i16,
) -> Option<&'a mut Thing> {
    let thing = things.make(ThingClass::Marker(7, model), tribe, at)?;
    thing.height = height.max(land.height_at(at));
    Some(thing)
}

/// Puts up the smoke of a building (state 61, set up at `0x50c150`).
/// Nothing in it draws from the game's seed.
pub(crate) fn smoke(
    world: &mut World,
    model: u8,
    tribe: Tribe,
    at: WorldPos,
    height: i16,
) -> Option<ThingId> {
    let thing = world
        .things
        .make_shown(ThingClass::Marker(7, model), Some(tribe), at)?;
    thing.height = height;
    Some(thing.id)
}

/// A spark that shows for a moment at a place, as at the yard of a hut
/// that makes a brave (model 60, state 47).
pub fn sparkle(world: &mut World, tribe: Tribe, at: WorldPos) {
    let (things, land) = (&mut world.things, &world.land);
    if let Some(spark) = make(things, land, effect::SPARK, Some(tribe), at, 0) {
        spark.effect = Some(Effect::Sparkle { life: SPARKLE_LIFE });
    }
}

/// Throws debris out from above a place, every way: what shows where a
/// stone of a site comes out of the ground, or goes.
pub fn burst(world: &mut World, tribe: Option<Tribe>, at: WorldPos, height: i16) {
    let (things, land) = (&mut world.things, &world.land);
    let Some(burst) = make(things, land, effect::BURST, tribe, at, height) else {
        return;
    };
    let id = burst.id;
    scatter(world, id, Scatter::default());
}

/// A burst that throws its debris as it is handed: how fast, for how many
/// turns at most, how many pieces, from how far above where it is, and
/// whether each flies for as long as the most.
pub fn burst_handed(
    world: &mut World,
    tribe: Option<Tribe>,
    at: WorldPos,
    height: i16,
    handing: [i16; 4],
    full_life: bool,
) {
    let (things, land) = (&mut world.things, &world.land);
    let Some(burst) = make(things, land, effect::BURST, tribe, at, height) else {
        return;
    };
    let id = burst.id;
    let how = Scatter {
        full_life,
        ..Scatter::handed(Some(handing))
    };
    scatter(world, id, how);
}

/// How an effect throws debris out (`0x50ccd0`), as the four numbers it
/// may be handed say; without, they are those of a burst.
#[derive(Clone, Copy)]
struct Scatter {
    /// How fast the pieces fly.
    speed: i32,
    /// The most turns a piece flies for, and how long the effect is
    /// there.
    lives: i16,
    /// How many pieces.
    pieces: i16,
    /// How far above where it is made it throws them from.
    lift: i16,
    /// Every piece flies for the most turns, rather than for a number
    /// drawn (the fifth number handed, 1 or 2; 2 also shows them
    /// otherwise).
    full_life: bool,
}

impl Default for Scatter {
    fn default() -> Self {
        Self {
            speed: DEBRIS_SPEED,
            lives: BURST_LIFE,
            pieces: BURST_DEBRIS as i16,
            lift: BURST_HEIGHT,
            full_life: false,
        }
    }
}

impl Scatter {
    fn handed(handing: Option<[i16; 4]>) -> Self {
        match handing {
            Some([speed, lives, pieces, lift]) => Self {
                speed: speed as i32,
                lives,
                pieces,
                lift,
                full_life: false,
            },
            None => Self::default(),
        }
    }
}

/// Throws debris out from an effect, every way, and gives it as long to
/// be there as a piece may fly. Three draws a piece there was room for.
/// A wave passes the pieces by.
fn scatter(world: &mut World, id: ThingId, how: Scatter) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    thing.height += how.lift;
    let (tribe, at, height) = (thing.tribe, thing.pos, thing.height);
    thing.effect = Some(Effect::Passing { life: how.lives });
    let (things, land) = (&mut world.things, &world.land);
    for _ in 0..how.pieces {
        // Nothing is drawn for a piece there was no room for.
        let Some(piece) = make(things, land, effect::DEBRIS, tribe, at, height) else {
            continue;
        };
        let life = if how.full_life {
            how.lives + 1
        } else {
            (world.random.next() % how.lives.max(1) as u32) as i16 + 1
        };
        let pitch = (world.random.next() & 0x7ff) as i32;
        let yaw = (world.random.next() & 0x7ff) as i32;
        piece.effect = Some(Effect::Particle {
            yaw,
            pitch,
            speed: how.speed,
            life,
            fading: false,
            // A wave passes it by, as it does the effect (`0x10` of
            // both lacks `0x100`).
            drift: Drift {
                steady: true,
                ..Drift::default()
            },
        });
    }
}

/// How long the dust where one comes down from the air rises, and how
/// fast (set up at `0x50c380`).
const LANDING_DUST_LIFE: i16 = 4;
const LANDING_DUST_SPEED: i32 = 20;

/// Raises dust where one comes down from the air: a piece of debris that
/// rises straight up and fades. Nothing in it draws from the game's seed.
/// Whether it was made.
pub fn landing_dust(world: &mut World, tribe: Option<Tribe>, at: WorldPos, height: i16) -> bool {
    let (things, land) = (&mut world.things, &world.land);
    let Some(dust) = make(things, land, effect::DEBRIS, tribe, at, height) else {
        return false;
    };
    dust.effect = Some(Effect::Particle {
        yaw: 0,
        pitch: 0,
        speed: LANDING_DUST_SPEED,
        life: LANDING_DUST_LIFE,
        fading: false,
        drift: Drift::default(),
    });
    true
}

/// Leaves debris behind a shot that flies at its own speed: it rises
/// straight up, and fades at once.
pub fn left_behind(world: &mut World, tribe: Option<Tribe>, at: WorldPos, height: i16) {
    let (things, land) = (&mut world.things, &world.land);
    if let Some(debris) = make(things, land, effect::DEBRIS, tribe, at, height) {
        debris.effect = Some(Effect::Particle {
            yaw: 0,
            pitch: 0,
            speed: LANDING_DUST_SPEED,
            life: 0,
            fading: false,
            drift: Drift::default(),
        });
    }
}

/// Leaves a puff in the air, as a shot does along its way.
pub fn puff(world: &mut World, tribe: Option<Tribe>, at: WorldPos, height: i16, life: i16) {
    let (things, land) = (&mut world.things, &world.land);
    if let Some(puff) = make(things, land, effect::PUFF, tribe, at, height) {
        puff.effect = Some(Effect::Particle {
            yaw: 0,
            pitch: 0,
            speed: 0,
            life,
            fading: false,
            // A wave passes it by.
            drift: Drift {
                steady: true,
                ..Drift::default()
            },
        });
    }
}

/// How long the debris where a spell comes down rises, and how fast
/// (set up at `0x50bf60`).
const SPELL_DEBRIS_LIFE: i16 = 4;
const SPELL_DEBRIS_SPEED: i32 = 20;
/// How long the flash where a Blast comes down shows.
const FLASH_LIFE: i16 = 9;
/// How many turns a Blast's wave runs, how many rings of cells round its
/// own it reaches on the first, how many more on each after, and the
/// most (set up at `0x50b630`).
const BLAST_TURNS: i32 = 3;
const BLAST_RINGS: i16 = 2;
const BLAST_WIDENING: i16 = 2;
const MOST_BLAST_RINGS: i16 = 5;
/// How far the wave's throw reaches; how hard it throws what is right
/// at it, away and up, less the further off it is.
const BLAST_REACH: i32 = 0x500;
const BLAST_PUSH: i32 = 0x8c;
const BLAST_LIFT: i32 = 0x62;
/// How much the wave hurts an enemy each time it comes to it
/// (`0x5aa510`), and how many of its own tribe's people it throws, on
/// its last turn only (`0x5aa5b8`).
const BLAST_HURT: i32 = 50;
/// How much a wave's first turn damages a building in its reach, each
/// time it comes on one of its cells (`0x5aa50c`).
const BLAST_DAMAGE: i16 = 40;
/// How long an enemy right at a wave burns, less a draw of up to 15
/// more, and how long one a wave knocks off its feet does.
const BURNING: u8 = 0x10;
const KNOCKED_BURNING: u8 = 0x18;
const FRIENDS_THROWN: u32 = 5;

/// Makes one of what a spell does where it comes down (made by the
/// spell's turn, `0x4c1d10`, once its shot has landed): `aim` is where
/// it was cast at, and how high. Only the effects of Blast and Lightning
/// Sets up a bolt of lightning that is already a thing, as one a trigger
/// lets out is: aimed where it stands, to take its turn at once.
pub(crate) fn arm_bolt(world: &mut World, id: ThingId) {
    let Some(aim) = world.things.get(id).map(|thing| thing.pos) else {
        return;
    };
    let aim_height = world.land.height_at(aim);
    if let Some(thing) = world.things.get_mut(id) {
        thing.height = aim_height + BOLT_ABOVE;
        thing.effect = Some(Effect::Bolt { aim, aim_height });
    }
}

/// are ported.
pub fn spell_effect(
    world: &mut World,
    model: u8,
    tribe: Tribe,
    at: WorldPos,
    height: i16,
    (aim, aim_height): (WorldPos, i16),
) {
    let (things, land) = (&mut world.things, &world.land);
    let effect = match model {
        effect::BOLT => Effect::Bolt { aim, aim_height },
        effect::SWARM => {
            crate::swarm::make(world, tribe, at, aim);
            return;
        }
        effect::WHIRLWIND => {
            crate::whirlwind::make(world, tribe, at, height, aim);
            return;
        }
        effect::BRIDGE => {
            crate::bridge::make(world, tribe, at, height, aim);
            return;
        }
        effect::QUAKE => {
            crate::quake::make(world, tribe, at, height);
            return;
        }
        effect::VOLCANO => {
            crate::volcano::make(world, tribe, at, height);
            return;
        }
        effect::INVISIBILITY | effect::SHIELD | effect::BLOODLUST => {
            crate::charms::make(world, model, tribe, at, height);
            return;
        }
        effect::HYPNOTISE => {
            crate::hypnotise::make(world, tribe, at);
            return;
        }
        effect::ANGEL => {
            crate::angel::make(world, tribe, at, height);
            return;
        }
        effect::ARMAGEDDON => {
            crate::armageddon::make(world, tribe, at, height);
            return;
        }
        effect::GHOST_ARMY => {
            crate::ghosts::make(world, tribe, at, height);
            return;
        }
        effect::TELEPORT => {
            crate::teleport::make(world, tribe, at, height);
            return;
        }
        effect::SWAMP => {
            crate::swamp::make(world, tribe, at, height);
            return;
        }
        effect::CONVERT => {
            crate::convert::make(world, tribe, at, height);
            return;
        }
        effect::EROSION => Effect::Eroding {
            turns: EROSION_TURNS,
        },
        effect::FIRESTORM => Effect::Firestorm {
            life: world.rules.firestorm_turns,
            begun: false,
        },
        effect::FLATTENING => Effect::Flattening {
            begun: false,
            turns: FLATTENING_TURNS,
            reach: 0,
            orbit: 0,
            height: land.height_at(at) as i32,
            growth: FLATTENING_GROWTH,
            sparks: None,
        },
        effect::KINDLING => Effect::Kindling,
        // It rises the way the place it was cast at says, read as a
        // direction.
        effect::DEBRIS => Effect::Particle {
            yaw: aim.x as i32,
            pitch: aim.z as i32,
            speed: SPELL_DEBRIS_SPEED,
            life: SPELL_DEBRIS_LIFE,
            fading: false,
            drift: Drift::default(),
        },
        // Nothing to set up: its turn does what it does (see
        // `update`).
        effect::REFILL | effect::HATCHING => {
            make(things, land, model, Some(tribe), at, height);
            return;
        }
        effect::FLASH => Effect::Passing { life: FLASH_LIFE },
        effect::BLAST => Effect::Blast {
            turns: BLAST_TURNS,
            rings: BLAST_RINGS,
            begun: false,
            knocks: false,
            kindles: true,
        },
        _ => return,
    };
    let Some(thing) = make(things, land, model, Some(tribe), at, height) else {
        return;
    };
    if matches!(model, effect::FLASH | effect::BLAST) {
        thing.height = land.height_at(at);
    }
    if model == effect::BOLT {
        thing.height = land.height_at(at) + BOLT_ABOVE;
    }
    thing.effect = Some(effect);
    // Blast's wave (`0x50b630`) and Flatten (`0x5126a0`) are heard as
    // they are set up.
    match model {
        effect::BLAST => crate::sounds::at(world, at, BLAST_SOUND),
        effect::FLATTENING => crate::sounds::at(world, at, FLATTENING_SOUND),
        _ => {}
    }
}

/// The sounds of Blast's wave and of Flatten as each is set up.
const BLAST_SOUND: u16 = 0xa1;
const FLATTENING_SOUND: u16 = 0xae;

/// How many turns Flatten works for, how far out it reaches on its
/// first, what its reach grows by over them all, and how far round the
/// cells it changes and jolts are (set up at `0x5126a0`, turn at
/// `0x512700`).
const FLATTENING_TURNS: i16 = 15;
const FLATTENING_REACH: i16 = 0x17c;
const FLATTENING_GROWTH: i32 = 0x1400;
const FLATTENING_RINGS: usize = 3;
const FLATTENING_JOLT: i32 = 6;
/// The heights it keeps the land within.
const LOWEST: i32 = 0;
const HIGHEST: i32 = 0x400;

/// A turn of Flatten (`0x512700`). On its first it makes 32 sparks where
/// it is, evenly round the circle. Every turn each grid point of the
/// cells within three rings of its own (the first of a ring but the last
/// twice), if within its reach, is brought nearer its height by what is
/// left over the turns left; the land six cells round is set up again at
/// the end of the turn, and jolted. Each spark leaves a trail and moves
/// on round the circle. Then the reach and the circle grow by what they
/// have left to grow over the turns left. At the end the sparks go, and
/// so does it.
fn flatten(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Flattening {
        begun,
        turns,
        mut reach,
        mut orbit,
        height,
        mut growth,
        mut sparks,
    }) = thing.effect
    else {
        return;
    };
    let (at, own_height, tribe) = (thing.pos, thing.height, thing.tribe);
    if !begun {
        reach = FLATTENING_REACH;
        let mut last: Option<ThingId> = None;
        for spark in 0..SPARKS {
            let class = ThingClass::Marker(7, effect::SPARK);
            let Some(made) = world.things.make(class, tribe, at) else {
                continue;
            };
            made.height = own_height;
            made.effect = Some(Effect::Spark {
                bearing: (spark * 0x40) & 0x7ff,
                next: None,
            });
            let made = made.id;
            match last.and_then(|last| world.things.get_mut(last)) {
                Some(Thing {
                    effect: Some(Effect::Spark { next, .. }),
                    ..
                }) => *next = Some(made),
                _ => sparks = Some(made),
            }
            last = Some(made);
        }
    }

    let (cx, cz) = at.cell();
    for (dx, dz) in rings::cells(0, FLATTENING_RINGS) {
        let (x, z) = (cx as i32 + dx, cz as i32 + dz);
        // Past the edge of the map it wraps round, as a position does.
        let corner = WorldPos::new(
            (x as u32).wrapping_mul(CELL_UNITS) as u16,
            (z as u32).wrapping_mul(CELL_UNITS) as u16,
        );
        let (far_x, far_z) = at.delta_to(corner);
        if far_x * far_x + far_z * far_z > reach as i32 * reach as i32 {
            continue;
        }
        let now = world.land.height(x, z) as i32;
        if now != height {
            let next = (now + (height - now) / turns as i32).clamp(LOWEST, HIGHEST);
            world.land.set_height(x, z, next as u16);
        }
    }
    world
        .land
        .set_up_later(cx as i32, cz as i32, FLATTENING_JOLT);
    shake_within(world, cx as i32, cz as i32, FLATTENING_JOLT);

    // Each spark leaves a trail where it is and moves on round the circle.
    let mut next_spark = sparks;
    while let Some(spark) = next_spark {
        let Some(&Thing {
            pos,
            effect: Some(Effect::Spark { bearing, next }),
            ..
        }) = world.things.get(spark)
        else {
            break;
        };
        leave_trail(world, tribe, pos, bearing);
        let to = at.offset(
            ((motion::sine(bearing) * orbit as i32) >> 16) as i16 as i32,
            ((motion::cosine(bearing) * orbit as i32) >> 16) as i16 as i32,
        );
        let bearing = (bearing + SPARK_TURN) & 0x7ff;
        if let Some(thing) = world.things.get_mut(spark) {
            thing.effect = Some(Effect::Spark { bearing, next });
            thing.height = own_height;
        }
        world.things.move_to(spark, to);
        next_spark = next;
    }

    let grows = growth / turns as i32;
    reach = reach.wrapping_add(grows as i16);
    orbit = orbit.wrapping_add(grows as i16);
    growth -= grows;
    let turns = turns - 1;
    if turns == 0 {
        let mut next_spark = sparks.take();
        while let Some(spark) = next_spark {
            next_spark = match world.things.remove(spark) {
                Some(Thing {
                    effect: Some(Effect::Spark { next, .. }),
                    ..
                }) => next,
                _ => None,
            };
        }
        world.things.remove(id);
        return;
    }
    if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Flattening {
            begun: true,
            turns,
            reach,
            orbit,
            height,
            growth,
            sparks,
        });
    }
}

/// How many turns Erosion runs, counting the last, on which it only goes
/// (set up in `0x509c10`, turn at `0x50ff30`).
const EROSION_TURNS: i16 = 0x40;
/// How many cells either side of where it wears the land each turn the
/// land is worn; the patch is twice as wide.
const EROSION_REACH: i32 = 4;
/// Heights in the erosion are in 65536ths of a unit; it works down
/// through them in bands this deep.
const EROSION_BAND: i32 = 0x20000;
/// What a point at sea level or below counts as in the erosion, unless
/// it is the highest yet.
const UNDER_WATER: i32 = -0x32_0000;
/// The steepest any point is taken to fall to start with, and how much a
/// fall to a corner counts: one over the square root of two, as 65536ths.
const NO_FALL: i32 = -99_999;
const DIAGONAL: i64 = 0xb505;

/// A turn of Erosion (`0x50ff30`): it is heard (sound `0xa9`, while it
/// is not sounding) and wears away the land about a place drawn up to
/// four half cells off its own cell along x and along z (two draws).
fn erosion(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Eroding { turns }) = thing.effect else {
        return;
    };
    let turns = turns - 1;
    if turns == 0 {
        world.things.remove(id);
        return;
    }
    let half = |at: u16| ((at >> 8) as u8) & 0xfe;
    let (x, z) = (half(thing.pos.x), half(thing.pos.z));
    let heard = thing.clone();
    crate::sounds::going_on(world, &heard, ERODING, 2);
    if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Eroding { turns });
    }
    let x = x.wrapping_add(((world.random.next() & 7) as u8).wrapping_sub(4));
    let z = z.wrapping_add(((world.random.next() & 7) as u8).wrapping_sub(4));
    wear(world, x, z, EROSION_REACH);
}

/// Gives an Erosion that has none its turns to run.
pub(crate) fn start_erosion(world: &mut World, id: ThingId) {
    if let Some(thing) = world.things.get_mut(id)
        && thing.effect.is_none()
    {
        thing.effect = Some(Effect::Eroding {
            turns: EROSION_TURNS,
        });
    }
}

/// The sound of Erosion at work.
const ERODING: u16 = 0xa9;

/// One grid point of the patch Erosion wears away.
#[derive(Clone, Copy)]
struct Worn {
    /// Its height, in 65536ths.
    height: i32,
    /// How steeply it falls to its lowest neighbour, or less than 0 if it
    /// does not.
    fall: i32,
    /// The point of the patch it drains to.
    to: usize,
    /// How much water runs through it.
    flow: i32,
}

/// Wears the land away about a place given in half cells (`0x4983a0`):
/// a square of grid points `reach` cells to either side, the place's own
/// cell rounded down. Water runs from each point but those at the edge
/// to its steepest neighbour, gathering as it goes from the highest
/// points down; then each such point that is above the sea loses some of
/// its height, more for more water and a steeper fall, by draws from
/// the game's seed, and some of that is left where its water goes. The
/// land round is then set up again at the end of the turn, and jolted.
fn wear(world: &mut World, x: u8, z: u8, reach: i32) {
    let wide = (reach * 2) as usize;
    let first = |at: u8| at.wrapping_sub((reach * 2) as u8);
    let point = |row: usize, col: usize| {
        let x = first(x).wrapping_add((col * 2) as u8) & 0xfe;
        let z = first(z).wrapping_add((row * 2) as u8) & 0xfe;
        ((x >> 1) as i32, (z >> 1) as i32)
    };
    let mut highest = -99_999;
    let mut patch = Vec::with_capacity(wide * wide);
    for row in 0..wide {
        for col in 0..wide {
            let (px, pz) = point(row, col);
            let mut height = (world.land.height(px, pz) as i16 as i32) << 16;
            if height > highest {
                highest = height;
            } else if height <= 0 {
                height = UNDER_WATER;
            }
            patch.push(Worn {
                height,
                fall: -1,
                to: 0xffff,
                flow: 0,
            });
        }
    }
    if highest <= 0 {
        return;
    }
    let inside = || (1..wide - 1).flat_map(move |row| (1..wide - 1).map(move |col| (row, col)));
    let at = |row: usize, col: usize| row * wide + col;

    // Which way each falls, steepest first; straight before corners.
    for (row, col) in inside() {
        let ways = [
            at(row - 1, col),
            at(row, col - 1),
            at(row, col + 1),
            at(row + 1, col),
            at(row - 1, col - 1),
            at(row - 1, col + 1),
            at(row + 1, col - 1),
            at(row + 1, col + 1),
        ];
        let here = patch[at(row, col)].height;
        let mut steepest = (NO_FALL, ways[0]);
        for (way, &there) in ways.iter().enumerate() {
            let mut fall = here.wrapping_sub(patch[there].height);
            if way >= 4 {
                fall = ((fall as i64 * DIAGONAL) >> 16) as i32;
            }
            if fall > steepest.0 {
                steepest = (fall, there);
            }
        }
        let worn = &mut patch[at(row, col)];
        worn.fall = steepest.0;
        worn.to = steepest.1;
    }

    // The water gathers, band by band from the highest down.
    let mut most_flow = 0;
    let mut top = highest;
    while top >= 0 {
        let bottom = top - EROSION_BAND;
        for (row, col) in inside() {
            let worn = patch[at(row, col)];
            if worn.height <= top && bottom < worn.height && worn.fall >= 0 {
                let to = &mut patch[worn.to];
                to.flow += worn.flow + 1;
                most_flow = most_flow.max(to.flow);
            }
            most_flow = most_flow.max(worn.flow);
        }
        top = bottom;
    }
    let share = if most_flow >= 1 {
        ((1i64 << 32) / ((most_flow << 16) as i64)) as i32
    } else {
        0
    };

    // Each wears away, and leaves some where its water goes.
    let high = |value: i64| (value >> 16) as i32;
    for (row, col) in inside() {
        let worn = patch[at(row, col)];
        if worn.height < 1 || worn.fall < 0 {
            continue;
        }
        let mut washed = 0;
        if worn.flow >= 2 {
            let part = high((worn.flow << 16) as i64 * share as i64) + 0x8000;
            let part = high(part as i64 * worn.fall as i64);
            let part = high(part as i64 * 50_000);
            let draw = (world.random.next() & 0x7fff) as i64 + 0xc000;
            washed = high(part as i64 * draw);
        }
        let draw = (world.random.next() & 0x7fff) as i64 + 0xc000;
        let worn_away = high(high(worn.fall as i64 * 4000) as i64 * draw);
        patch[at(row, col)].height -= washed + worn_away;
        patch[worn.to].height += high(worn_away as i64 * 0xc000);
    }

    for row in 0..wide {
        for col in 0..wide {
            let (px, pz) = point(row, col);
            let height = patch[at(row, col)].height.max(0);
            world.land.write_height(px, pz, (height >> 16) as u16);
        }
    }
    let (cx, cz) = ((x >> 1) as i32, (z >> 1) as i32);
    world.land.set_up_later(cx, cz, reach + 2);
    shake_within(world, cx, cz, reach + 2);
}

/// How high above the ground Lightning's bolt is (set up at `0x511ef0`),
/// and how long the glare there lasts.
const BOLT_ABOVE: i16 = 0x400;
const GLARE_LIFE: i16 = 8;
/// How many turns a strike comes down for, and how many points it is
/// drawn through: the first where it starts, the last where it hits.
const STRIKE_TURNS: i16 = 3;
const STRIKE_POINTS: usize = 9;
/// How far the bends of a strike are from the straight way, at the
/// first, and how much less at each next.
const STRIKE_BEND: i32 = 200;
const STRIKE_BEND_LESS: i32 = 25;
/// How long a fire Lightning starts burns.
const STRIKE_FIRE: i16 = 0x18;
const STREAK_LIFE: i16 = 1;

/// A turn of Lightning's bolt (`0x511f70`): it makes a glare where it is
/// and the strike that comes down from there, strikes down the people in
/// the cell it is aimed at, and goes.
///
/// (With `0x8922e8` set, the player's shaman in state 42 dies too if the
/// bolt is another tribe's: not ported.)
fn bolt(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Bolt { aim, aim_height }) = thing.effect else {
        return;
    };
    let (tribe, at, height) = (thing.tribe, thing.pos, thing.height);
    let land = &world.land;
    if let Some(glare) = make(&mut world.things, land, effect::GLARE, tribe, at, height) {
        glare.effect = Some(Effect::Passing { life: GLARE_LIFE });
    }
    let seed = world.random.seed;
    if let Some(strike) = make(&mut world.things, land, effect::STRIKE, tribe, at, height) {
        strike.effect = Some(Effect::Strike {
            turns: 0,
            seed,
            aim,
            aim_height,
        });
    }
    strike_down(world, tribe, aim);
    world.things.remove(id);
}

/// Strikes down the people in a cell, in the order of its list, as many
/// as Lightning kills and one more: all but the bolt's tribe's shaman,
/// an angel of death and the shielded.
fn strike_down(world: &mut World, tribe: Option<Tribe>, aim: WorldPos) {
    let (cx, cz) = aim.cell();
    let struck: Vec<ThingId> = world
        .things
        .in_cell(cx, cz)
        .filter(|&other| {
            world
                .things
                .get(other)
                .is_some_and(|other| match other.class {
                    ThingClass::Person(PersonKind::AngelOfDeath) => false,
                    ThingClass::Person(PersonKind::Shaman) if other.tribe == tribe => false,
                    ThingClass::Person(_) => other.person.is_some_and(|it| it.shielded == 0),
                    _ => false,
                })
        })
        .take(world.rules.lightning_kills as usize + 1)
        .collect();
    for other in struck {
        people::strike_down(world, other, tribe);
    }
}

/// Scenery burning already, as a fire or what is set alight (bit 4 of
/// `0x90`).
fn burning(thing: &Thing) -> bool {
    thing.flame.is_some() || thing.timber.is_some_and(|timber| timber.burning.is_some())
}

/// A turn of a strike of Lightning (`0x511ae0`). On its first, what
/// burns in the cell it is aimed at is set alight, or with nothing there
/// a fire is started; and a wave as a Blast's is sent out from there.
/// Every turn it is drawn from where it is to there in streaks that bend
/// either way, less the nearer the ground. The first bend is drawn from
/// its own seed, which it never moves on, the others from the game's.
/// A building that has taken that cell is struck first.
fn strike(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Strike {
        turns,
        seed,
        aim,
        aim_height,
    }) = thing.effect
    else {
        return;
    };
    let (tribe, at, height) = (thing.tribe, thing.pos, thing.height);
    let turns = turns + 1;
    if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Strike {
            turns,
            seed,
            aim,
            aim_height,
        });
    }
    if turns == 1 {
        let (cx, cz) = aim.cell();
        if let Some(building) = world.land.taken_by(cx as i32, cz as i32)
            && world
                .things
                .get(building)
                .is_some_and(|there| matches!(there.class, ThingClass::Building(_)))
        {
            crate::blaze::strike(world, building, tribe);
        }
        let burns: Vec<ThingId> = world
            .things
            .in_cell(cx, cz)
            .filter(|&there| {
                world.things.get(there).is_some_and(|there| {
                    matches!(there.class, ThingClass::Scenery(kind)
                        if world.rules.scenery_flags(kind) & pop_world::thing::scenery::BURNS != 0)
                        && !burning(there)
                })
            })
            .collect();
        if burns.is_empty() {
            crate::fire::start(world, aim, STRIKE_FIRE, true, true, false);
        }
        for there in burns {
            crate::fire::set_alight(world, there);
        }
        wave(world, tribe, aim, false, true);
    }

    let ground = world.land.height_at(at) as i32;
    let (dx, dz) = at.delta_to(aim);
    let way = bearing(dx, dz);
    let far = fights::distance(at, aim) as i32;
    let legs = STRIKE_POINTS as i32 - 1;
    let mut points = [(at, height); STRIKE_POINTS];
    for (index, point) in points.iter_mut().enumerate() {
        let index = index as i32;
        let draw = if index == 0 {
            pop_world::Random::new(seed).next()
        } else {
            world.random.next()
        } as i32;
        let along = (far / legs * index) as i16 as i32;
        let bend = STRIKE_BEND - STRIKE_BEND_LESS * index;
        let x = ((sine(way) * along) >> 16) + ((cosine(draw) * bend) >> 16);
        let z = ((cosine(way) * along) >> 16) + ((sine(draw) * bend) >> 16);
        *point = (
            at.offset(x, z),
            (ground - index * (BOLT_ABOVE as i32 / legs) + BOLT_ABOVE as i32) as i16,
        );
    }
    points[0] = (at, height);
    for leg in points.windows(2) {
        let ((at, height), (next, next_height)) = (leg[0], leg[1]);
        let (dx, dz) = at.delta_to(next);
        let reach = [dx as i16, next_height.wrapping_sub(height), dz as i16];
        let (things, land) = (&mut world.things, &world.land);
        if let Some(streak) = make(things, land, effect::STREAK, tribe, at, height) {
            streak.effect = Some(Effect::Streak {
                life: STREAK_LIFE,
                reach,
            });
        }
    }
    if turns >= STRIKE_TURNS {
        world.things.remove(id);
    }
}

/// Sends out a wave as a Blast's from a place on the ground (model 1),
/// as Lightning and Firestorm do where they come down; Firestorm's
/// `knocks` people off their feet.
pub(crate) fn wave(
    world: &mut World,
    tribe: Option<Tribe>,
    at: WorldPos,
    knocks: bool,
    kindles: bool,
) {
    let (things, land) = (&mut world.things, &world.land);
    if let Some(wave) = make(things, land, effect::LIGHTNING_WAVE, tribe, at, 0) {
        wave.height = land.height_at(at);
        wave.effect = Some(Effect::Blast {
            turns: BLAST_TURNS,
            rings: BLAST_RINGS,
            begun: false,
            knocks,
            kindles,
        });
    }
}

/// How many turns a Firestorm lasts is a rule; it rains a fireball on
/// every fourth, from this high, somewhere within this either way of
/// it along x and z, and the fireball flies so fast and comes down this
/// far below the ground.
const FIREBALL_HEIGHT: i16 = 0x4b0;
const FIREBALL_SPREAD: u32 = 0xc00;
const FIREBALL_SPEED: i16 = 0xfa;
const FIREBALL_DEPTH: i16 = 0x14;
/// What a fireball hands where it comes down: how fast its debris flies,
/// how long it flies at most, how many pieces, and how high above the
/// ground they start.
const FIREBALL_HANDING: [i16; 4] = [0x50, 8, 0x20, 0];
/// How long the fire a fireball starts burns.
const FIREBALL_FIRE: i16 = 0x16;
/// How long the gust where a fireball comes down on water is there.
const GUST_LIFE: i16 = 8;

/// A turn of Firestorm (`0x511640`): it counts down to its end, when it
/// goes; after its first turn, on every turn the count leaves a multiple
/// of four it sends a fireball down at a place two draws pick round it.
fn firestorm(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(Effect::Firestorm { life, begun }) = thing.effect else {
        return;
    };
    let (tribe, at) = (thing.tribe, thing.pos);
    let life = life - 1;
    thing.effect = Some(Effect::Firestorm { life, begun: true });
    if life == 0 {
        world.things.remove(id);
        return;
    }
    if !begun || life & 3 != 0 {
        return;
    }
    let mut aside =
        || (world.random.next() % FIREBALL_SPREAD) as i32 - (FIREBALL_SPREAD / 2) as i32;
    let dx = aside();
    let dz = aside();
    let to = at.offset(dx, dz);
    let to_height = world.land.height_at(to) - FIREBALL_DEPTH;
    if let Some(tribe) = tribe {
        crate::shots::rain(
            world,
            tribe,
            (to, FIREBALL_HEIGHT),
            (to, to_height),
            FIREBALL_SPEED,
            pop_world::Brings::Effect {
                model: effect::IMPACT,
                handing: Some(FIREBALL_HANDING),
            },
        );
    }
}

/// Where a fireball comes down (model 28, set up at `0x511800`): it
/// throws out debris as it was handed, starts a fire, or on the sea
/// stirs up a gust, sends out a wave as a Blast's, and strikes the
/// building that has its cell, as Lightning does. It is there as long
/// as the debris may fly, and has its first turn at once.
pub fn impact(
    world: &mut World,
    tribe: Option<Tribe>,
    at: WorldPos,
    height: i16,
    handing: Option<[i16; 4]>,
) {
    let (things, land) = (&mut world.things, &world.land);
    let Some(impact) = make(things, land, effect::IMPACT, tribe, at, height) else {
        return;
    };
    let id = impact.id;
    scatter(world, id, Scatter::handed(handing));
    let (cx, cz) = at.cell();
    if world.land.is_sea(cx as i32, cz as i32) {
        let (things, land) = (&mut world.things, &world.land);
        if let Some(gust) = make(things, land, effect::GUST, tribe, at, 0) {
            gust.effect = Some(Effect::Passing { life: GUST_LIFE });
        }
    } else {
        crate::fire::start(world, at, FIREBALL_FIRE, false, false, false);
    }
    wave(world, tribe, at, true, true);
    if let Some(building) = world.land.taken_by(cx as i32, cz as i32)
        && world
            .things
            .get(building)
            .is_some_and(|there| matches!(there.class, ThingClass::Building(_)))
    {
        crate::blaze::strike(world, building, tribe);
    }
    update(world, id);
}

/// A turn of the glow that goes along with a fireball, once that has
/// landed (`0x50a750`, state 64): it is put on the ground and counts
/// down to going.
fn glow(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(Effect::Glow { life }) = thing.effect else {
        return;
    };
    if life < 1 {
        return;
    }
    thing.height = world.land.height_at(thing.pos);
    thing.effect = Some(Effect::Glow { life: life - 1 });
    if life == 1 {
        world.things.remove(id);
    }
}

/// Sets alight what burns in its cell, and goes (`0x50c510`).
fn kindle(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (cx, cz) = thing.pos.cell();
    let burns: Vec<ThingId> = world
        .things
        .in_cell(cx as usize, cz as usize)
        .filter(|&there| {
            world.things.get(there).is_some_and(|there| {
                matches!(there.class, ThingClass::Scenery(kind)
                    if world.rules.scenery_flags(kind) & pop_world::thing::scenery::BURNS != 0)
            })
        })
        .collect();
    for there in burns {
        crate::fire::set_alight(world, there);
    }
    world.things.remove(id);
}

/// A turn of a Blast's wave (`0x50b740`): it throws what can be thrown
/// in the cells within its rings away from it, harder the nearer, and
/// hurts its tribe's enemies among them. Its own tribe's people it
/// throws only on its last turn, and only a few, and it never throws its
/// tribe's shaman or an angel of death. The first cell of each ring but
/// the last is gone through twice, so what is in the wave's own cell is
/// thrown twice. Then it reaches further, or goes.
///
/// It hurts vehicles of other tribes too, and throws any. The buildings
/// and trees it reaches, and the building standing on each cell, are
/// shaken from its own cell ([`Thing::shake`]).
///
/// (The original also spares people in vehicles.)
fn blast(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Blast {
        turns,
        rings,
        knocks,
        kindles,
        begun,
    }) = thing.effect
    else {
        return;
    };
    let (at, tribe, begun) = (thing.pos, thing.tribe, begun);
    let (cx, cz) = thing.pos.cell();
    let mut friends = 0;
    // Whether the last that could be thrown was friendly: a building
    // among the things of a cell goes by it (`0x50b740`).
    let mut last_friendly = false;
    for (dx, dz) in rings::cells(0, rings as usize) {
        let here = (dx, dz) == (0, 0);
        let (x, z) = (
            (cx as i32 + dx).rem_euclid(128),
            (cz as i32 + dz).rem_euclid(128),
        );
        let there: Vec<ThingId> = world.things.in_cell(x as usize, z as usize).collect();
        for other in there {
            let Some(mut other) = world.things.get(other).cloned() else {
                continue;
            };
            let friendly = tribe.is_none() || other.tribe.is_none() || other.tribe == tribe;
            if other.shakes(&world.rules) {
                other.shake((cx as i32, cz as i32));
            }
            if let Some(building) = other.building.as_mut()
                && matches!(other.class, ThingClass::Building(_))
            {
                if !begun && !last_friendly {
                    damage(building, tribe);
                }
                world.things.put_back(other);
                continue;
            }
            // One inside a building may not be pushed (bit `0x100` of
            // `0x10`), and the wave passes it by.
            if other.person.is_some_and(|person| person.inside) {
                continue;
            }
            let throwable = match other.class {
                ThingClass::Person(_)
                | ThingClass::Vehicle(_)
                | ThingClass::Scenery(pop_world::SceneryKind::Rock) => true,
                ThingClass::Marker(7, effect::DEBRIS) => {
                    !matches!(other.effect, Some(Effect::Particle { drift, .. }) if drift.steady)
                }
                _ => false,
            };
            if throwable {
                last_friendly = friendly;
            }
            // A vehicle of another tribe is hurt (`0x466f00`), and any is
            // thrown.
            if let Some(record) = other.vehicle.as_mut() {
                if other.tribe != tribe {
                    record.life -= BLAST_HURT as i16;
                }
                record.thrown = true;
                if !begun {
                    record.thrown_anew = true;
                }
                let (dx, dz) = other.pos.delta_to(at);
                let away = ((bearing(dx, dz) & 0x7ff) + 0x400) & 0x7ff;
                let near = BLAST_REACH - (fights::distance(other.pos, at) as i32).min(BLAST_REACH);
                let push = BLAST_PUSH * near / BLAST_REACH;
                let (along_x, along_z) = if push != 0 {
                    motion::stride(&world.land, other.pos, push, away)
                } else {
                    (0, 0)
                };
                let lift = BLAST_LIFT * near / BLAST_REACH;
                record.velocity[0] = (record.velocity[0] as i32 + along_x) as i16;
                record.velocity[1] = (record.velocity[1] as i32 + lift) as i16;
                record.velocity[2] = (record.velocity[2] as i32 + along_z) as i16;
                world.things.put_back(other);
                continue;
            }
            let (mut throw, mut hurt) = match other.class {
                ThingClass::Person(kind) => (
                    !(kind == PersonKind::Shaman && friendly) && kind != PersonKind::AngelOfDeath,
                    true,
                ),
                ThingClass::Marker(7, effect::DEBRIS) => (
                    !matches!(other.effect, Some(Effect::Particle { drift, .. }) if drift.steady),
                    false,
                ),
                ThingClass::Scenery(pop_world::SceneryKind::Rock) => (true, false),
                _ => (false, false),
            };
            if hurt && friendly {
                if turns != 1 || friends >= FRIENDS_THROWN {
                    (throw, hurt) = (false, false);
                } else {
                    friends += 1;
                }
            }
            // A shield keeps it off.
            if other.person.is_some_and(|person| person.shielded != 0) {
                (throw, hurt) = (false, false);
            }
            if throw {
                // One knocked off its feet is stung, as by a swarm,
                // unless it is already.
                if knocks
                    && let Some(person) = other.person
                    && person.state != State::STUNG
                {
                    people::enter(world, &mut other, State::STUNG);
                    if let Some(person) = other.person.as_mut() {
                        person.burning = KNOCKED_BURNING;
                    }
                }
                let (dx, dz) = other.pos.delta_to(at);
                let away = ((bearing(dx, dz) & 0x7ff) + 0x400) & 0x7ff;
                let near = BLAST_REACH - (fights::distance(other.pos, at) as i32).min(BLAST_REACH);
                let push = BLAST_PUSH * near / BLAST_REACH;
                let (along_x, along_z) = if push != 0 {
                    motion::stride(&world.land, other.pos, push, away)
                } else {
                    (0, 0)
                };
                let lift = BLAST_LIFT * near / BLAST_REACH;
                let velocity = if let Some(motion) = other.motion.as_mut() {
                    motion.thrown = true;
                    motion.lost_footing = true;
                    Some(&mut motion.velocity)
                } else if let Some(Effect::Particle { drift, .. }) = other.effect.as_mut() {
                    drift.thrown = true;
                    drift.lost_footing = true;
                    Some(&mut drift.velocity)
                } else if let Some(rock) = other.rock.as_mut() {
                    rock.thrown = true;
                    rock.sliding = true;
                    Some(&mut rock.velocity)
                } else {
                    None
                };
                if let Some(velocity) = velocity {
                    velocity[0] += along_x;
                    velocity[1] += lift;
                    velocity[2] += along_z;
                }
                if let Some(motion) = other.motion.as_mut()
                    && other
                        .person
                        .is_some_and(|person| person.state == State::STUNG)
                {
                    motion.knocked = true;
                }
            }
            if hurt {
                fights::pose(&mut other);
                if !friendly {
                    // One right at it is set burning a while.
                    if kindles
                        && here
                        && other.tribe.is_some()
                        && let Some(person) = other.person.as_mut()
                    {
                        person.burning = (world.random.next() & 0xf) as u8 + BURNING;
                    }
                    melee::hurt(&world.rules, &mut other, tribe, BLAST_HURT, true);
                }
            }
            world.things.put_back(other);
        }
        // The building standing on the cell is shaken, and damaged unless
        // friendly.
        if world.land.standing(x, z)
            && let Some(standing) = world.land.taken_by(x, z)
            && let Some(thing) = world.things.get_mut(standing)
        {
            thing.shake((cx as i32, cz as i32));
            if !begun
                && (tribe.is_some() && thing.tribe.is_some() && thing.tribe != tribe)
                && let Some(building) = thing.building.as_mut()
            {
                damage(building, tribe);
            }
        }
    }
    let Some(Effect::Blast { turns, rings, .. }) =
        world.things.get(id).and_then(|thing| thing.effect)
    else {
        return;
    };
    if turns <= 1 {
        world.things.remove(id);
    } else if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Blast {
            turns: turns - 1,
            rings: (rings + BLAST_WIDENING).min(MOST_BLAST_RINGS),
            begun: true,
            knocks,
            kindles,
        });
    }
}

/// A building damaged by a tribe's wave (`0x409200`): it is marked as
/// that tribe's doing.
fn damage(building: &mut pop_world::Building, by: Option<Tribe>) {
    building.damage = building.damage.wrapping_add(BLAST_DAMAGE);
    if by.is_some() {
        building.burned_by = by;
    }
}

/// How much further a channel reaches on its second turn; it grows by
/// as much again every turn.
const CHANNEL_WIDENING: i16 = 0x40;

/// Starts the digging of a finished boat hut's way out to sea (model 83,
/// set up at `0x513620`).
pub(crate) fn channel(world: &mut World, tribe: Option<Tribe>, at: WorldPos) {
    let (things, land) = (&mut world.things, &world.land);
    if let Some(channel) = make(things, land, effect::CHANNEL, tribe, at, 0) {
        channel.effect = Some(Effect::Channel {
            reach: 0,
            widening: CHANNEL_WIDENING,
        });
    }
}

/// A way out to sea in the level's file is set up as one a boat hut
/// makes is: it reaches nowhere yet (level 10 has one).
pub(crate) fn channels_loaded(world: &mut World) {
    for thing in world.things.iter_mut() {
        if thing.class == ThingClass::Marker(7, effect::CHANNEL) && thing.effect.is_none() {
            thing.effect = Some(Effect::Channel {
                reach: 0,
                widening: CHANNEL_WIDENING,
            });
        }
    }
}

/// Makes something only to be seen, there for `life` turns, at a height
/// or on the ground.
pub(crate) fn passing(
    world: &mut World,
    model: u8,
    tribe: Option<Tribe>,
    (at, height): (WorldPos, i16),
    life: i16,
    on_the_ground: bool,
) {
    let (things, land) = (&mut world.things, &world.land);
    if let Some(thing) = make(things, land, model, tribe, at, height) {
        if on_the_ground {
            thing.height = land.height_at(at);
        }
        thing.effect = Some(Effect::Passing { life });
    }
}

/// How long a splash lasts.
const SPLASH_FOR: i16 = 16;

/// A splash where something goes into the sea (type 7, model `0x41`),
/// on the ground there: a piece that bounces as it comes down on the
/// sea makes its splash at sea level in the recordings, though how the
/// original comes to that has not been found.
pub(crate) fn splash(world: &mut World, tribe: Option<Tribe>, place: (WorldPos, i16)) {
    passing(world, effect::SPLASH, tribe, place, SPLASH_FOR, true);
}

/// Makes what the original's drawing makes of a thing sinking: a splash
/// (type 7, model `0x41`) in the sea, or dust (model `0x33`, only shown)
/// on land. As they go by what is in view and how many frames are drawn,
/// the game's rules do not make them: what tells where and when is the
/// caller's.
pub fn drawn(world: &mut World, model: u8, at: WorldPos) {
    match model {
        effect::SPLASH => splash(world, None, (at, 0)),
        effect::DUST => {
            let class = ThingClass::Marker(7, model);
            if let Some(dust) = world.things.make_shown(class, None, at) {
                dust.height = world.land.height_at(at) - DUST_DEPTH;
                dust.effect = Some(Effect::Passing { life: DUST_LIFE });
            }
        }
        _ => {}
    }
}

/// Makes what sets alight what burns in a cell, on its next turn.
pub(crate) fn kindling(world: &mut World, tribe: Option<Tribe>, at: WorldPos, height: i16) {
    let (things, land) = (&mut world.things, &world.land);
    if let Some(thing) = make(things, land, effect::KINDLING, tribe, at, height) {
        thing.effect = Some(Effect::Kindling);
    }
}

/// Raises dust round the foot of a stone coming out of the ground.
pub fn dust(world: &mut World, tribe: Option<Tribe>, at: WorldPos) {
    dust_lasting(world, tribe, at, 1);
}

/// The same, lasting so many times as long.
pub fn dust_lasting(world: &mut World, tribe: Option<Tribe>, at: WorldPos, times: i16) {
    let (things, land) = (&mut world.things, &world.land);
    if let Some(dust) = make(things, land, effect::DUST, tribe, at, 0) {
        dust.height = land.height_at(at) - DUST_DEPTH;
        dust.effect = Some(Effect::Passing {
            life: DUST_LIFE * times,
        });
    }
}

/// The height a levelling brings land to: the nearest multiple of 64 to
/// what is asked for (the lower when halfway), between 64 and 1024.
pub fn level_height(wanted: i32) -> i16 {
    let below = wanted & !0x3f;
    let above = (wanted + 0x3f) & !0x3f;
    let nearest = if wanted - below <= above - wanted {
        below
    } else {
        above
    };
    nearest.clamp(0x40, 0x400) as i16
}

/// The sound of Flatten's levelling as it starts.
const LEVELLING_STARTS: u16 = 0x9e;

/// Starts levelling the land round a place for a tribe, and gives the
/// thing that does it. A tribe has one levelling at a time: a second ends
/// as it starts, though it has taken a slot by then, and it is still
/// that slot which is given.
/// As [`start_levelling`], turning the wild men about it to the tribe
/// (flag 1 at `0x76`, `0x50c820`).
pub(crate) fn start_converting(world: &mut World, tribe: Tribe, at: WorldPos, height: i16) {
    let levelling = start_levelling(world, tribe, at, height);
    if let Some(Effect::Levelling { converts, .. }) = levelling
        .and_then(|id| world.things.get_mut(id))
        .and_then(|thing| thing.effect.as_mut())
    {
        *converts = true;
    }
}

pub fn start_levelling(
    world: &mut World,
    tribe: Tribe,
    at: WorldPos,
    height: i16,
) -> Option<ThingId> {
    let class = ThingClass::Marker(7, effect::LEVELLING);
    let id = world.things.make(class, Some(tribe), at)?.id;
    let state = &mut world.tribes[tribe.index()];
    if state.levelling {
        world.things.remove(id);
        return Some(id);
    }
    state.levelling = true;
    let height = level_height(height.max(world.land.height_at(at)) as i32);
    state.site_height = height;
    // It is heard as it starts (`0x50c780`; what the original then does
    // to its channel, `0x48a810`, is not followed).
    crate::sounds::at(world, at, LEVELLING_STARTS);
    let thing = world.things.get_mut(id)?;
    thing.height = height;
    thing.effect = Some(Effect::Levelling {
        turns: 0,
        reach: 0,
        orbit: 0,
        sparks: None,
        hurts: false,
        converts: false,
    });
    Some(id)
}

/// Takes an effect through one turn.
pub fn update(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    if crate::hatch::is(thing.class) {
        crate::hatch::turn(world, id);
        return;
    }
    // Effect 92 charges its tribe's spells on its first turn, and is
    // gone (state `0x4d` of `0x50a750`, to `0x41aeb0`).
    if thing.class == ThingClass::Marker(7, effect::REFILL) {
        if let Some(tribe) = thing.tribe {
            crate::mana::fill(world, tribe);
        }
        world.things.remove(id);
        return;
    }
    // One that uncovers the land (state 66) is gone on its first turn.
    // (What it uncovers for its player's view is not ported.)
    if thing.class == ThingClass::Marker(7, effect::UNCOVER) {
        world.things.remove(id);
        return;
    }
    match thing.effect {
        Some(Effect::Levelling { .. }) => level(world, id),
        // A spark goes when the one after it has gone.
        Some(Effect::Spark {
            next: Some(next), ..
        }) if world.things.get(next).is_none() => {
            world.things.remove(id);
        }
        Some(Effect::Trail { life, bearing }) => {
            if life <= 1 {
                world.things.remove(id);
            } else if let Some(thing) = world.things.get_mut(id) {
                thing.effect = Some(Effect::Trail {
                    life: life - 1,
                    bearing,
                });
            }
        }
        Some(Effect::Particle { .. }) => drift(world, id),
        Some(Effect::Kindling) => kindle(world, id),
        Some(Effect::Bolt { .. }) => bolt(world, id),
        Some(Effect::Firestorm { .. }) => firestorm(world, id),
        Some(Effect::Glow { .. }) => glow(world, id),
        Some(Effect::Eroding { .. }) => erosion(world, id),
        Some(Effect::Bridge { .. }) => crate::bridge::turn(world, id),
        Some(Effect::Quake { .. }) => crate::quake::turn(world, id),
        Some(Effect::Crack) => crate::quake::crack_turn(world, id),
        Some(Effect::Volcano { .. }) => crate::volcano::turn(world, id),
        Some(Effect::Charm) => crate::charms::turn(world, id),
        Some(Effect::Teleport { .. }) => crate::teleport::turn(world, id),
        Some(Effect::GhostArmy { .. }) => crate::ghosts::turn(world, id),
        Some(Effect::Hypnotise { .. }) => crate::hypnotise::turn(world, id),
        Some(Effect::Angel { .. }) => crate::angel::effect_turn(world, id),
        Some(Effect::Armageddon(_)) => crate::armageddon::turn(world, id),
        Some(Effect::Sinking { .. }) => crate::armageddon::sinking_turn(world, id),
        Some(Effect::Beacon { .. }) => crate::teleport::beacon_turn(world, id),
        Some(Effect::Mote { .. }) => crate::teleport::mote_turn(world, id),
        Some(Effect::Ripple { .. }) => crate::teleport::ripple_turn(world, id),
        Some(Effect::Swamp { .. }) => crate::swamp::turn(world, id),
        Some(Effect::Converting { .. }) => crate::convert::turn(world, id),
        Some(Effect::Halo { .. }) => crate::convert::halo_turn(world, id),
        Some(Effect::Vent { .. }) => crate::quake::vent_turn(world, id),
        Some(Effect::Whirlwind { .. }) => crate::whirlwind::turn(world, id),
        Some(Effect::Leaves { .. }) => crate::whirlwind::leaves_turn(world, id),
        Some(Effect::Swarm { .. }) => crate::swarm::turn(world, id),
        Some(Effect::Flattening { .. }) => flatten(world, id),
        Some(Effect::Strike { .. }) => strike(world, id),
        Some(Effect::Blast { .. }) => blast(world, id),
        Some(Effect::Channel { .. }) => crate::build::dig_channel(world, id),
        Some(Effect::Mark { life, shaken }) => {
            let ground = world.land.height_at(thing.pos);
            let Some(thing) = world.things.get_mut(id) else {
                return;
            };
            if shaken {
                thing.height = ground;
            }
            if life >= 0 && life - 1 <= 0 {
                world.things.remove(id);
            } else {
                thing.effect = Some(Effect::Mark {
                    life: if life >= 0 { life - 1 } else { life },
                    shaken: false,
                });
            }
        }
        Some(Effect::Streak { life, reach }) => {
            if life <= 1 {
                world.things.remove(id);
            } else if let Some(thing) = world.things.get_mut(id) {
                thing.effect = Some(Effect::Streak {
                    life: life - 1,
                    reach,
                });
            }
        }
        // One with no life set is there for good.
        Some(Effect::Passing { life }) if life >= 0 => {
            if life <= 1 {
                world.things.remove(id);
            } else if let Some(thing) = world.things.get_mut(id) {
                thing.effect = Some(Effect::Passing { life: life - 1 });
            }
        }
        Some(Effect::Sparkle { life }) => {
            if life <= 1 {
                world.things.remove(id);
            } else if let Some(thing) = world.things.get_mut(id) {
                thing.effect = Some(Effect::Sparkle { life: life - 1 });
            }
        }
        _ => {}
    }
}

/// How far above a burning person its smoke is made, and from how
/// many turns left to burn it is made with a glow too.
const SMOULDER_ABOVE: i16 = 0x10;
const SMOULDER_GLOWS: u8 = 9;

/// A burning person smokes (`0x4d9200`): a puff of debris (set up as the
/// debris where a spell comes down) and, with 9 or more turns left to
/// burn, a glow (model 10, which lasts as long), both held where they
/// are made above it. It has a turn less to burn.
pub(crate) fn smoulder(world: &mut World, thing: &mut Thing) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    let glows = person.burning >= SMOULDER_GLOWS;
    person.burning -= 1;
    let (at, height) = (thing.pos, thing.height + SMOULDER_ABOVE);
    let (things, land) = (&mut world.things, &world.land);
    let held = Drift {
        held: true,
        ..Drift::default()
    };
    if let Some(smoke) = make(things, land, effect::DEBRIS, None, at, height) {
        smoke.effect = Some(Effect::Particle {
            yaw: 0,
            pitch: 0,
            speed: SPELL_DEBRIS_SPEED,
            life: SPELL_DEBRIS_LIFE,
            fading: false,
            drift: held,
        });
    }
    if glows && let Some(glow) = make(things, land, effect::FOLLOWING, None, at, height) {
        glow.effect = Some(Effect::Particle {
            yaw: 0,
            pitch: 0,
            speed: 0,
            life: SPELL_DEBRIS_LIFE,
            fading: false,
            drift: Drift {
                steady: true,
                ..held
            },
        });
    }
}

/// A turn of a particle (`0x4e7a80`): a step the way it was sent, and a
/// turn nearer to fading or to being gone. The step is kept as its
/// velocity. One that something has thrown flies by its velocity first,
/// and falls; until it has landed and come to rest, that is all it
/// does, sliding downhill once it is down, and bouncing off buildings.
/// (The original also has it slide less on some kinds of ground.)
fn drift(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Particle {
        yaw,
        pitch,
        speed,
        mut life,
        mut fading,
        mut drift,
    }) = thing.effect
    else {
        return;
    };
    let land = &world.land;
    let (mut at, mut height) = (thing.pos, thing.height as i32);
    // One held does not move of itself at all.
    let moves = !drift.held;
    if moves && drift.thrown {
        drift.velocity = clamped(drift.velocity);
        let [x, y, z] = drift.velocity;
        at = at.offset(x, z);
        // It is put no lower than the ground there (`0x463750`).
        height = (height + y).max(land.height_at(at) as i32);
        drift.velocity[1] -= THROWN_GRAVITY;
        // Come into a building, it is taken back out.
        motion::back_out_of(land, &mut at, &mut drift.velocity, false);
    }
    let velocity = &mut drift.velocity;
    if !moves {
    } else if drift.lost_footing {
        if height <= land.height_at(at) as i32 {
            if drift.airborne && velocity[1] < -BOUNCING {
                velocity[1] = -velocity[1] >> 2;
            }
            drift.airborne = false;
            let (down_x, down_z) = motion::downhill(land, at);
            let friction = motion::friction(land, at);
            velocity[0] = motion::slowed(velocity[0] + down_x, friction);
            velocity[2] = motion::slowed(velocity[2] + down_z, friction);
        } else {
            // Nothing more pulls it down than its throw.
            drift.airborne = true;
            velocity[0] = motion::slowed(velocity[0], DRAG);
            velocity[2] = motion::slowed(velocity[2], DRAG);
        }
        *velocity = clamped(*velocity);
        let [x, y, z] = *velocity;
        at = at.offset(x, z);
        height += y;
        // Come into a building, it bounces off.
        motion::back_out_of(land, &mut at, velocity, true);
        let [x, _, z] = *velocity;
        // At rest on land, it has found its feet.
        let slow = x * x + z * z <= REST_PACE * REST_PACE + REST_PACE / 4;
        if !drift.airborne && land.is_ground(at) && slow {
            drift.lost_footing = false;
        }
    } else {
        // Half of the speed counts for the height. Nothing pulls it
        // down.
        let mut step = [0; 3];
        if speed >= 0 {
            if speed != 0 {
                step[1] = (cosine(pitch) * (speed >> 1)) >> 16;
                let along = (sine(pitch) * speed) >> 16;
                if along != 0 {
                    step[0] = (sine(yaw) * along) >> 16;
                    step[2] = (cosine(yaw) * along) >> 16;
                }
            }
            step = clamped([
                motion::slowed(step[0], DRAG),
                step[1],
                motion::slowed(step[2], DRAG),
            ]);
            at = at.offset(step[0], step[2]);
            height += step[1];
        }
        drift.airborne = height > land.height_at(at) as i32;
        if !drift.airborne {
            step[1] = 0;
        }
        *velocity = step;
    }
    let height = if moves {
        world.things.move_to(id, at);
        height.max(world.land.height_at(at) as i32) as i16
    } else {
        height as i16
    };
    if !fading {
        if life >= 0 {
            life -= 1;
            if life <= 0 && drift.vanishes {
                world.things.remove(id);
                return;
            }
            if life <= 0 {
                fading = true;
                life = FADING;
            }
        }
    } else {
        life -= 1;
        if life <= 0 {
            world.things.remove(id);
            return;
        }
    }
    if let Some(thing) = world.things.get_mut(id) {
        thing.height = height;
        thing.effect = Some(Effect::Particle {
            yaw,
            pitch,
            speed,
            life,
            fading,
            drift,
        });
    }
}

/// Keeps a particle's velocity within the most it moves in a turn.
fn clamped([x, y, z]: [i32; 3]) -> [i32; 3] {
    [
        x.clamp(-LONGEST_STEP, LONGEST_STEP),
        y.clamp(-FASTEST_RISE, FASTEST_RISE),
        z.clamp(-LONGEST_STEP, LONGEST_STEP),
    ]
}

fn level(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Levelling {
        mut turns,
        mut reach,
        mut orbit,
        mut sparks,
        hurts,
        converts,
    }) = thing.effect
    else {
        return;
    };
    let (at, height, tribe) = (thing.pos, thing.height, thing.tribe);

    if turns == 0 {
        reach = WIDENING;
        orbit = WIDENING;
        // The sparks start where the levelling is, evenly round the
        // circle, each naming the one made after it.
        let mut last: Option<ThingId> = None;
        for spark in 0..SPARKS {
            let class = ThingClass::Marker(7, effect::SPARK);
            let Some(made) = world.things.make(class, tribe, at) else {
                continue;
            };
            made.height = height - SPARKS_BELOW;
            made.effect = Some(Effect::Spark {
                bearing: (spark * 0x40) & 0x7ff,
                next: None,
            });
            let made = made.id;
            match last.and_then(|last| world.things.get_mut(last)) {
                Some(Thing {
                    effect: Some(Effect::Spark { next, .. }),
                    ..
                }) => *next = Some(made),
                _ => sparks = Some(made),
            }
            last = Some(made);
        }
    }

    // Grid points within reach are brought a step nearer its height. Each
    // cell's own point is the corner it is numbered by.
    let (cx, cz) = at.cell();
    let mut scenery = false;
    for (dx, dz) in rings::cells(0, LEVELLING_RINGS) {
        let (x, z) = (cx as i32 + dx, cz as i32 + dz);
        // Past the edge of the map it wraps round, as a position does.
        let corner = WorldPos::new(
            (x as u32).wrapping_mul(CELL_UNITS) as u16,
            (z as u32).wrapping_mul(CELL_UNITS) as u16,
        );
        let (far_x, far_z) = at.delta_to(corner);
        if far_x * far_x + far_z * far_z > reach as i32 * reach as i32 {
            continue;
        }
        // The land within two of the point is set up there and then
        // (`0x44fde0`).
        if world.land.dig(x, z, height, LEVELLING_STEP).0 {
            shake(world, x, z);
        }
        let (x, z) = (x.rem_euclid(128) as usize, z.rem_euclid(128) as usize);
        scenery |= in_cell_levelled(world, tribe, x, z, hurts, converts);
    }

    if turns < WIDENING_TURNS {
        reach = (reach + WIDENING).clamp(0, FURTHEST_REACH);
        orbit = (orbit + WIDENING).clamp(0, WIDEST_ORBIT);
    }

    // Each spark leaves a trail where it is and moves on round the circle.
    let mut next_spark = sparks;
    while let Some(spark) = next_spark {
        let Some(&Thing {
            pos,
            height: spark_height,
            effect: Some(Effect::Spark { bearing, next }),
            ..
        }) = world.things.get(spark)
        else {
            break;
        };
        // It is put at the spark's height after it is set up.
        if let Some(trail) = leave_trail(world, tribe, pos, bearing) {
            trail.height = spark_height;
        }
        let bearing = (bearing + SPARK_TURN) & 0x7ff;
        let to = at.offset(
            ((motion::sine(bearing) * orbit as i32) >> 16) as i16 as i32,
            ((motion::cosine(bearing) * orbit as i32) >> 16) as i16 as i32,
        );
        if let Some(thing) = world.things.get_mut(spark) {
            thing.effect = Some(Effect::Spark { bearing, next });
            thing.height = height;
        }
        world.things.move_to(spark, to);
        next_spark = next;
    }

    turns += 1;
    if turns >= LEVELLING_TURNS {
        let mut next_spark = sparks.take();
        while let Some(spark) = next_spark {
            next_spark = match world.things.remove(spark) {
                Some(Thing {
                    effect: Some(Effect::Spark { next, .. }),
                    ..
                }) => next,
                _ => None,
            };
        }
        if !scenery {
            if let Some(tribe) = tribe {
                world.tribes[tribe.index()].levelling = false;
            }
            world.things.remove(id);
            return;
        }
    }
    if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Levelling {
            turns,
            reach,
            orbit,
            sparks,
            hurts,
            converts,
        });
    }
}

/// What a levelling does to people in a cell in its reach, one after
/// another. One a shaman starts for a site turns wild men to its tribe.
/// One for a shaman coming back stings other tribes' braves, warriors,
/// preachers, spies and firewarriors not already stung, unless past
/// saving, and they lose half the life their kind is made with (a
/// shield keeps it off).
///
/// Trees, plants and wood in the cell keep the levelling going until they
/// are gone, and what of them burns and is not burning yet is set
/// alight, by a kindling of the levelling's tribe at the cell's corner.
/// Whether any scenery kept it going.
fn in_cell_levelled(
    world: &mut World,
    tribe: Option<Tribe>,
    x: usize,
    z: usize,
    hurts: bool,
    converts: bool,
) -> bool {
    let mut scenery = false;
    let corner = WorldPos::new(
        (x as u32 * CELL_UNITS) as u16,
        (z as u32 * CELL_UNITS) as u16,
    );
    let there: Vec<ThingId> = world.things.in_cell(x, z).collect();
    for other in there {
        let Some(mut thing) = world.things.get(other).cloned() else {
            continue;
        };
        if let ThingClass::Scenery(kind) = thing.class {
            if in_the_way_of_levelling(kind) {
                scenery = true;
                if world.rules.scenery_flags(kind) & pop_world::thing::scenery::BURNS != 0
                    && !burning(&thing)
                {
                    kindling(world, tribe, corner, 0);
                }
            }
            continue;
        }
        if !hurts && !converts {
            continue;
        }
        let (ThingClass::Person(kind), Some(person)) = (thing.class, thing.person) else {
            continue;
        };
        // A wild man joins the tribe, with a halo of the tribe's where he
        // stood besides his own brave's (`0x4d7fd0`).
        if thing.tribe.is_none() {
            if converts
                && kind == PersonKind::Wild
                && let Some(tribe) = tribe
            {
                crate::convert::convert(world, other, tribe);
                let _ = crate::convert::halo(world, Some(tribe), thing.pos, None);
            }
            continue;
        }
        if !hurts
            || thing.tribe == tribe
            || !matches!(
                kind,
                PersonKind::Brave
                    | PersonKind::Warrior
                    | PersonKind::Preacher
                    | PersonKind::Spy
                    | PersonKind::Firewarrior
            )
            || person.state == State::STUNG
        {
            continue;
        }
        if !people::past_saving(person.state) {
            people::enter(world, &mut thing, State::STUNG);
        }
        let by_how_much = world.rules.life[kind as usize] >> 1;
        melee::hurt(&world.rules, &mut thing, tribe, by_how_much, true);
        world.things.put_back(thing);
    }
    scenery
}

/// Leaves the trail of a spark where it is, on the ground (model 61, set
/// up in `0x509c10`).
fn leave_trail(
    world: &mut World,
    tribe: Option<Tribe>,
    at: WorldPos,
    bearing: i32,
) -> Option<&mut Thing> {
    let class = ThingClass::Marker(7, effect::TRAIL);
    let trail = world.things.make(class, tribe, at)?;
    trail.height = world.land.height_at(at);
    trail.effect = Some(Effect::Trail {
        life: TRAIL_LIFE,
        bearing,
    });
    Some(trail)
}

/// Tells everyone in the cells round a grid point that the ground there
/// has changed.
pub(crate) fn shake(world: &mut World, x: i32, z: i32) {
    shake_within(world, x, z, 1);
}

/// A jolt with flag 2 (`0x44f2f0`), from hot ground: each person in the
/// cells within `reach` of a point's own is scorched (flag 8 at `0x0c`),
/// all but the shaman of the tribe that heated it, and so is the wood
/// there; and so is a building that has taken one of the four cells
/// round each point, which then has that tribe as the one that burned it
/// (`0x408d00`). Every other thing gets the flag too, which nothing
/// else heeds; and a person who is of a tribe has that tribe as its
/// killer (`0x4da0d0`).
pub(crate) fn scorch_within(world: &mut World, x: i32, z: i32, reach: i32, tribe: Option<Tribe>) {
    for dz in -reach..=reach {
        for dx in -reach..=reach {
            let (px, pz) = (x + dx, z + dz);
            for (bx, bz) in [(px, pz), (px, pz - 1), (px - 1, pz - 1), (px - 1, pz)] {
                let Some(taken) = world.land.taken_by(bx, bz) else {
                    continue;
                };
                let built = world.land.built(bx, bz).is_some();
                if let Some(building) = world
                    .things
                    .get_mut(taken)
                    .and_then(|thing| thing.building.as_mut())
                {
                    building.scorched = true;
                    if built && tribe.is_some() {
                        building.burned_by = tribe;
                    }
                }
            }
            let (cx, cz) = (px.rem_euclid(128) as usize, pz.rem_euclid(128) as usize);
            let there: Vec<ThingId> = world.things.in_cell(cx, cz).collect();
            for id in there {
                let Some(thing) = world.things.get_mut(id) else {
                    continue;
                };
                let own_shaman =
                    thing.class == ThingClass::Person(PersonKind::Shaman) && thing.tribe == tribe;
                if let (ThingClass::Person(_), Some(motion)) = (thing.class, thing.motion.as_mut())
                    && !own_shaman
                {
                    motion.scorched = true;
                    if let (Some(person), Some(_), Some(heated)) =
                        (thing.person.as_mut(), thing.tribe, tribe)
                    {
                        person.killer = Some(heated);
                    }
                }
                if let Some(timber) = thing.timber.as_mut() {
                    timber.scorched = true;
                }
            }
        }
    }
}

/// The same for the things in the cells within `reach` of a point's own
/// (`0x44f2f0`); and for each of those points, the buildings that have
/// taken the four cells round it, whose ground there has moved under
/// them. The ground there is judged afresh first.
pub(crate) fn shake_within(world: &mut World, x: i32, z: i32, reach: i32) {
    world.land.look_again_round(x, z, reach);
    for dz in -reach..=reach {
        for dx in -reach..=reach {
            let (px, pz) = (x + dx, z + dz);
            let (cx, cz) = (px.rem_euclid(128) as usize, pz.rem_euclid(128) as usize);
            let mut there: Vec<ThingId> = world.things.in_cell(cx, cz).collect();
            for (cx, cz) in [(px, pz), (px, pz - 1), (px - 1, pz - 1), (px - 1, pz)] {
                let Some(taken) = world.land.taken_by(cx, cz) else {
                    continue;
                };
                // The ground of a cell a building stands on has moved
                // under it.
                if world.land.standing(cx, cz) {
                    world.land.mark_moved_under(cx, cz, true);
                }
                there.push(taken);
            }
            for id in there {
                let Some(thing) = world.things.get_mut(id) else {
                    continue;
                };
                if let Some(building) = thing.building.as_mut() {
                    building.shaken = true;
                }
                if let Some(shape) = thing.shape.as_mut() {
                    shape.jolted = true;
                }
                if let Some(motion) = thing.motion.as_mut() {
                    motion.shaken = true;
                }
                if let Some(stone) = thing.stone.as_mut() {
                    stone.shaken = true;
                }
                if let Some(timber) = thing.timber.as_mut() {
                    timber.shaken = true;
                }
                if let Some(head) = thing.head.as_mut() {
                    head.jolted = true;
                }
                if let Some(rock) = thing.rock.as_mut() {
                    rock.shaken = true;
                }
                if let Some(vehicle) = thing.vehicle.as_mut() {
                    vehicle.shaken = true;
                }
                if let Some(flame) = thing.flame.as_mut() {
                    flame.shaken = true;
                }
                if let Some(Effect::Mark { shaken, .. }) = thing.effect.as_mut() {
                    *shaken = true;
                }
            }
        }
    }
    crate::wood::look_again_near(world, x, z, reach);
}

/// Whether a levelling waits for a piece of scenery to go.
fn in_the_way_of_levelling(kind: pop_world::SceneryKind) -> bool {
    use pop_world::SceneryKind::*;
    !matches!(kind, Fire | ReincarnationPillar | Rock)
}

/// Has the player's view shake by at least so much this turn (`0x89ce82`).
pub(crate) fn shake_view(world: &mut World, by: i32) {
    if (world.shake as i32) < by {
        world.shake = by as u8;
    }
}

/// How much a rumbling effect shakes the view with so many turns left of
/// `lasts` (an earthquake's, `0x50da36`, and a volcano's, `0x50e0ff`): the
/// sine of a half turn's share, rising to the middle and falling again,
/// times `most`.
pub(crate) fn rumble(turns: i16, lasts: i32, most: i32) -> i32 {
    let turns = turns as i32;
    let into = if turns > lasts / 2 {
        lasts - turns
    } else {
        turns
    };
    (crate::motion::sine((into << 9) / lasts) * most) >> 16
}
