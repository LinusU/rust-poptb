//! Land bridge (effect model 24, state 25; set up in `0x509c10`, turn at
//! `0x50ee00`): made where the shaman cast it from, it raises a way of
//! land four grid points wide from there to where she cast it at, a little
//! more each turn.

use pop_world::thing::effect;
use pop_world::{Drift, Effect, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::effects::shake_within;

/// The least height it raises a point to.
const LOWEST_RAISE: i32 = 0x5a;
/// The heights it keeps the land within.
const HIGHEST: i32 = 0x400;
/// How far round a point it changes the land is set up again, and jolted.
const REACH: i32 = 2;
/// How long the dust it throws up at each point lasts, and how fast it
/// rises (set up at `0x50bf60`).
const DUST_LIFE: i16 = 2;
const DUST_SPEED: i32 = 0x14;

/// Makes a Land bridge where the spell was cast from, aimed at where it
/// was cast at.
pub fn make(world: &mut World, tribe: Tribe, at: WorldPos, height: i16, to: WorldPos) {
    let ground = world.land.height_at(at);
    let Some(thing) = world
        .things
        .make(ThingClass::Marker(7, effect::BRIDGE), Some(tribe), at)
    else {
        return;
    };
    thing.height = height.max(ground);
    thing.effect = Some(Effect::Bridge {
        turns: 0,
        to,
        begun: false,
        along_z: false,
        step: 0,
        drift: 0,
        rise: 0,
        from: (0, 0),
        until: (0, 0),
    });
}

/// The half cell a place is in, rounded down to a grid point.
fn half_cells(at: WorldPos) -> (u8, u8) {
    (((at.x >> 8) as u8) & 0xfe, ((at.z >> 8) as u8) & 0xfe)
}

/// The way from one half cell to another, the short way round.
fn wrapped(to: u8, from: u8) -> i32 {
    let way = to as i32 - from as i32;
    if way >= 0x81 {
        way - 0x100
    } else if way <= -0x81 {
        way + 0x100
    } else {
        way
    }
}

/// A turn of a Land bridge (`0x50ee00`).
///
/// On its first it works out the way: along z if the grid points it
/// goes from and to are no further apart along x than along z, else
/// along x. Each row it steps a grid point along that way, drifts along
/// the other by the difference there over the rows, and is raised the
/// difference between the heights where it was cast from and at over the
/// rows more than the row before.
///
/// On each turn after, each row from where it was cast from to where it
/// was cast at is raised (`0x50f010`). On its 63rd it is removed.
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Bridge {
        turns,
        to,
        mut begun,
        mut along_z,
        mut step,
        mut drift,
        mut rise,
        mut from,
        mut until,
    }) = thing.effect
    else {
        return;
    };
    let (at, tribe) = (thing.pos, thing.tribe);
    let turns = turns + 1;
    if turns == 1 {
        from = half_cells(at);
        until = half_cells(to);
        let across_x = wrapped(until.0, from.0);
        let across_z = wrapped(until.1, from.1);
        let (rows, other) = if across_x.abs() <= across_z.abs() {
            along_z = true;
            (across_z, to.x.wrapping_sub(at.x) as i16 as i32)
        } else {
            along_z = false;
            (across_x, to.z.wrapping_sub(at.z) as i16 as i32)
        };
        let steps = (rows >> 1).abs();
        drift = if rows != 0 { other / steps } else { other };
        step = rows.signum() as i8 * 2;
        let land = &world.land;
        rise = (land.height_at(to) - land.height_at(at)) as i32;
        if steps != 0 {
            rise /= steps;
        }
        begun = true;
    }
    if let Some(thing) = world.things.get_mut(id) {
        thing.effect = Some(Effect::Bridge {
            turns,
            to,
            begun,
            along_z,
            step,
            drift,
            rise,
            from,
            until,
        });
    }
    if turns == 1 {
        return;
    }
    let bridge = Raising {
        tribe,
        turns,
        begun,
    };
    // Each row is four grid points across: one before the way, the way,
    // and two after.
    let (across_x, across_z): (u8, u8) = if along_z { (2, 0) } else { (0, 2) };
    let row = |world: &mut World, (x, z): (u8, u8), height: i32| {
        for (dx, dz) in [
            (0u8, 0u8),
            (across_x, across_z),
            (across_x.wrapping_mul(2), across_z.wrapping_mul(2)),
            (across_x.wrapping_neg(), across_z.wrapping_neg()),
        ] {
            bridge.raise(world, (x.wrapping_add(dx), z.wrapping_add(dz)), height);
        }
    };
    let (mut x, mut z) = from;
    let (mut world_x, mut world_z) = ((x as i32) << 8, (z as i32) << 8);
    let mut height = world
        .land
        .height_at(WorldPos::new(world_x as u16, world_z as u16)) as i32;
    loop {
        row(world, (x, z), height);
        height += rise;
        let done = if along_z {
            world_x = (world_x as i16).wrapping_add(drift as i16) as i32;
            x = ((world_x >> 8) as u8) & 0xfe;
            z = z.wrapping_add(step as u8);
            (until.1 ^ z) & 0xfe == 0
        } else {
            world_z = (world_z as i16).wrapping_add(drift as i16) as i32;
            z = ((world_z >> 8) as u8) & 0xfe;
            x = x.wrapping_add(step as u8);
            (until.0 ^ x) & 0xfe == 0
        };
        if done {
            break;
        }
    }
    row(world, (x, z), height);
    if turns == world.rules.bridge_turns - 1 {
        world.things.remove(id);
    }
}

/// What a bridge raises a grid point with.
struct Raising {
    tribe: Option<Tribe>,
    turns: i16,
    begun: bool,
}

impl Raising {
    /// Raises a grid point, given in half cells, towards a height
    /// (`0x50ecc0`): dust is thrown up there (model 3, at the ground's
    /// height, for 2 turns), and the point is brought towards the height,
    /// but no lower than `0x5a` and within the most it may change by, by
    /// the difference over the turns the bridge has left (rounded towards
    /// 0) and kept within 0 and `0x400`. (Until the bridge has had its
    /// first turn, a point below 2 is left as it is; the bridge has
    /// always had it by then.) The land round is set up again at the end
    /// of the turn, and jolted.
    fn raise(&self, world: &mut World, (x, z): (u8, u8), height: i32) {
        let (x, z) = (x & 0xfe, z & 0xfe);
        let at = WorldPos::new((x as u16) << 8, (z as u16) << 8);
        let ground = world.land.height_at(at);
        if let Some(dust) = world
            .things
            .make(ThingClass::Marker(7, effect::DEBRIS), self.tribe, at)
        {
            dust.height = ground;
            dust.effect = Some(Effect::Particle {
                yaw: 0,
                pitch: 0,
                speed: DUST_SPEED,
                life: DUST_LIFE,
                fading: false,
                drift: Drift::default(),
            });
        }
        let (gx, gz) = ((x >> 1) as i32, (z >> 1) as i32);
        let now = world.land.height(gx, gz) as i32;
        let most = world.rules.bridge_most_change;
        let mut aim = height.max(LOWEST_RAISE);
        if (aim - now).abs() > most {
            aim = if aim - now >= 1 {
                now + most
            } else {
                now - most
            };
        }
        if aim == now || !(self.begun || now >= 2) {
            return;
        }
        let left = (world.rules.bridge_turns - self.turns) as i32;
        let next = ((now + (aim - now) / left) as i16 as i32).clamp(0, HIGHEST);
        world.land.write_height(gx, gz, next as u16);
        world.land.set_up_later(gx, gz, REACH);
        shake_within(world, gx, gz, REACH);
    }
}
