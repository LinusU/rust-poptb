//! Teleport (effect model 88, state 73; turn at `0x515180`): a light
//! comes down where it is (model 72), with motes going round it (model
//! 70) and ripples going out through the land where it reaches the
//! ground (model 69); after a while, the sooner the higher the ground,
//! its tribe's shaman is brought to it.

use pop_world::thing::effect;
use pop_world::{Effect, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::motion::{cosine, sine};
use crate::volcano::{apart, cell, half_cells};

/// From its eighth turn to its twelfth, the least height of the ground
/// under it on which the shaman is brought on that turn.
const BRINGS_AT: [i16; 5] = [0x334, 0x268, 0x19c, 0xd0, 0];
/// How many rows and columns of debris are thrown up round where the
/// shaman was, each somewhere in her cell.
const DEBRIS_ROWS: usize = 9;

/// How high the beacon starts, and how far it comes down each turn; how
/// far above the ground it sends out ripples, and how far below it it
/// goes.
const BEACON_FROM: i16 = 0x800;
const BEACON_FALLS: i16 = 0x100;
const BEACON_ABOVE: i16 = 2;
/// The motes it sends round it on its first turn: at the angles up from
/// `0xaa` below `0x400`, and round from 0 below a full turn, in steps of
/// these; how far from the beacon, and how far round they go each turn.
const MOTE_UP_STEP: usize = 0xaa;
const MOTE_UP_BELOW: i32 = 0x400;
const MOTE_ROUND_STEP: usize = 0x155;
const MOTE_OUT: i32 = 0x200;
const MOTE_GOES_ROUND: i32 = 0x40;
/// A mote that flies off: how fast along the ground at least, and up,
/// each with a draw `& 0x7f` more, and how much it falls each turn.
const MOTE_SPEED: i32 = 0x60;
const MOTE_RISE: i16 = 0x100;
const MOTE_FALLS: i16 = 0x20;

/// A ripple: how high it raises its first ring, how much less each ring
/// after, how many turns it raises rings for, and how many it lasts.
const RIPPLE_RISE: i16 = 0x40;
const RIPPLE_LESS: i16 = 8;
const RIPPLE_RAISES: i16 = 7;
const RIPPLE_LASTS: i16 = 8;
/// How far out a ring is for each ring out, and how far either side of
/// that a grid point is raised.
const RING_APART: i32 = 0x100;
const RING_WIDTH: i32 = 0x1ff;
const HIGHEST: i32 = 0x400;

/// Makes a Teleport where it comes down.
pub fn make(world: &mut World, tribe: Tribe, at: WorldPos, height: i16) {
    let ground = world.land.height_at(at);
    let Some(thing) = world
        .things
        .make(ThingClass::Marker(7, effect::TELEPORT), Some(tribe), at)
    else {
        return;
    };
    thing.height = height.max(ground);
    thing.effect = Some(Effect::Teleport { turns: 0 });
}

/// A turn of Teleport (`0x515180`). Its turns go up; on its first it
/// makes a beacon where it is. From its eighth to its twelfth it brings
/// the shaman if it stands high enough for that turn (see [`BRINGS_AT`]);
/// after that it would wait for good.
///
/// Bringing her: with no shaman it just goes. Otherwise 81 pieces of
/// debris rise from her cell (two draws a piece, `& 0x1ff` into the cell
/// along x and z, on the ground). She is moved to the Teleport and is to
/// rest in its cell, on no spot; she is put straight into the default
/// state of her kind, without what going into it does; she stops, is
/// sent straight to where she is, and aims the way she is heading. Then
/// it goes.
///
/// Not ported, there being none in the recording: taking her out of a
/// building or vehicle she is in, putting her on a building in the cell
/// it is in, the state 39 she is put in with bit 2 of `0x89d17c` set,
/// and putting her into a vehicle of her tribe in its cell.
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(Effect::Teleport { turns }) = thing.effect else {
        return;
    };
    let turns = turns + 1;
    thing.effect = Some(Effect::Teleport { turns });
    let (at, height, tribe) = (thing.pos, thing.height, thing.tribe);
    let Some(tribe) = tribe else {
        return;
    };
    let brings = match turns {
        1 => {
            beacon(world, tribe, at);
            false
        }
        8..=12 => height >= BRINGS_AT[turns as usize - 8],
        _ => false,
    };
    if !brings {
        return;
    }
    let Some(shaman) = crate::spells::shaman(world, tribe) else {
        world.things.remove(id);
        return;
    };
    let Some(mut her) = world.things.get(shaman).cloned() else {
        return;
    };
    debris_in_cell(world, tribe, her.pos);
    her.pos = at;
    her.height = height;
    crate::spells::rest_here(&mut her, at);
    if let (pop_world::ThingClass::Person(kind), Some(person)) = (her.class, her.person.as_mut()) {
        person.came_from = person.state;
        person.state = crate::people::default_state(world, kind);
    }
    crate::fights::stop(&mut her);
    crate::build::go_straight(world, &mut her, at);
    if let Some(motion) = her.motion.as_mut() {
        motion.aim = pop_world::Aim::Facing(motion.heading);
        motion.re_aim = true;
    }
    world.things.put_back(her);
    world.things.remove(id);
}

/// Throws up 81 pieces of debris (model 3, set up at `0x50bf60`) in the
/// cell a place is in, nine by nine: each two draws, `& 0x1ff` into the
/// cell along x and then z, on the ground there.
pub(crate) fn debris_in_cell(world: &mut World, tribe: Tribe, at: WorldPos) {
    for _ in 0..DEBRIS_ROWS * DEBRIS_ROWS {
        let x = (world.random.next() & 0x1ff) as u16 + (at.x & 0xfe00);
        let z = (world.random.next() & 0x1ff) as u16 + (at.z & 0xfe00);
        let place = WorldPos::new(x, z);
        let ground = world.land.height_at(place);
        crate::effects::landing_dust(world, Some(tribe), place, ground);
    }
}

/// Makes the beacon (model 72, set up in `0x509c10`): high above the
/// place.
pub(crate) fn beacon(world: &mut World, tribe: Tribe, at: WorldPos) -> Option<ThingId> {
    let thing = world
        .things
        .make(ThingClass::Marker(7, effect::BEACON), Some(tribe), at)?;
    thing.height = BEACON_FROM;
    thing.effect = Some(Effect::Beacon { turns: 0 });
    Some(thing.id)
}

/// A turn of a beacon (`0x514f60`). On its first it sends out 42 motes
/// (model 70) round it, six angles up by seven round. Each turn it comes
/// down `0x100`; once it is less than 2 above the ground it sends out a
/// ripple (model 69) on the ground where it is, until it is more than
/// `0x1fe` below the ground, when it goes.
///
/// The original also draws from another seed (`0x89bc72`) how each mote
/// looks.
pub fn beacon_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(Effect::Beacon { turns }) = thing.effect else {
        return;
    };
    thing.effect = Some(Effect::Beacon { turns: turns + 1 });
    let (at, tribe) = (thing.pos, thing.tribe);
    if turns == 0 {
        let height = thing.height;
        for up in (MOTE_UP_STEP as i32..MOTE_UP_BELOW).step_by(MOTE_UP_STEP) {
            for round in (0..0x800).step_by(MOTE_ROUND_STEP) {
                let Some(mote) = world
                    .things
                    .make(ThingClass::Marker(7, effect::MOTE), tribe, at)
                else {
                    continue;
                };
                mote.height = height;
                mote.effect = Some(Effect::Mote {
                    around: Some(id),
                    round,
                    up,
                    flying: None,
                });
            }
        }
    }
    let ground = world.land.height_at(at);
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    thing.height -= BEACON_FALLS;
    let height = thing.height;
    if height >= ground + BEACON_ABOVE {
        return;
    }
    if height < ground - 2 * BEACON_FALLS + BEACON_ABOVE {
        world.things.remove(id);
        return;
    }
    ripple(world, tribe, at);
}

/// A turn of a mote (`0x514d00`). While its beacon is there it goes round
/// it, `0x200` from it at its angle up (less a quarter turn) and round,
/// and its angle round goes on `0x40`. Once the beacon has gone it flies
/// off: on the first turn without it, three draws: how fast along the
/// ground (`0x60` and `& 0x7f`), which way (`& 0x7ff`) and how fast up
/// (`0x100` and `& 0x7f`). Each turn it then falls `0x20` faster, and
/// once it is below the ground it goes.
pub fn mote_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Mote {
        around,
        round,
        up,
        flying,
    }) = thing.effect
    else {
        return;
    };
    let beacon = around
        .and_then(|around| world.things.get(around))
        .map(|beacon| (beacon.pos, beacon.height));
    if let Some((centre, height)) = beacon {
        let tilt = (up - 0x200).rem_euclid(0x800);
        let along = (cosine(tilt) * MOTE_OUT) >> 16;
        let to = centre.offset(
            ((cosine(round) * along) >> 16) as i16 as i32,
            ((sine(round) * along) >> 16) as i16 as i32,
        );
        let height = height.wrapping_add(((sine(tilt) * MOTE_OUT) >> 17) as i16);
        world.things.move_to(id, to);
        if let Some(thing) = world.things.get_mut(id) {
            thing.height = height;
            thing.effect = Some(Effect::Mote {
                around,
                round: (round + MOTE_GOES_ROUND) & 0x7ff,
                up,
                flying,
            });
        }
        return;
    }
    let mut velocity = match flying {
        Some(velocity) => velocity,
        None => {
            let speed = (world.random.next() & 0x7f) as i32 + MOTE_SPEED;
            let way = (world.random.next() & 0x7ff) as i32;
            let x = ((sine(way) * speed) >> 16) as i16;
            let z = ((cosine(way) * speed) >> 16) as i16;
            let rise = (world.random.next() & 0x7f) as i16 + MOTE_RISE;
            [x, rise, z]
        }
    };
    velocity[1] -= MOTE_FALLS;
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let to = thing.pos.offset(velocity[0] as i32, velocity[2] as i32);
    let height = thing.height.wrapping_add(velocity[1]);
    thing.effect = Some(Effect::Mote {
        around: None,
        round,
        up,
        flying: Some(velocity),
    });
    if height < world.land.height_at(to) {
        world.things.remove(id);
        return;
    }
    world.things.move_to(id, to);
    if let Some(thing) = world.things.get_mut(id) {
        thing.height = height;
    }
}

/// Makes a ripple (model 69, set up at `0x514970`) at the grid point of
/// the half cell a place is in, heard as it is (sound `0xda`).
fn ripple(world: &mut World, tribe: Option<Tribe>, at: WorldPos) {
    let ground = world.land.height_at(at);
    if let Some(thing) = world
        .things
        .make(ThingClass::Marker(7, effect::RIPPLE), tribe, at)
    {
        thing.height = ground;
        thing.effect = Some(Effect::Ripple {
            turns: 0,
            ring: 1,
            rise: RIPPLE_RISE,
            from: half_cells(at),
        });
        crate::sounds::at(world, at, RIPPLE_SOUND);
    }
}

/// The sound of a ripple as it is made.
const RIPPLE_SOUND: u16 = 0xda;

/// A turn of a ripple (`0x5149f0`). For its first nine turns it lowers
/// the ring it raised last (from its second ring on), and for the first
/// eight it then raises the next ring out `8` less high than the last,
/// `0x38` for the first. A ring `n` out is the grid points of the square
/// `n + 2` before its own to `n + 1` after that are nearer than `0x200 *
/// n` (`0x450370`), and within `0x1ff` of `0x100 * n`; a point is only
/// raised if it is above 0. Every point of the square nearer than that
/// is kept within 0 and `0x400` whether or not it is changed, and the
/// heights are written straight in. The land within `n + 2` of its point
/// is then set up at once. On its tenth turn it goes.
pub fn ripple_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Ripple {
        turns,
        mut ring,
        mut rise,
        from,
    }) = thing.effect
    else {
        return;
    };
    if turns > RIPPLE_LASTS {
        world.things.remove(id);
        return;
    }
    if ring != 1 {
        lift_ring(world, from, ring, -rise);
    }
    if turns <= RIPPLE_RAISES {
        ring += 1;
        rise -= RIPPLE_LESS;
        lift_ring(world, from, ring, rise);
    }
    let (cx, cz) = cell(from);
    world.land.set_up_around(cx, cz, ring as i32 + 2);
    if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Ripple {
            turns: turns + 1,
            ring,
            rise,
            from,
        });
    }
}

/// Raises (or with a rise below 0, lowers) a ring of a ripple. Only a
/// point above 0 is raised.
fn lift_ring(world: &mut World, from: (u8, u8), ring: u8, rise: i16) {
    let across = ring as u8 * 2 + 4;
    let back = ring.wrapping_add(2).wrapping_mul(2);
    let reach = ring as i32 * RING_APART * 2;
    for row in 0..across {
        for column in 0..across {
            let point = (
                from.0.wrapping_sub(back).wrapping_add(column * 2),
                from.1.wrapping_sub(back).wrapping_add(row * 2),
            );
            let far = apart(from, point);
            if far >= reach {
                continue;
            }
            let (gx, gz) = cell(point);
            let now = world.land.height(gx, gz) as i16;
            if rise > 0 && now == 0 {
                continue;
            }
            let by = if (far - ring as i32 * RING_APART).abs() <= RING_WIDTH {
                rise
            } else {
                0
            };
            let next = (now.wrapping_add(by) as i32).clamp(0, HIGHEST);
            world.land.write_height(gx, gz, next as u16);
        }
    }
}
