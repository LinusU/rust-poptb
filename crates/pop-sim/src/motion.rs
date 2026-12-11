//! How a person gets over the land in one turn.
//!
//! This is the original's walking step, worked out from its behaviour and
//! checked turn by turn against recordings of it (`pop-oracle steps`). It
//! has to be exact, down to how each division rounds: where everyone
//! stands decides everything else that happens in a game.
//!
//! Not here yet: swimming, and buildings being in the way. See "Walking" in `docs/original-engine.md`.

use std::f64::consts::{PI, TAU};
use std::sync::LazyLock;

use pop_world::{Aim, Gait, Land, Motion, Pass, PersonKind, Thing, ThingClass, WorldPos};

const FULL_TURN: i32 = pop_world::FULL_TURN;
const HALF_TURN: i32 = FULL_TURN / 2;
const QUARTER_TURN: i32 = FULL_TURN / 4;

/// How far ahead a walker feels for the slope.
const REACH: i32 = 32;
/// The slope stops counting beyond this many units of height over the reach.
const STEEPEST: i32 = 16;
/// Nobody walking moves less than this a turn.
const SLOWEST: i32 = 3;
/// Within this of the aim on both axes, a walker that is to stop there
/// starts shortening its steps.
const BRAKING_RANGE: i32 = 0x438;
/// [`Motion::walked`] stops counting here.
const MOST_WALKED: u8 = 100;
/// [`Motion::blocked`] stops counting here.
const MOST_BLOCKED: u8 = 48;
/// Having walked this long unhindered, being blocked counts as the first
/// time again, and has the walker ask the way anew.
const LONG_WALK: u8 = 0x41;
/// The ways round something are tried this far apart, to either side of
/// the heading by turns.
const SIDESTEP: i32 = 0xaa;
/// How many ways round are tried, at walking pace and again at twice that.
const SIDESTEPS: i32 = 11;
/// How much faster a person in the air falls every turn.
const GRAVITY: i32 = 32;
/// How much a person in the air slows along each axis every turn.
const DRAG: i32 = 2;
/// How much a person sliding over the ground slows along each axis every
/// turn, in a cell all of land and in any other, the sea among them
/// (`0x14` and `0x16` of its row of movement).
const FRICTION: i32 = 28;
const SHORE_FRICTION: i32 = 72;
/// How far either side a person off its feet feels for the bottom of a
/// hollow.
const HOLLOW: i32 = 0x4c;
/// How far a person tumbling through the air spins every turn.
const SPIN: i32 = 0x93;

/// Sine of every angle as 16.16 fixed point, rounded towards zero.
static SINES: LazyLock<Vec<i32>> = LazyLock::new(|| {
    (0..FULL_TURN)
        .map(|angle| ((angle as f64 * TAU / FULL_TURN as f64).sin() * 65536.0) as i32)
        .collect()
});

/// The angle whose tangent is each 256th up to one, rounded down.
static ARCS: LazyLock<Vec<i32>> = LazyLock::new(|| {
    (0..=256)
        .map(|part| ((part as f64 / 256.0).atan() * HALF_TURN as f64 / PI).floor() as i32)
        .collect()
});

/// How much of a step at an angle goes along x, as 16.16 fixed point.
pub fn sine(angle: i32) -> i32 {
    SINES[(angle & (FULL_TURN - 1)) as usize]
}

/// How much of a step at an angle goes along z, as 16.16 fixed point.
pub fn cosine(angle: i32) -> i32 {
    sine(angle + QUARTER_TURN)
}

/// The angle of the tangent table's entry for a 256th.
pub fn arc(part: usize) -> i32 {
    ARCS[part]
}

/// The direction of an offset. Angle zero is towards +z and a quarter turn
/// is towards +x. Each eighth of the circle is looked up on its own, so the
/// result is not quite symmetric, and that is how the original has it.
pub fn bearing(dx: i32, dz: i32) -> i32 {
    if dx == 0 && dz == 0 {
        return 0;
    }
    let arc = |short: i32, long: i32| ARCS[(short * 256 / long) as usize];
    let (across, back) = (dx.abs(), -dz);
    let angle = match (dx >= 0, back < 0) {
        (true, true) if -back <= across => QUARTER_TURN - arc(-back, across),
        (true, true) => arc(across, -back),
        (true, false) if back <= across => QUARTER_TURN + arc(back, across),
        (true, false) => HALF_TURN - arc(across, back),
        (false, true) if -back <= across => 3 * QUARTER_TURN + arc(-back, across),
        (false, true) => FULL_TURN - arc(across, -back),
        (false, false) if back <= across => 3 * QUARTER_TURN - arc(back, across),
        (false, false) => HALF_TURN + arc(across, back),
    };
    angle & (FULL_TURN - 1)
}

/// Turns from one heading towards another by the shorter way, but by no
/// more than `most`. Also says whether that fell short.
pub fn turn_towards(from: i32, to: i32, most: i32) -> (i32, bool) {
    let apart = to - from;
    let size = if apart.abs() > HALF_TURN {
        FULL_TURN - apart.abs()
    } else {
        apart.abs()
    };
    let way = if apart.abs() > HALF_TURN {
        -apart.signum()
    } else {
        apart.signum()
    };
    let heading = (from + size.min(most) * way) & (FULL_TURN - 1);
    (heading, size > most)
}

/// The step a walker takes from a place at a speed and heading: longer
/// downhill and shorter uphill, by a sixteenth of the speed for every unit
/// the ground changes over the walker's reach. Flat ground counts as one
/// unit down.
pub fn stride(land: &Land, from: WorldPos, speed: i32, heading: i32) -> (i32, i32) {
    let ahead = from.offset(
        (sine(heading) * REACH) >> 16,
        (cosine(heading) * REACH) >> 16,
    );
    let drop = land.height_at(from) as i32 - land.height_at(ahead) as i32;
    let change = (drop.abs().clamp(1, STEEPEST) * 16 * speed) >> 8;
    let speed = (speed + if drop < 0 { -change } else { change }).max(SLOWEST);
    (
        (sine(heading) * speed) >> 16,
        (cosine(heading) * speed) >> 16,
    )
}

/// Whether a person cannot step to a place: it is too steep there, or sea
/// by its cell as last set up (`0x44f980`), or shore that the wild keep
/// off.
pub fn in_the_way(kind: PersonKind, land: &Land, at: WorldPos, pass: Pass) -> bool {
    let (cx, cz) = ((at.x >> 9) as i32, (at.z >> 9) as i32);
    let shy_of_shore =
        kind == PersonKind::Wild && land.is_shore(cx, cz) && !land.is_shallows(cx, cz);
    shy_of_shore || land.is_too_steep(at, pass) || !land.is_set_up_ground(at)
}

/// The way out of a building for one who is among its cells and may not
/// be: its front and its yard.
#[derive(Debug, Clone, Copy)]
pub struct WayOut {
    pub front: WorldPos,
    pub yard: WorldPos,
}

impl WayOut {
    /// Where to get out at (`0x40a460`): the point of the line from the
    /// front to the yard, or the other way, that is nearest, in steps of
    /// 64 from whichever end is nearer, moved 32 on towards the yard.
    fn nearest(&self, to: WorldPos) -> WorldPos {
        let apart = |place: WorldPos| {
            let (dx, dz) = to.delta_to(place);
            dx * dx + dz * dz
        };
        let along = |from: WorldPos, angle: i32, far: i32| {
            from.offset((sine(angle) * far) >> 16, (cosine(angle) * far) >> 16)
        };
        let (from_yard, from_front) = (apart(self.yard), apart(self.front));
        let (near, far, mut best) = if from_front <= from_yard {
            (self.front, self.yard, from_front)
        } else {
            (self.yard, self.front, from_yard)
        };
        let (dx, dz) = near.delta_to(far);
        let angle = bearing(dx, dz) & (FULL_TURN - 1);
        let mut at = near;
        let mut last;
        loop {
            last = at;
            at = along(at, angle, 0x40);
            let now = apart(at);
            if now >= best {
                break;
            }
            best = now;
        }
        let (dx, dz) = self.front.delta_to(self.yard);
        along(last, bearing(dx, dz) & (FULL_TURN - 1), 0x20)
    }
}

/// Looks for a way round what is in the way: a step at the same speed to
/// one side or the other of the heading, ever wider, then the same at twice
/// the speed. The first that can be taken is, and the heading it has is
/// kept for a number of turns that grows with how often this has happened.
fn step_aside(
    kind: PersonKind,
    from: WorldPos,
    motion: &mut Motion,
    land: &Land,
    pass: Pass,
) -> Option<WorldPos> {
    motion.going_round = true;
    if motion.walked >= LONG_WALK {
        motion.blocked = 0;
        motion.asks_again = true;
    } else if motion.blocked < MOST_BLOCKED {
        motion.blocked += 1;
    }
    // One who stands among a building's cells stays where it is, and
    // will make its way out of them.
    let (cx, cz) = from.cell();
    if land.built(cx as i32, cz as i32).is_some() {
        motion.among = true;
        motion.detour = 0;
        return Some(from);
    }
    for pace in 1..=2 {
        let mut side = if motion.blocked & 1 == 0 { -1 } else { 1 };
        for attempt in 0..SIDESTEPS {
            let width = attempt / 2 + 1;
            let heading = (motion.heading + SIDESTEP * width * side) & (FULL_TURN - 1);
            let (along_x, along_z) = stride(land, from, motion.speed * pace, heading);
            let to = from.offset(along_x, along_z);
            if !in_the_way(kind, land, to, pass) {
                if motion.detour <= 0 {
                    motion.detour = ((motion.blocked as i32 + 1) * width) >> 1;
                }
                motion.heading = heading;
                return Some(to);
            }
            side = -side;
        }
    }
    None
}

/// Moves a person that is above the ground, which it is when it has been
/// thrown or the ground has sunk away under it. It goes on at the velocity
/// it last had, slowing along the ground and falling ever faster, and that
/// velocity may be left from a walk long over: someone who stood still
/// when the ground sank is carried off the way it last walked.
fn fall(thing: &mut Thing, motion: &mut Motion, gait: Gait, land: &Land, pass: Pass) {
    motion.airborne = true;
    motion.velocity = clamped(
        [
            slowed(motion.velocity[0], DRAG),
            motion.velocity[1] - GRAVITY,
            slowed(motion.velocity[2], DRAG),
        ],
        gait,
    );
    thing.pos = thing.pos.offset(motion.velocity[0], motion.velocity[2]);
    bounce(thing, motion, land, pass);
    let height = thing.height as i32 + motion.velocity[1];
    let ground = land.height_at(thing.pos) as i32;
    if height <= ground {
        motion.re_aim = true;
        motion.airborne = false;
    }
    thing.height = kept_up(motion, height, ground);
}

/// Where a step leaves a height: on the ground at least, unless it may
/// sink below it (`0x4e6d9f`, `0x4e7b07`, `0x4e9611`).
fn kept_up(motion: &Motion, height: i32, ground: i32) -> i16 {
    let height = if motion.sinks {
        height
    } else {
        height.max(ground)
    };
    height as i16
}

/// Bounces something in the air off the building or stone head it has
/// come into (`0x4e9be0`), if its cell bars the way: see
/// [`back_out_of`].
fn bounce(thing: &mut Thing, motion: &mut Motion, land: &Land, pass: Pass) {
    let (cx, cz) = thing.pos.cell();
    if land.bounces_off(cx as i32, cz as i32, pass) {
        back_out_of(land, &mut thing.pos, &mut motion.velocity, true);
    }
}

/// Takes something that has come into the cells of a building or stone
/// head back out of them (`0x4e9be0`): 8 at a time along both axes,
/// against its velocity, until it is out of the cells of any, even one
/// it may go into. If it `turns`, its velocity along x turns back if
/// that last step crossed into another cell along x, else along z.
pub(crate) fn back_out_of(land: &Land, at: &mut WorldPos, velocity: &mut [i32; 3], turns: bool) {
    let bars = |at: WorldPos| {
        let (cx, cz) = at.cell();
        land.bounces_off(cx as i32, cz as i32, Pass::NONE)
    };
    if !bars(*at) {
        return;
    }
    let back = |along: i32| if along <= 0 { 8 } else { -8 };
    let (back_x, back_z) = (back(velocity[0]), back(velocity[2]));
    let mut to = *at;
    let mut last;
    loop {
        last = to;
        to = to.offset(back_x, back_z);
        if !bars(to) {
            break;
        }
    }
    if turns {
        if last.cell().0 != to.cell().0 {
            velocity[0] = -velocity[0];
        } else {
            velocity[2] = -velocity[2];
        }
    }
    *at = to;
}

/// How much what slides over the ground at a place slows.
pub(crate) fn friction(land: &Land, at: WorldPos) -> i32 {
    let (cx, cz) = at.cell();
    if land.is_all_land(cx as i32, cz as i32) {
        FRICTION
    } else {
        SHORE_FRICTION
    }
}

/// Slows a velocity along one axis by so much, down to nothing.
pub(crate) fn slowed(along: i32, by: i32) -> i32 {
    if along.abs() >= by {
        along - by * along.signum()
    } else {
        0
    }
}

/// Keeps a velocity within what a person can go at.
fn clamped(velocity: [i32; 3], gait: Gait) -> [i32; 3] {
    [
        velocity[0].clamp(-gait.longest_step, gait.longest_step),
        velocity[1].clamp(-gait.fastest_fall, gait.fastest_fall),
        velocity[2].clamp(-gait.longest_step, gait.longest_step),
    ]
}

/// Which way the ground pushes something lying on it (`0x4ebc20`): the
/// way it falls, but not along an axis where it is at the bottom of a
/// hollow, the ground rising a little way to either side.
pub(crate) fn downhill(land: &Land, at: WorldPos) -> (i32, i32) {
    let (mut x, mut z) = land.slope_at(at);
    if land.slope_at(at.offset(HOLLOW, 0)).0 <= -1 && land.slope_at(at.offset(-HOLLOW, 0)).0 >= 1 {
        x = 0;
    }
    if land.slope_at(at.offset(0, HOLLOW)).1 <= -1 && land.slope_at(at.offset(0, -HOLLOW)).1 >= 1 {
        z = 0;
    }
    (x, z)
}

/// Moves a person that has lost its footing: on the ground it slides
/// downhill and slows, facing the way it slides; in the air it falls,
/// spinning. Back on the ground it gets up when it slides no faster than
/// `pace`, its kind's walking pace (the first field of its row of
/// movement, which the original fills from the balance file). Says
/// whether it did.
fn tumble(
    thing: &mut Thing,
    motion: &mut Motion,
    gait: Gait,
    pace: i32,
    land: &Land,
    pass: Pass,
    moved: &mut Moved,
) -> bool {
    let ground = land.height_at(thing.pos);
    let from = thing.pos;
    let mut height = thing.height as i32;
    if thing.height <= ground {
        if motion.airborne {
            motion.airborne = false;
            moved.landed = Some(Landing {
                at: thing.pos,
                height: thing.height,
                falling: -motion.velocity[1],
            });
            thing.motion = Some(*motion);
            crate::fights::pose(thing);
            *motion = thing.motion.unwrap();
        }
        let (down_x, down_z) = downhill(land, thing.pos);
        motion.velocity[0] += down_x;
        motion.velocity[2] += down_z;
        // Where it may stand; harder off land all over, at sea too.
        if !land.is_too_steep(thing.pos, Pass::ANY) {
            let friction = friction(land, thing.pos);
            motion.velocity[0] = slowed(motion.velocity[0], friction);
            motion.velocity[2] = slowed(motion.velocity[2], friction);
        }
        motion.velocity = clamped(motion.velocity, gait);
        thing.pos = thing.pos.offset(motion.velocity[0], motion.velocity[2]);
        height += motion.velocity[1];
        let (dx, dz) = from.delta_to(thing.pos);
        motion.heading = bearing(dx, dz) & (FULL_TURN - 1);
        thing.angle = if motion.faces_backwards {
            (motion.heading + HALF_TURN) & (FULL_TURN - 1)
        } else {
            motion.heading
        };
    } else {
        motion.airborne = true;
        motion.velocity[1] -= GRAVITY;
        motion.velocity[0] = slowed(motion.velocity[0], DRAG);
        motion.velocity[2] = slowed(motion.velocity[2], DRAG);
        motion.velocity = clamped(motion.velocity, gait);
        thing.pos = thing.pos.offset(motion.velocity[0], motion.velocity[2]);
        height += motion.velocity[1];
        motion.heading = (motion.heading + SPIN) & (FULL_TURN - 1);
        thing.angle = motion.heading;
    }
    bounce(thing, motion, land, pass);
    thing.height = kept_up(motion, height, land.height_at(thing.pos) as i32);

    // Finding its feet (`0x4e9160`): on the ground where it may stand,
    // and slow; or, knocked off them in a fight, near water, even in the
    // air (`0x44ebe0`).
    let [along_x, _, along_z] = motion.velocity;
    let slow = along_x * along_x + along_z * along_z <= pace * pace + pace / 4;
    let stands = !motion.airborne && !land.is_too_steep(thing.pos, Pass::ANY) && slow;
    if !stands && !(motion.fight_knock && near_water(land, thing.pos)) {
        return false;
    }
    motion.lost_footing = false;
    motion.fight_knock = false;
    if motion.knocked {
        motion.knocked = false;
        thing.motion = Some(*motion);
        crate::fights::pose(thing);
        return false;
    }
    true
}

/// Whether any of the cell about a place and the eight round it is not
/// land all over (`0x44ebe0` with 1).
fn near_water(land: &Land, at: WorldPos) -> bool {
    let (cx, cz) = at.cell();
    (-1..=1).any(|dz| {
        (-1..=1).any(|dx| {
            !land.is_all_land(
                (cx as i32 + dx).rem_euclid(128),
                (cz as i32 + dz).rem_euclid(128),
            )
        })
    })
}

/// Where a person came down from the air, and how fast it fell, if it
/// came down off its feet.
#[derive(Debug, Clone, Copy)]
pub struct Landing {
    pub at: WorldPos,
    pub height: i16,
    pub falling: i32,
}

/// What came of a person's moving in a turn: whether one that had lost
/// its footing found it again, as it does after a fall, and where it came
/// down from the air.
#[derive(Debug, Clone, Copy, Default)]
pub struct Moved {
    pub found_feet: bool,
    pub landed: Option<Landing>,
    /// It left the ground this turn, rising as fast as this as the turn
    /// began.
    pub took_off: Option<i32>,
}

/// Moves a person through one turn: turns it towards its aim and steps it
/// forward over the land. [`Thing::age`] is to have been counted up for
/// the turn already. `pace` is its kind's walking pace.
pub fn advance(
    thing: &mut Thing,
    land: &Land,
    pace: i32,
    pass: Pass,
    way_out: Option<WayOut>,
) -> Moved {
    let before = thing
        .motion
        .map(|motion| (motion.airborne, motion.velocity[1]));
    let mut moved = advance_on(thing, land, pace, pass, way_out);
    if let Some((false, rising)) = before
        && thing.motion.is_some_and(|motion| motion.airborne)
    {
        moved.took_off = Some(rising);
    }
    moved
}

fn advance_on(
    thing: &mut Thing,
    land: &Land,
    pace: i32,
    pass: Pass,
    way_out: Option<WayOut>,
) -> Moved {
    let mut moved = Moved::default();
    let ThingClass::Person(kind) = thing.class else {
        return moved;
    };
    let Some(mut motion) = thing.motion else {
        return moved;
    };
    if motion.held {
        return moved;
    }
    let gait = Gait::of(kind);

    // Thrown, it flies before anything else moves it.
    if motion.thrown {
        motion.velocity = clamped(motion.velocity, gait);
        thing.pos = thing.pos.offset(motion.velocity[0], motion.velocity[2]);
        let height = thing.height as i32 + motion.velocity[1];
        motion.velocity[1] -= GRAVITY;
        // Out of a building or stone head it comes into, the way it came,
        // going on as it was (`0x4e9be0` with 0); all but the angel of
        // death, whose row of movement has flag 4 at `0x06`.
        let (cx, cz) = thing.pos.cell();
        if kind != PersonKind::AngelOfDeath && land.bounces_off(cx as i32, cz as i32, pass) {
            back_out_of(land, &mut thing.pos, &mut motion.velocity, false);
        }
        thing.height = kept_up(&motion, height, land.height_at(thing.pos) as i32);
    }
    if motion.lost_footing {
        moved.found_feet = tumble(thing, &mut motion, gait, pace, land, pass, &mut moved);
        thing.motion = Some(motion);
        return moved;
    }

    if thing.age & 3 == 0 {
        motion.re_aim = true;
    }
    let mut still_turning = false;
    if motion.re_aim && !motion.going_round {
        let wanted = match motion.aim {
            Aim::Facing(angle) => angle,
            Aim::Point(point) if point != thing.pos => {
                let (dx, dz) = thing.pos.delta_to(point);
                bearing(dx, dz)
            }
            Aim::Point(_) => motion.heading,
        };
        let fidgeting = thing.person.map_or(0, |person| person.fidgeting) as i32;
        if fidgeting != 0 {
            // Fidgeting, it turns by as much each turn as has it face
            // its way when the fidget is over. (The heading is not kept
            // within a full turn here, and the difference is taken in 16
            // bits.)
            let apart = (wanted - motion.heading) as i16 as i32;
            let (size, way) = if apart.abs() > HALF_TURN {
                (FULL_TURN - apart.abs(), -apart.signum())
            } else {
                (apart.abs(), apart.signum())
            };
            motion.heading = (motion.heading + size / fidgeting * way) & 0xffff;
        } else if motion.turns_at_once {
            motion.heading = wanted;
        } else {
            (motion.heading, still_turning) = turn_towards(motion.heading, wanted, gait.turn);
        }
        motion.re_aim = still_turning;
    }
    if !motion.facing_held {
        thing.angle = if motion.faces_backwards {
            (motion.heading + HALF_TURN) & (FULL_TURN - 1)
        } else {
            motion.heading
        };
    }

    if thing.height > land.height_at(thing.pos) {
        fall(thing, &mut motion, gait, land, pass);
        thing.motion = Some(motion);
        return moved;
    }
    // Come down from the air on its feet, it raises dust, but takes no
    // hurt.
    if motion.airborne {
        moved.landed = Some(Landing {
            at: thing.pos,
            height: thing.height,
            falling: 0,
        });
    }
    motion.airborne = false;

    let mut speed = motion.speed;
    if motion.slows_to_stop
        && let Aim::Point(point) = motion.aim
    {
        let (dx, dz) = thing.pos.delta_to(point);
        if dx.abs() < BRAKING_RANGE && dz.abs() < BRAKING_RANGE {
            let apart = (dx * dx + dz * dz) as u32;
            if apart < (speed * speed) as u32 {
                speed = apart.isqrt() as i32;
            }
        }
    }
    if speed != 0 {
        if !motion.going_round {
            motion.walked = (motion.walked + 1).min(MOST_WALKED);
        } else {
            // Getting out from among a building's cells, it heads for
            // the line between the front and the yard, and once there,
            // for the yard. It is out when its cell is not the building's
            // or is one it may be in.
            let still_round = match (motion.among, way_out) {
                (true, Some(out)) => {
                    if motion.detour <= 1 {
                        let mut to = out.yard;
                        if motion.detour == 0 {
                            to = out.nearest(thing.pos);
                            let (dx, dz) = thing.pos.delta_to(to);
                            if dx.abs() < 0x70 && dz.abs() < 0x70 {
                                motion.detour += 1;
                                to = out.yard;
                            }
                        }
                        let (dx, dz) = thing.pos.delta_to(to);
                        motion.heading = bearing(dx, dz) & (FULL_TURN - 1);
                    }
                    true
                }
                (true, None) => false,
                (false, _) => {
                    motion.detour -= 1;
                    motion.detour >= 1
                }
            };
            if !still_round {
                motion.detour = 0;
                motion.walked = 0;
                motion.going_round = false;
                motion.among = false;
                motion.re_aim = true;
            } else if thing.age & 0x1f == 0 && matches!(motion.aim, Aim::Point(_)) {
                // Every so often on its way round it asks the way anew.
                motion.asks_again = true;
            }
        }
        let (along_x, along_z) = stride(land, thing.pos, speed, motion.heading);
        motion.velocity = [
            along_x.clamp(-gait.longest_step, gait.longest_step),
            motion.velocity[1].clamp(0, gait.fastest_fall),
            along_z.clamp(-gait.longest_step, gait.longest_step),
        ];
        let to = thing.pos.offset(motion.velocity[0], motion.velocity[2]);
        // Out from among a building's cells, it is held back by them again.
        let pass = Pass {
            among: pass.among && motion.among,
            ..pass
        };
        if !in_the_way(kind, land, to, pass) {
            thing.pos = to;
        } else if still_turning {
            // Stays where it is until it has turned.
        } else if let Some(to) = step_aside(kind, thing.pos, &mut motion, land, pass) {
            thing.pos = to;
        } else if land.is_too_steep(thing.pos, pass) {
            motion.lost_footing = true;
        }
    }
    if !motion.sinks {
        thing.height = land.height_at(thing.pos);
    }

    thing.motion = Some(motion);
    moved
}
