//! What effects do in a turn.
//!
//! "Effect" is the original's word for a thing that is there to do
//! something for a while: what a spell does to the world, but also the
//! lights and smoke that go with it. They are things like any other, with
//! slots and turns, because some of them change the world.

use pop_world::thing::effect;
use pop_world::{
    CELL_UNITS, Effect, Land, Thing, ThingClass, ThingId, Things, Tribe, World, WorldPos,
};

use crate::motion::{self, cosine, sine};
use crate::rings;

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

/// Makes an effect. No effect starts out below the ground.
fn make<'a>(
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
        spark.effect = Some(Effect::Passing { life: SPARKLE_LIFE });
    }
}

/// Throws debris out from above a place, every way: what shows where a
/// stone of a site comes out of the ground, or goes.
pub fn burst(world: &mut World, tribe: Option<Tribe>, at: WorldPos, height: i16) {
    let (things, land) = (&mut world.things, &world.land);
    let Some(burst) = make(things, land, effect::BURST, tribe, at, height) else {
        return;
    };
    burst.height += BURST_HEIGHT;
    burst.effect = Some(Effect::Passing { life: BURST_LIFE });
    let height = burst.height;
    for _ in 0..BURST_DEBRIS {
        // Nothing is drawn for a piece there was no room for.
        let Some(piece) = make(things, land, effect::DEBRIS, tribe, at, height) else {
            continue;
        };
        let life = (world.random.next() % 2) as i16 + 1;
        let pitch = (world.random.next() & 0x7ff) as i32;
        let yaw = (world.random.next() & 0x7ff) as i32;
        piece.effect = Some(Effect::Particle {
            yaw,
            pitch,
            speed: DEBRIS_SPEED,
            life,
            fading: false,
        });
    }
}

/// How long the dust where one comes down from the air rises, and how
/// fast (set up at `0x50c380`).
const LANDING_DUST_LIFE: i16 = 4;
const LANDING_DUST_SPEED: i32 = 20;

/// Raises dust where one comes down from the air: a piece of debris that
/// rises straight up and fades. Nothing in it draws from the game's seed.
pub fn landing_dust(world: &mut World, tribe: Option<Tribe>, at: WorldPos, height: i16) {
    let (things, land) = (&mut world.things, &world.land);
    if let Some(dust) = make(things, land, effect::DEBRIS, tribe, at, height) {
        dust.effect = Some(Effect::Particle {
            yaw: 0,
            pitch: 0,
            speed: LANDING_DUST_SPEED,
            life: LANDING_DUST_LIFE,
            fading: false,
        });
    }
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
        });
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

/// Raises dust round the foot of a stone coming out of the ground.
pub fn dust(world: &mut World, tribe: Option<Tribe>, at: WorldPos) {
    let (things, land) = (&mut world.things, &world.land);
    if let Some(dust) = make(things, land, effect::DUST, tribe, at, 0) {
        dust.height = land.height_at(at) - DUST_DEPTH;
        dust.effect = Some(Effect::Passing { life: DUST_LIFE });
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

/// Starts levelling the land round a place for a tribe, and gives the
/// thing that does it. A tribe has one levelling at a time: a second ends
/// as it starts, though it has taken a slot by then, and it is still
/// that slot which is given.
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
    let thing = world.things.get_mut(id)?;
    thing.height = height;
    thing.effect = Some(Effect::Levelling {
        turns: 0,
        reach: 0,
        orbit: 0,
        sparks: None,
    });
    Some(id)
}

/// Takes an effect through one turn.
pub fn update(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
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
        Some(Effect::Channel { .. }) => crate::build::dig_channel(world, id),
        // One with no life set is there for good.
        Some(Effect::Passing { life }) if life >= 0 => {
            if life <= 1 {
                world.things.remove(id);
            } else if let Some(thing) = world.things.get_mut(id) {
                thing.effect = Some(Effect::Passing { life: life - 1 });
            }
        }
        _ => {}
    }
}

/// A turn of a particle: a step the way it was thrown, and a turn nearer
/// to fading or to being gone.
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
    }) = thing.effect
    else {
        return;
    };
    let (mut at, mut height) = (thing.pos, thing.height as i32);
    if speed >= 0 {
        // Half of the speed counts for the height. Nothing pulls it down.
        let mut step = [0; 3];
        if speed != 0 {
            step[1] = (cosine(pitch) * (speed >> 1)) >> 16;
            let along = (sine(pitch) * speed) >> 16;
            if along != 0 {
                step[0] = (sine(yaw) * along) >> 16;
                step[2] = (cosine(yaw) * along) >> 16;
            }
        }
        let slowed = |along: i32| {
            let along = if along.abs() >= DRAG {
                along - DRAG * along.signum()
            } else {
                0
            };
            along.clamp(-LONGEST_STEP, LONGEST_STEP)
        };
        at = at.offset(slowed(step[0]), slowed(step[2]));
        height += step[1].clamp(-FASTEST_RISE, FASTEST_RISE);
    }
    let height = height.max(world.land.height_at(at) as i32) as i16;
    world.things.move_to(id, at);
    if !fading {
        if life >= 0 {
            life -= 1;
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
        });
    }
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
        let corner = WorldPos::new(
            (x as u32 * CELL_UNITS) as u16,
            (z as u32 * CELL_UNITS) as u16,
        );
        let (far_x, far_z) = at.delta_to(corner);
        if far_x * far_x + far_z * far_z > reach as i32 * reach as i32 {
            continue;
        }
        if world.land.step_height(x, z, height, LEVELLING_STEP) {
            shake(world, x, z);
        }
        // Trees, plants and wood in the cell keep the levelling going
        // until they are gone. (The original also sets them alight, and
        // turns wild men to the tribe; neither is in the simulation yet.)
        let (x, z) = (x.rem_euclid(128) as usize, z.rem_euclid(128) as usize);
        scenery |= world
            .things
            .in_cell(x, z)
            .filter_map(|there| world.things.get(there))
            .any(|there| match there.class {
                ThingClass::Scenery(kind) => in_the_way_of_levelling(kind),
                _ => false,
            });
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
        let class = ThingClass::Marker(7, effect::TRAIL);
        if let Some(trail) = world.things.make(class, tribe, pos) {
            trail.height = spark_height;
            trail.effect = Some(Effect::Trail {
                life: TRAIL_LIFE,
                bearing,
            });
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
        });
    }
}

/// Tells everyone in the cells round a grid point that the ground there
/// has changed.
pub(crate) fn shake(world: &mut World, x: i32, z: i32) {
    shake_within(world, x, z, 1);
}

/// The same for the things in the cells within `reach` of a point's own
/// (`0x44f2f0`); and for each of those points, the buildings that have
/// taken the four cells round it.
pub(crate) fn shake_within(world: &mut World, x: i32, z: i32, reach: i32) {
    for dz in -reach..=reach {
        for dx in -reach..=reach {
            let (px, pz) = (x + dx, z + dz);
            let (cx, cz) = (px.rem_euclid(128) as usize, pz.rem_euclid(128) as usize);
            let mut there: Vec<ThingId> = world.things.in_cell(cx, cz).collect();
            there.extend(
                [(px, pz), (px, pz - 1), (px - 1, pz - 1), (px - 1, pz)]
                    .into_iter()
                    .filter_map(|(cx, cz)| world.land.taken_by(cx, cz)),
            );
            for id in there {
                let Some(thing) = world.things.get_mut(id) else {
                    continue;
                };
                if let Some(building) = thing.building.as_mut() {
                    building.shaken = true;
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
