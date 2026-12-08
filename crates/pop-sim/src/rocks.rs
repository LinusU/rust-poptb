//! Rocks (scenery model 13; set up at `0x4a5ef0`, turn at `0x4a6480`),
//! which a volcano throws up. A rock rolls the way it was sent until it
//! slows to a stop, slides off ground too steep to lie on, sinks into
//! the sea, and is gone some while after it has come to lie still.

use pop_world::{Rock, RockState, SceneryKind, ThingClass, ThingId, World, WorldPos};

use crate::motion::{self, bearing, cosine, sine};

/// A rock's row of movement (kind 11 of the table at `0x5a7b94`): how
/// slowly it slides before it lies still, how far it moves in a turn at
/// most, how fast it falls at most, how uneven the ground under it can
/// be before it slides, how hard it is pulled down, and how much the
/// ground slows it, on land all over and on any other kind of cell
/// (`0x5aa328`), the sea among them.
const PACE: i32 = 4;
const LONGEST_STEP: i32 = 192;
const FASTEST_FALL: i32 = 512;
const STEEPEST: i32 = 24;
const GRAVITY: i32 = 32;
const FRICTION: i32 = 8;
const SHORE_FRICTION: i32 = 72;
/// How much the air slows it.
const DRAG: i32 = 2;
/// How fast it must fall for it to bounce.
const BOUNCING: i32 = 0x40;
/// Rolling, it keeps 22 32nds of its speed a turn, and lies still at 2.
const KEEPS: i32 = 22;
const STOPPED: i16 = 2;
/// The turns it lies before it is gone (`0x7c`).
const LIES: i16 = 0x80;
/// How fast it sinks into the sea, and how far under the ground it is
/// gone (its row of the scenery table, `0x5a79bc` and `0x5a79be`).
const SINKS_BY: i16 = 64;
const SUNK: i32 = 192;

/// Whether the ground under a position is too uneven for a rock to lie
/// on (`0x4e90e0`, its row having bit 8).
fn too_steep(world: &World, at: WorldPos) -> bool {
    world.land.unevenness_at(at) > STEEPEST
}

/// Makes a rock where something throws it, at that height
/// (`0x4ed8a0`, `0x4a5ef0`). It is put in the middle of its cell, owned
/// by nobody, rolling (which draws its speed, `0x80` and `& 0x7f`);
/// then, the ground having changed under it, on ground too steep it
/// slides, which draws its speed again, and otherwise lies on it. Then
/// it is put at a spot of its cell by the next two draws (`& 0x1ff`
/// along x, then z), which are not drawn, and slides if that is too
/// steep.
pub fn make(world: &mut World, at: WorldPos, height: i16) {
    let at = WorldPos::new((at.x & 0xfe00) + 0x100, (at.z & 0xfe00) + 0x100);
    let mut rock = Rock {
        state: RockState::Rolling,
        speed: 0,
        velocity: [0; 3],
        sliding: false,
        airborne: false,
        shaken: true,
        thrown: false,
        left: 0,
    };
    let mut height = height;
    enter(world, &mut rock, &mut height, at, RockState::Rolling);
    settle(world, &mut rock, &mut height, at);
    let mut peek = world.random;
    let (along_x, along_z) = (peek.next(), peek.next());
    let at = WorldPos::new(
        (at.x & !0x1ff) | (along_x as u16 & 0x1ff),
        (at.z & !0x1ff) | (along_z as u16 & 0x1ff),
    );
    if too_steep(world, at) {
        rock.sliding = true;
    }
    if let Some(thing) = world
        .things
        .make(ThingClass::Scenery(SceneryKind::Rock), None, at)
    {
        thing.height = height;
        thing.rock = Some(rock);
    }
}

/// A rock begins to do something else (`0x4a6210`). Rolling, it draws
/// its speed; lying or sinking, it is on the ground.
fn enter(world: &mut World, rock: &mut Rock, height: &mut i16, at: WorldPos, state: RockState) {
    rock.state = state;
    match state {
        RockState::Rolling => rock.speed = (world.random.next() & 0x7f) as i16 + 0x80,
        RockState::Lying | RockState::Sinking => {
            *height = world.land.height_at(at);
            rock.airborne = false;
        }
    }
}

/// What a rock does when the ground under it has changed (`0x4a80b0`):
/// on ground too steep it slides, rolling again; otherwise it lies on
/// the ground. Thrown, it slides, rolling again (another draw). Then, on
/// the ground where there is none to stand on, it sinks.
fn settle(world: &mut World, rock: &mut Rock, height: &mut i16, at: WorldPos) {
    if !rock.shaken && !rock.thrown {
        return;
    }
    if std::mem::take(&mut rock.shaken) {
        if too_steep(world, at) {
            rock.sliding = true;
            enter(world, rock, height, at, RockState::Rolling);
        } else {
            rock.sliding = false;
            *height = world.land.height_at(at);
            rock.airborne = false;
        }
    }
    if std::mem::take(&mut rock.thrown) {
        rock.sliding = true;
        enter(world, rock, height, at, RockState::Rolling);
    }
    if !rock.airborne && !world.land.is_ground(at) {
        enter(world, rock, height, at, RockState::Sinking);
    }
}

/// A turn of a rock.
///
/// * Rolling (state 7), it moves (`0x4e7a80`). Then, on the ground and
///   not sliding, it keeps 22 32nds of its speed, rounded down, and at
///   2 or less it lies still, for `0x80` turns, as if the ground had
///   changed under it.
/// * Lying (state 1, `0x4a6f40`), at sea level the ground has changed
///   under it, and it does what it does then (see [`settle`]). Its turns
///   to lie go down; at 0 it is gone (`0x4a6e20`).
/// * Sinking (state 2, `0x4a6fd0`), where there is ground to stand on
///   it lies still; elsewhere it goes 64 down, and is gone once it is
///   192 under the ground.
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(mut rock) = thing.rock else {
        return;
    };
    let (mut at, mut height) = (thing.pos, thing.height);
    match rock.state {
        RockState::Rolling => {
            (at, height) = roll(world, &mut rock, at, height);
            world.things.move_to(id, at);
            if !rock.sliding && !rock.airborne {
                rock.speed = (rock.speed as i32 * KEEPS / 32) as i16;
                if rock.speed <= STOPPED {
                    rock.shaken = true;
                    enter(world, &mut rock, &mut height, at, RockState::Lying);
                    rock.left = LIES;
                }
            }
        }
        RockState::Lying => {
            if height == 0 {
                rock.shaken = true;
            }
            settle(world, &mut rock, &mut height, at);
            if rock.left != 0 {
                rock.left -= 1;
                if rock.left == 0 {
                    world.things.remove(id);
                    return;
                }
            }
        }
        RockState::Sinking => {
            if world.land.is_ground(at) {
                enter(world, &mut rock, &mut height, at, RockState::Lying);
            } else {
                height -= SINKS_BY;
                if height as i32 <= world.land.height_at(at) as i32 - SUNK {
                    world.things.remove(id);
                    return;
                }
            }
        }
    }
    if let Some(thing) = world.things.get_mut(id) {
        thing.height = height;
        thing.rock = Some(rock);
    }
}

/// Moves a rolling rock (`0x4e7a80`, with its row of movement).
///
/// Not sliding, it rolls at its speed towards the corner of the map at
/// height 0, which is where it is sent (its `0x57`, never set): its
/// velocity along x and z is that step, and its rise or fall that of
/// its last turn and half the step, less the pull down; then slowed by 2
/// along x and z. On the ground it does not rise or fall.
///
/// Sliding, on the ground it bounces if it came down fast, and the
/// ground pushes it downhill (`0x4ebc20`) and slows it; in the air it is
/// pulled down, and slowed by 2. Where it can lie, it stops sliding once
/// it slides no faster than its pace (`0x4e9160`).
///
/// Thrown, it is backed out of any building or stone head it has come
/// into after its thrown move, and sliding, after its move, turning back
/// (`0x4e9be0`).
fn roll(world: &World, rock: &mut Rock, at: WorldPos, height: i16) -> (WorldPos, i16) {
    let land = &world.land;
    let slowed = |along: i32, by: i32| {
        if along.abs() < by {
            0
        } else if along >= 1 {
            along - by
        } else {
            along + by
        }
    };
    let clamped = |[x, y, z]: [i32; 3]| {
        [
            x.clamp(-LONGEST_STEP, LONGEST_STEP),
            y.clamp(-FASTEST_FALL, FASTEST_FALL),
            z.clamp(-LONGEST_STEP, LONGEST_STEP),
        ]
    };
    let mut height = height as i32;
    let velocity = &mut rock.velocity;
    // Thrown, it flies by its velocity first, no lower than the ground,
    // and falls faster.
    let mut at = at;
    if rock.thrown {
        *velocity = clamped(*velocity);
        at = at.offset(velocity[0], velocity[2]);
        height += velocity[1];
        velocity[1] -= GRAVITY;
        motion::back_out_of(land, &mut at, velocity, false);
        height = height.max(land.height_at(at) as i32);
    }
    let at = if !rock.sliding {
        // What it rose or fell by is kept, but nothing else.
        velocity[0] = 0;
        velocity[2] = 0;
        let speed = rock.speed as i32;
        if speed >= 0 {
            let (dx, dz) = at.delta_to(WorldPos::new(0, 0));
            let yaw = bearing(dx, dz);
            let pitch = bearing(dx.abs().max(dz.abs()), -2 * height);
            if speed != 0 {
                velocity[1] += (cosine(pitch) * (speed >> 1)) >> 16;
                let along = (sine(pitch) * speed) >> 16;
                if along != 0 {
                    velocity[0] = (sine(yaw) * along) >> 16;
                    velocity[2] = (cosine(yaw) * along) >> 16;
                }
            }
            velocity[1] -= GRAVITY;
            velocity[0] = slowed(velocity[0], DRAG);
            velocity[2] = slowed(velocity[2], DRAG);
            *velocity = clamped(*velocity);
            height += velocity[1];
        }
        let at = at.offset(velocity[0], velocity[2]);
        rock.airborne = true;
        if height <= land.height_at(at) as i32 {
            rock.airborne = false;
            velocity[1] = 0;
        }
        at
    } else {
        if height <= land.height_at(at) as i32 {
            if rock.airborne && velocity[1] < -BOUNCING {
                velocity[1] = -velocity[1] >> 2;
            }
            rock.airborne = false;
            let (down_x, down_z) = motion::downhill(land, at);
            velocity[0] += down_x;
            velocity[2] += down_z;
            let (cx, cz) = at.cell();
            let friction = if land.is_all_land(cx as i32, cz as i32) {
                FRICTION
            } else {
                SHORE_FRICTION
            };
            velocity[0] = slowed(velocity[0], friction);
            velocity[2] = slowed(velocity[2], friction);
        } else {
            rock.airborne = true;
            velocity[1] -= GRAVITY;
            velocity[0] = slowed(velocity[0], DRAG);
            velocity[2] = slowed(velocity[2], DRAG);
        }
        *velocity = clamped(*velocity);
        let mut at = at.offset(velocity[0], velocity[2]);
        height += velocity[1];
        motion::back_out_of(land, &mut at, velocity, true);
        let [x, _, z] = *velocity;
        if !rock.airborne && !too_steep(world, at) && x * x + z * z <= PACE * PACE + PACE / 4 {
            rock.sliding = false;
        }
        at
    };
    let height = height.max(land.height_at(at) as i32) as i16;
    (at, height)
}
