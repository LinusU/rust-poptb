//! What effects do in a turn.
//!
//! "Effect" is the original's word for a thing that is there to do
//! something for a while: what a spell does to the world, but also the
//! lights and smoke that go with it. They are things like any other, with
//! slots and turns, because some of them change the world.

use pop_world::thing::effect;
use pop_world::{CELL_UNITS, Effect, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::{motion, rings};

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

/// Starts levelling the land round a place for a tribe. A tribe has one
/// levelling at a time: a second ends as it starts, though it has taken a
/// slot by then.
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
        return None;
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
        _ => {}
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
fn shake(world: &mut World, x: i32, z: i32) {
    for (dx, dz) in rings::cells(0, 1) {
        let (cx, cz) = (
            (x + dx).rem_euclid(128) as usize,
            (z + dz).rem_euclid(128) as usize,
        );
        let there: Vec<ThingId> = world.things.in_cell(cx, cz).collect();
        for id in there {
            if let Some(motion) = world
                .things
                .get_mut(id)
                .and_then(|thing| thing.motion.as_mut())
            {
                motion.shaken = true;
            }
        }
    }
}

/// Whether a levelling waits for a piece of scenery to go.
fn in_the_way_of_levelling(kind: pop_world::SceneryKind) -> bool {
    use pop_world::SceneryKind::*;
    !matches!(kind, Fire | ReincarnationPillar | Rock)
}

use pop_world::Thing;
