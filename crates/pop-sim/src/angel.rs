//! Angel of death (effect model 19, state 20; set up at `0x5121c0`, turn
//! at `0x512240`): a beacon comes down where it is cast, and once that
//! has gone the angel (a person of model 8) is made there. The angel
//! (state 28, turn at `0x4db980`) rises, flies off to show itself to the
//! player at this machine, and then hunts the other tribes' people.
//!
//! Only its rising and its flight to show itself are ported; see "Angel
//! of death" in `docs/original-engine.md` for what is not.

use pop_world::person::Wings;
use pop_world::thing::{ANGEL_FIGURE, effect};
use pop_world::{
    Aim, Drift, Effect, Figure, Person, PersonKind, Thing, ThingClass, ThingId, Tribe, World,
    WorldPos,
};

use crate::motion::{bearing, cosine, sine};

/// How high the angel rises on its first turn, and how far about it the
/// two pieces of debris it throws up then may land, how far below the
/// ground they start, and how long they last.
const RISES: i16 = 100;
const DEBRIS_REACH: u32 = 0x280;
const DEBRIS_BELOW: i16 = 0x28;
const DEBRIS_LIFE: i16 = 0x12;
/// How fast debris rises (set up at `0x50bf60`).
const DEBRIS_SPEED: i32 = 0x14;

/// The models that show the angel: flying, and swooping.
const FLYING: i16 = 0x45;
const SWOOPING: i16 = 0x3e;
/// How many turns the swooping model takes to come and go.
const SWOOP_TURNS: i8 = 5;

/// The flight to show itself: how far from where the player looks from
/// (and to the side) it makes for, how many turns it may take, and how
/// near it has to come; how fast it flies there and how high, and how
/// fast it climbs.
const SHOW_FAR: i32 = 0x1a00;
const SHOW_TURNS: i8 = 0x78;
const SHOW_REACH: u32 = 0x3000;
const SHOW_NEAR: i32 = 0x237;
const SHOW_SPEED: i32 = 0x38;
const SHOW_SPEED_TO: i16 = 0xa0;
const SHOW_HEIGHT: i16 = 0xb00;
const SHOW_CLIMB: i16 = 0x1c;
/// Hovering there: for how many turns, when it breathes fire, and how
/// near the height it makes for it has to be to fly on.
const HOVER_TURNS: i16 = 0x20;
const HOVER_CLIMB: i16 = 0x18;
const BREATHES_FROM: i16 = 10;
const BREATHES_TO: i16 = 0x12;
const BREATHES_FOR: i16 = 4;
const HOVER_NEAR: i32 = 0x20;
/// Flying off: for how many turns, how fast and how high.
const OFF_TURNS: i8 = 0x20;
const OFF_SPEED: i32 = 0x20;
const OFF_HEIGHT: i16 = 0x300;
const OFF_CLIMB: i16 = 0x24;

/// How fast it flies when hovering about (`0x30` with a vehicle of flag
/// 1 in the cell, which is not ported).
const HOVER_SPEED: i16 = 8;
/// How much it flies faster or slower each turn, in 32nds, and the least
/// it speeds up from.
const SLOWS: i32 = 30;
const SPEEDS: i32 = 38;
const LEAST_SPEED: i32 = 4;
/// How fast it turns, and when swooping.
const TURNS: i32 = 0x38;
const SWOOP_TURNS_BY: i32 = 0x70;
/// The most it moves each turn along the ground and up or down (row 19
/// of the table at `0x5a7b98`).
const MOST_ALONG: i32 = 192;
const MOST_UP: i32 = 256;
/// How far it keeps above the ground, or what stands on it, and how fast
/// it climbs to keep there.
const CLEARS: i16 = 100;
const CLEARS_BY: i16 = 0x40;

/// How far the figure tilts forward at most, and how fast; how far it
/// rolls at most, and how fast.
const MOST_TILT: i32 = 0x1c7;
const TILTS: i16 = 0x2d;
const HOVER_TILT: i16 = 0x700;
const HOVER_TILTS: i16 = 0x22;
const MOST_ROLL: i32 = 0x155;
const ROLLS: i16 = 0x38;
const TURNING_ROLL: i32 = 0xaa;

/// The steps of the flight to show itself (stage 9).
mod step {
    pub const OUT: u8 = 0;
    pub const HOVER: u8 = 1;
    pub const OFF: u8 = 2;
    pub const DONE: u8 = 3;
}

/// How it flies (`0x67`).
mod mode {
    pub const ON: u8 = 0;
    pub const HOVER: u8 = 1;
    pub const TO_WAYPOINT: u8 = 2;
    pub const SWOOP: u8 = 3;
    pub const TURNING: u8 = 4;
    pub const STAYS: u8 = 5;
    pub const HEADING: u8 = 6;
    pub const STILL: u8 = 7;
    pub const SPINNING: u8 = 8;
}

/// Makes an Angel of death where it comes down, in the middle of the
/// cell, on the ground there. (The original also plays a sound.)
pub fn make(world: &mut World, tribe: Tribe, at: WorldPos, height: i16) {
    let ground = world.land.height_at(at);
    let Some(thing) = world
        .things
        .make(ThingClass::Marker(7, effect::ANGEL), Some(tribe), at)
    else {
        return;
    };
    thing.height = height.max(ground);
    thing.effect = Some(Effect::Angel {
        turns: 0,
        beacon: None,
    });
}

/// A turn of Angel of death (`0x512240`). On its first it sends down a
/// beacon (see [`crate::teleport::beacon`]) where it is. Once the beacon
/// has gone it makes the angel there and goes.
pub fn effect_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(Effect::Angel { turns, beacon }) = thing.effect else {
        return;
    };
    thing.effect = Some(Effect::Angel {
        turns: turns + 1,
        beacon,
    });
    let (at, tribe) = (thing.pos, thing.tribe);
    let Some(tribe) = tribe else {
        return;
    };
    if turns == 0 {
        let beacon = crate::teleport::beacon(world, tribe, at);
        if beacon.is_some()
            && let Some(thing) = world.things.get_mut(id)
        {
            thing.effect = Some(Effect::Angel {
                turns: turns + 1,
                beacon,
            });
        }
        return;
    }
    if beacon.is_some_and(|beacon| world.things.get(beacon).is_some()) {
        return;
    }
    crate::people::make(world, PersonKind::AngelOfDeath, tribe, at, 0);
    world.things.remove(id);
}

/// What making the angel does besides what making anyone does
/// (`0x4d23d0`, model 8): it is held (flag `0x4000` of `0x0c`), and
/// faces, heads and aims a way drawn `& 0x7ff`. It is not counted in
/// its tribe until the end of the turn.
pub(crate) fn set_up(world: &mut World, thing: &mut Thing) {
    let way = (world.random.next() & 0x7ff) as i32;
    let Some(motion) = thing.motion.as_mut() else {
        return;
    };
    motion.held = true;
    if let Aim::Facing(_) = motion.aim {
        motion.aim = Aim::Facing(way);
    }
    motion.heading = way;
    thing.angle = if motion.faces_backwards {
        (way + 0x400) & 0x7ff
    } else {
        way
    };
}

/// Going into state 28 (`0x4d2e3b`): it begins at stage 0, has killed
/// nobody yet, and has `AOD_DURATION` turns left. What it was to rest at
/// is where it keeps the speed and height it makes for.
pub(crate) fn begin(rules: &pop_world::Rules, thing: &mut Thing) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    let wings = person.wings.get_or_insert_with(|| Wings {
        speed_to: person.rest.x as i16,
        height_to: person.rest.z as i16,
        ..Wings::default()
    });
    wings.kills = 0;
    wings.lasts = rules.angel_lasts;
    person.rest = WorldPos::default();
}

/// The angel's turn (`0x4db980`).
///
/// It keeps the figure that shows it (type 6, model 8) with it, making
/// one should it be gone. Then:
///
/// * At stages 0, 10 and 13 it stops, and goes on to the next stage.
/// * With its life down to 2 or less it is spent; its turns left count
///   down.
/// * Struck, it leaves its stage for stage 16; thrown, for stage 2.
/// * Its stage does what it does (only stages 1 and 9 are ported).
/// * With turns left and fewer than `AOD_KILL_COUNT` killed, and not
///   spent, it flies; otherwise it goes to stage 7, or 8 when spent (not
///   ported further).
/// * It flies (see [`fly`]), and breathes fire while it has breath left
///   (see [`breathe`]).
pub(crate) fn turn(world: &mut World, thing: &mut Thing) {
    let Some(figure) = keep_figure(world, thing) else {
        return;
    };
    let (Some(mut person), Some(mut motion)) = (thing.person, thing.motion) else {
        return;
    };
    let Some(mut wings) = person.wings else {
        return;
    };
    if matches!(person.stage, 0 | 10 | 13) {
        motion.finds_way = false;
        motion.speed = 0;
        wings.hover = 0;
        person.stage += 1;
    }
    motion.shaken = false;
    if person.until_water != 0 {
        person.life = 16000;
    } else if person.life <= 2 {
        wings.spent = true;
    }
    if motion.route != 0 {
        person.life = 16000;
    } else if wings.lasts != 0 {
        wings.lasts -= 1;
    }
    let breathes = wings.breath != 0;
    if breathes {
        wings.breath -= 1;
    }
    if wings.struck {
        wings.struck = false;
        let busy = matches!(person.stage, 1 | 7 | 8 | 11 | 12 | 14 | 16)
            || (person.stage == 6 && wings.step != 0);
        if !busy {
            person.stage = 16;
            person.entered = true;
        }
    }
    if motion.thrown {
        if !matches!(person.stage, 1 | 6 | 7 | 8 | 11 | 12 | 14 | 16) {
            person.stage = 2;
            person.entered = true;
        }
    } else if person.until_tree != 0 && thing.age & 7 == 0 {
        person.until_tree -= 1;
    }
    if person.entered || person.fresh {
        motion.faces_backwards = false;
    }
    thing.person = Some(Person {
        wings: Some(wings),
        ..person
    });
    thing.motion = Some(motion);
    let flies_on = match person.stage {
        1 => {
            rise(world, thing, figure);
            true
        }
        9 => {
            show_itself(world, thing, figure);
            true
        }
        // Dying and spent: not ported.
        7 | 8 => false,
        _ => true,
    };
    if let Some(person) = thing.person.as_mut()
        && let Some(wings) = person.wings
        && flies_on
        && person.until_water == 0
    {
        if wings.lasts == 0 || wings.kills >= world.rules.angel_kills {
            person.stage = 7;
            person.entered = true;
        } else if wings.spent {
            person.stage = 8;
            person.entered = true;
        }
    }
    fly(world, thing, figure);
    if breathes {
        breathe(world, thing, figure);
    }
}

/// How far below its mouth and ahead of it the fire it breathes starts,
/// how much faster than it the fire flies, how far up the figure tilts
/// it, and how long it lasts.
const FIRE_BELOW: i16 = 0x2e;
const FIRE_AHEAD: i32 = 0x80;
const FIRE_SPEED: i32 = 0x28;
const FIRE_TILT: i32 = 0x293;
const FIRE_LIFE: i16 = 0xc;

/// Breathes fire (`0x4dd4ae`): a piece of debris `0x2e` below its mouth
/// (see [`mouth`]) and `0x80` ahead of it the way the figure faces,
/// flying `0x28` faster than the angel, the way it faces, tilted up as
/// the figure is and `0x293` more. It lasts `0xc` turns and is then gone
/// without fading.
fn breathe(world: &mut World, thing: &Thing, figure: ThingId) {
    let Some(shown) = world.things.get(figure) else {
        return;
    };
    let Some(look) = shown.figure else {
        return;
    };
    let speed = thing.motion.map_or(0, |motion| motion.speed);
    let (at, height) = mouth(&world.rules, shown, &look);
    let at = along(at, shown.angle, FIRE_AHEAD);
    let (things, land) = (&mut world.things, &world.land);
    let Some(fire) = crate::effects::make(
        things,
        land,
        effect::DEBRIS,
        thing.tribe,
        at,
        height - FIRE_BELOW,
    ) else {
        return;
    };
    fire.effect = Some(Effect::Particle {
        yaw: thing.angle,
        pitch: (look.tilt + FIRE_TILT) & 0x7ff,
        speed: speed + FIRE_SPEED,
        life: FIRE_LIFE,
        fading: false,
        drift: Drift {
            vanishes: true,
            ..Drift::default()
        },
    });
}

/// A matrix of 14-bit fixed point, row by row.
type Matrix = [i32; 9];
const ONE: i32 = 0x4000;

/// The product of two matrices (`0x47f7b0`).
fn product(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|at| {
        let (row, column) = (at / 3, at % 3);
        (a[row * 3] * b[column] + a[row * 3 + 1] * b[3 + column] + a[row * 3 + 2] * b[6 + column])
            >> 14
    })
}

/// A matrix times a vector, unscaled (`0x47f750`).
fn times(m: &Matrix, [x, y, z]: [i32; 3]) -> [i32; 3] {
    [
        m[1] * y + m[2] * z + m[0] * x,
        m[5] * z + m[3] * x + m[4] * y,
        m[7] * y + m[8] * z + m[6] * x,
    ]
}

/// The integer square root (`0x586000`): from a guess by the highest
/// bit, a step of Newton's at a time.
fn root(n: i32) -> i32 {
    if n == 0 {
        return 0;
    }
    const GUESSES: [i32; 32] = [
        1, 2, 2, 4, 5, 8, 11, 16, 22, 32, 45, 64, 90, 128, 181, 256, 362, 512, 724, 1024, 1448,
        2048, 2896, 4096, 5792, 8192, 11585, 16384, 23170, 32768, 46340, 65535,
    ];
    let mut guess = GUESSES[31 - (n as u32).leading_zeros() as usize];
    while n / guess < guess {
        guess = (guess + n / guess) >> 1;
    }
    guess
}

/// A row of a matrix brought back to length one.
fn unit(row: [i32; 3]) -> [i32; 3] {
    let length = root(row.iter().map(|axis| axis * axis).sum());
    row.map(|axis| (axis << 14) / length)
}

/// Turns a matrix about its second row by an angle (`0x47fab0` with 2):
/// its first and third rows are turned, and all three made square and of
/// length one again, the third first.
fn turned_about_up(m: &Matrix, angle: i32) -> Matrix {
    let (s, c) = (sine(angle) >> 2, cosine(angle) >> 2);
    let [x, y, z] = [m[3], m[4], m[5]];
    let square = |a: i32| {
        let a = (a * a) >> 14;
        (((ONE - a) * c) >> 14) + a
    };
    let t = ONE - c;
    let xy = (((y * x) >> 14) * t) >> 14;
    let xz = (((x * z) >> 14) * t) >> 14;
    let yz = (((y * z) >> 14) * t) >> 14;
    let (sx, sy, sz) = ((x * s) >> 14, (y * s) >> 14, (s * z) >> 14);
    let turn: Matrix = [
        square(x),
        xy - sz,
        xz + sy,
        sz + xy,
        square(y),
        yz - sx,
        xz - sy,
        yz + sx,
        square(z),
    ];
    let mut out = *m;
    for row in [0, 2] {
        let turned = times(&turn, [out[row * 3], out[row * 3 + 1], out[row * 3 + 2]]);
        out[row * 3..row * 3 + 3].copy_from_slice(&turned.map(|axis| axis >> 14));
    }
    let third = unit([out[6], out[7], out[8]]);
    let [a0, a1, a2] = [out[0], out[1], out[2]];
    let [c0, c1, c2] = third;
    let second = unit([
        (a2 * c1 - a1 * c2) >> 14,
        (a0 * c2 - a2 * c0) >> 14,
        (a1 * c0 - a0 * c1) >> 14,
    ]);
    let [b0, b1, b2] = second;
    let first = unit([
        (c2 * b1 - c1 * b2) >> 14,
        (c0 * b2 - c2 * b0) >> 14,
        (c1 * b0 - c0 * b1) >> 14,
    ]);
    [
        first[0], first[1], first[2], second[0], second[1], second[2], c0, c1, c2,
    ]
}

/// Where the angel's mouth is (`0x470780` with point 6): the point (see
/// [`pop_world::Rules::angel_mouths`]) tilted by the figure's tilt
/// (about x, `0x47f930`), rolled by its roll (about z, `0x47fa30`) and
/// turned about up by the way it faces, backwards (`0x47fab0`). Along
/// the ground it counts twice.
fn mouth(rules: &pop_world::Rules, shown: &Thing, look: &Figure) -> (WorldPos, i16) {
    let point = rules.angel_mouths[(look.model == SWOOPING) as usize];
    let (s, c) = (sine(look.tilt) >> 2, cosine(look.tilt) >> 2);
    let tilted = product(
        &[ONE, 0, 0, 0, c, -s, 0, s, c],
        &[ONE, 0, 0, 0, ONE, 0, 0, 0, ONE],
    );
    let (s, c) = (sine(look.roll) >> 2, cosine(look.roll) >> 2);
    let rolled = product(&[c, -s, 0, s, c, 0, 0, 0, ONE], &tilted);
    let m = turned_about_up(&rolled, -shown.angle);
    let [x, y, z] = point;
    let along = |row: usize| ((z * m[row + 2] + y * m[row + 1] + x * m[row]) >> 14) as i16 as i32;
    let at = shown.pos.offset(along(0) * 2, along(6) * 2);
    (at, shown.height.wrapping_add(along(3) as i16))
}

/// Finds the figure that shows the angel (`0x89`), or makes one where it
/// is, flying (`0x4de440`).
fn keep_figure(world: &mut World, thing: &mut Thing) -> Option<ThingId> {
    let person = thing.person.as_mut()?;
    if let Some(figure) = person.work
        && world.things.get(figure).is_some()
    {
        return Some(figure);
    }
    person.work = None;
    let figure = world
        .things
        .make(ThingClass::Marker(6, ANGEL_FIGURE), thing.tribe, thing.pos)?;
    figure.height = thing.height;
    figure.figure = Some(Figure {
        model: FLYING,
        wanted: FLYING,
        ..Figure::default()
    });
    let figure = figure.id;
    thing.person.as_mut()?.work = Some(figure);
    Some(figure)
}

/// Stage 1, its first turn as the angel (`0x4db980`, case 0): it rises
/// `100` above the ground (or where it is, if higher), throws up two
/// pieces of debris about it, and goes on to stage 9.
///
/// Each piece takes two draws, the way `& 0x7ff` and how far `% 0x280`,
/// and starts `0x28` below the ground there, lasting `0x12` turns. (The
/// figure grows as it rises over `0x22` turns, but the stage ends on the
/// turn it begins, so it is shown full size at once.)
fn rise(world: &mut World, thing: &mut Thing, _figure: ThingId) {
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    if person.entered {
        person.entered = false;
        let ground = world.land.height_at(thing.pos);
        thing.height = thing.height.max(ground) + RISES;
    }
    for _ in 0..2 {
        let way = (world.random.next() & 0x7ff) as i32;
        let far = (world.random.next() % DEBRIS_REACH) as i32;
        let at = along(thing.pos, way, far);
        let ground = world.land.height_at(at);
        let (things, land) = (&mut world.things, &world.land);
        if let Some(debris) =
            crate::effects::make(things, land, effect::DEBRIS, thing.tribe, at, ground)
        {
            debris.height -= DEBRIS_BELOW;
            debris.effect = Some(Effect::Particle {
                yaw: 0,
                pitch: 0,
                speed: DEBRIS_SPEED,
                life: DEBRIS_LIFE,
                fading: false,
                drift: Drift::default(),
            });
        }
    }
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    person.countdown -= 1;
    if person.countdown < 1 {
        // Neither the flag `8` of `0x89c661` nor `0x10` of `0x98f746`,
        // which send it to stage 4 instead, is ported.
        person.stage = 9;
        person.entered = true;
    }
}

/// A place `far` from another the way `way` (`0x4e6a70`).
pub(crate) fn along(from: WorldPos, way: i32, far: i32) -> WorldPos {
    let far = far as i16 as i32;
    from.offset(
        (sine(way & 0x7ff) * far) >> 16,
        (cosine(way & 0x7ff) * far) >> 16,
    )
}

/// Stage 9, flying to show itself to the player at this machine
/// (`0x4db980`, case 8), in steps:
///
/// 0. It flies, at `0xa0` and `0xb00` high, to `0x1a00` to the side of
///    where the player looks from (the figure keeps where that was), for
///    up to `0x78` turns. Once within `0x237` of it on both axes it
///    hovers; should the player look from elsewhere, or it be more than
///    `0x3000` away, or the turns run out, it flies off.
/// 1. It hovers, `0xb00` above the ground where it came to, for `0x20`
///    turns, turned to the player, breathing fire from the 18th to the
///    10th last; once those are over and it is within `0x20` of the
///    height it makes for, it flies off.
/// 2. It flies off, a sixth or a third of a turn round from the way it
///    faces (by its age), at `0xa0` and `0x300` high, for `0x20` turns.
/// 3. It goes to stage 4, to hunt.
fn show_itself(world: &mut World, thing: &mut Thing, figure: ThingId) {
    let player = world.tribes[Tribe::Blue.index()];
    let (Some(mut person), Some(mut motion)) = (thing.person, thing.motion) else {
        return;
    };
    let Some(mut wings) = person.wings else {
        return;
    };
    if person.entered {
        wings.step = step::OUT;
        person.fresh = true;
        person.entered = false;
    }
    match wings.step {
        step::OUT => {
            if person.fresh {
                wings.count = SHOW_TURNS;
                motion.speed = SHOW_SPEED;
                person.fresh = false;
                if let Some(Figure {
                    view, view_angle, ..
                }) = world
                    .things
                    .get_mut(figure)
                    .and_then(|figure| figure.figure.as_mut())
                {
                    *view = player.view;
                    *view_angle = player.view_angle;
                }
                let to = along(player.view, player.view_angle + 0x400, SHOW_FAR);
                motion.waypoint = to;
                motion.aim = Aim::Point(to);
                motion.re_aim = true;
                wings.mode = mode::HEADING;
                wings.speed_to = SHOW_SPEED_TO;
                wings.height_to = SHOW_HEIGHT;
                wings.climb = SHOW_CLIMB;
            }
            wings.count -= 1;
            let far = crate::fights::distance(thing.pos, motion.waypoint);
            let looks_from = world
                .things
                .get(figure)
                .and_then(|figure| figure.figure)
                .map(|figure| (figure.view, figure.view_angle));
            let stays = wings.count >= 1
                && far <= SHOW_REACH
                && looks_from == Some((player.view, player.view_angle));
            if !stays {
                wings.step = step::OFF;
                person.fresh = true;
            } else if (motion.waypoint.x as i16 as i32 - thing.pos.x as i16 as i32).abs()
                <= SHOW_NEAR
                && (motion.waypoint.z as i16 as i32 - thing.pos.z as i16 as i32).abs() <= SHOW_NEAR
            {
                wings.step = step::HOVER;
                person.fresh = true;
            }
        }
        step::HOVER => {
            if person.fresh {
                person.fresh = false;
                let ground = world.land.height_at(thing.pos);
                wings.mode = mode::HOVER;
                person.countdown = HOVER_TURNS;
                wings.above = SHOW_HEIGHT - ground;
                wings.speed_to = 0;
                wings.hover = 0;
                wings.climb = HOVER_CLIMB;
            }
            let left = person.countdown;
            if (BREATHES_FROM..=BREATHES_TO).contains(&left) {
                wings.breath = BREATHES_FOR;
            }
            if left != 0 {
                person.countdown = left - 1;
            }
            if person.countdown == 0
                && (thing.height as i32 - wings.height_to as i32).abs() <= HOVER_NEAR
            {
                wings.step = step::OFF;
                person.fresh = true;
            }
            wings.mode = mode::STAYS;
            let (dx, dz) = thing
                .pos
                .delta_to(crate::build::the_player(world, Tribe::Blue));
            thing.motion = Some(motion);
            crate::routes::give_up(&mut world.routes, thing);
            motion = thing.motion.unwrap_or(motion);
            motion.aim = Aim::Facing(bearing(dx, dz) & 0x7ff);
            motion.re_aim = true;
        }
        step::OFF => {
            if person.fresh {
                wings.count = OFF_TURNS;
                wings.mode = mode::HEADING;
                wings.breath = 0;
                motion.speed = OFF_SPEED;
                wings.speed_to = SHOW_SPEED_TO;
                wings.height_to = OFF_HEIGHT;
                wings.climb = OFF_CLIMB;
                person.fresh = false;
                let round = if thing.age & 1 != 0 { 0x555 } else { 0x2ab };
                thing.motion = Some(motion);
                crate::routes::give_up(&mut world.routes, thing);
                motion = thing.motion.unwrap_or(motion);
                motion.aim = Aim::Facing((thing.angle + round) & 0x7ff);
                motion.re_aim = true;
            }
            wings.count -= 1;
            if wings.count == 0 {
                wings.step = step::DONE;
                person.fresh = true;
            }
        }
        _ => {
            person.stage = 4;
            person.entered = true;
        }
    }
    thing.person = Some(Person {
        wings: Some(wings),
        ..person
    });
    thing.motion = Some(motion);
}

/// The height of what stands highest in the cell a place is in
/// (`0x44e860`): the ground's, and half the height of a building or of
/// the first of the cell's scenery that has height. Only the ground is
/// ported.
fn top(world: &World, at: WorldPos) -> i16 {
    world.land.height_at(at)
}

/// Turns one angle towards another by no more than a step
/// (`0x4e6c80`). The angles are kept as the original keeps them, as
/// shorts: one it reaches is kept as it was given, even below zero.
fn ease(from: i32, to: i32, by: i16) -> i32 {
    let (from, to, by) = (from as i16 as i32, to as i16 as i32, by as i32);
    let mut apart = to - from;
    let mut size = apart.abs();
    if size > 0x400 {
        size = 0x800 - size;
    }
    let mut way = 0;
    if apart != 0 {
        if apart.abs() > 0x400 {
            apart += if apart >= 0 { -0x800 } else { 0x800 };
        }
        way = if apart < 0 { -1 } else { 1 };
    }
    if by < size as i16 as i32 {
        (way * by + from) & 0x7ff
    } else {
        to
    }
}

/// Which way one angle lies from another (`0x4e9ba0`): 1, -1, or 0 when
/// they are the same.
fn side(from: i32, to: i32) -> i32 {
    let mut apart = from as i16 as i32 - to as i16 as i32;
    if apart == 0 {
        return 0;
    }
    if apart.abs() > 0x400 {
        apart += if apart >= 0 { -0x800 } else { 0x800 };
    }
    if apart < 0 { -1 } else { 1 }
}

/// How far apart two angles are, the shorter way (`0x4e9b70`).
fn apart(a: i32, b: i32) -> i32 {
    let size = (a as i16 as i32 - b as i16 as i32).abs();
    if size > 0x400 { 0x800 - size } else { size }
}

/// The angle's flight (`0x4ddb30`). What it does first goes by how it
/// flies:
///
/// * 0: it holds the way it faces.
/// * 1 and 5: it holds the way it faces and makes for speed 8. Every 8 to
///   23 turns (`& 0xf` and 8, the third draw) it makes for a height `0x83`
///   above what stands highest where it is and up to 31 more (the
///   second, `& 0x1f`); in mode 1 it first aims a new way (the first,
///   `& 0x7ff`).
/// * 2 and 3: it climbs or sinks at the rate that brings it to the
///   height it makes for as it comes to its waypoint.
/// * 4: it rolls while it turns.
/// * 7: it does not move.
/// * 8: it spins by its count of `0x1c`.
///
/// It then comes up to the speed it makes for by 38 32nds (from 4 at
/// least), or down by 30 32nds. Moving, it heads for its aim, turns
/// towards that by `0x38` (`0x70` swooping) unless it holds the way it
/// faces, and flies at its speed along the ground, keeping what it rose
/// or sank last turn, no more than 192 along each axis and 256 up or
/// down. It climbs or sinks towards the height it makes for at no more
/// than its climb (halved within twice that, and again within it), and
/// keeps 100 above what stands where it is (the ground swooping), coming
/// up by `0x40` a turn; it is on the ground if it would go below it.
///
/// The figure that shows it goes where it is and faces as it faces. It
/// swoops in mode 3, and otherwise flies. Speeding up to its speed it
/// tilts forward the more the further it is short of that (at most
/// `0x1c7`, by `0x2d` a turn); hovering at stage 9 it tilts `0x700`
/// (by `0x22`), and otherwise it tilts back by 1 a turn. Turning in mode
/// 4 it rolls `0xaa` the way it turns, facing more than a quarter turn
/// from where it heads it rolls a third of that (at most `0x155`) the way
/// it faces, and otherwise it rolls back, by `0x38` a turn.
///
/// Not ported: being thrown or falling (flags `0x2000` and `0x80000` of
/// `0x0c`), and the cells it shows the player of its own tribe.
fn fly(world: &mut World, thing: &mut Thing, figure: ThingId) {
    let (Some(person), Some(mut motion)) = (thing.person, thing.motion) else {
        return;
    };
    let Some(mut wings) = person.wings else {
        return;
    };
    let swoops = wings.mode == mode::SWOOP;
    let stooping = person.stage == 6 && wings.step == 2;
    let mut rate = wings.climb as i32;
    let mut turning = false;
    let mut turning_way = 0;
    let mut still = false;
    // The speed it makes for this turn is the one it had before how it
    // flies sets another.
    let speed_to = wings.speed_to as i32;
    motion.facing_held = false;
    match wings.mode {
        mode::ON => motion.facing_held = true,
        mode::HOVER | mode::STAYS => {
            motion.facing_held = true;
            wings.speed_to = HOVER_SPEED;
            if wings.hover != 0 {
                wings.hover -= 1;
            } else {
                if wings.mode != mode::STAYS {
                    let way = (world.random.next() & 0x7ff) as i32;
                    thing.motion = Some(motion);
                    crate::routes::give_up(&mut world.routes, thing);
                    motion = thing.motion.unwrap_or(motion);
                    motion.aim = Aim::Facing(way);
                    motion.re_aim = true;
                }
                let more = (world.random.next() & 0x1f) as i16;
                wings.height_to = wings.above + top(world, thing.pos) + more;
                wings.hover = (world.random.next() & 0xf) as u8 + 8;
            }
        }
        mode::TO_WAYPOINT | mode::SWOOP => {
            rate = 2;
            if motion.speed != 0 {
                let turns = (crate::fights::distance(thing.pos, motion.waypoint) as i32
                    / motion.speed)
                    .max(1);
                rate = ((wings.height_to as i32 - thing.height as i32) / turns).abs();
            }
        }
        mode::TURNING => {
            if let Aim::Facing(aim) = motion.aim
                && aim != motion.heading
            {
                turning = true;
                turning_way = side(motion.heading, aim);
            }
        }
        mode::STILL => {
            motion.facing_held = true;
            still = true;
        }
        mode::SPINNING => {
            let heading = (thing.angle + wings.count as i32 * 0x1c) & 0x7ff;
            motion.heading = heading;
            thing.angle = heading;
        }
        _ => {}
    }
    if !still {
        let (speed, to) = (motion.speed, speed_to);
        if speed != to {
            motion.speed = if to <= speed {
                (speed * SLOWS / 32).max(to)
            } else if speed >= LEAST_SPEED {
                (speed * SPEEDS / 32).min(to)
            } else {
                LEAST_SPEED
            };
        }
        let (mut x, mut z, mut height) =
            (thing.pos.x as i32, thing.pos.z as i32, thing.height as i32);
        if motion.speed != 0 {
            let heading = match motion.aim {
                Aim::Facing(heading) => heading,
                Aim::Point(to) => {
                    let (dx, dz) = thing.pos.delta_to(to);
                    bearing(dx, dz) & 0x7ff
                }
            };
            motion.heading = heading;
            if !motion.facing_held {
                let to = if motion.faces_backwards {
                    (heading + 0x400) & 0x7ff
                } else {
                    heading
                };
                let by = if swoops { SWOOP_TURNS_BY } else { TURNS };
                thing.angle = ease(thing.angle, to, by as i16);
            }
            let [vx, vy, vz] = &mut motion.velocity;
            *vx = 0;
            *vz = 0;
            *vy = (*vy).max(0);
            *vx += ((sine(heading) * motion.speed) >> 16) as i16 as i32;
            *vz += ((cosine(heading) * motion.speed) >> 16) as i16 as i32;
            *vx = (*vx).clamp(-MOST_ALONG, MOST_ALONG);
            *vz = (*vz).clamp(-MOST_ALONG, MOST_ALONG);
            *vy = (*vy).clamp(-MOST_UP, MOST_UP);
            x += *vx;
            height += *vy;
            z += *vz;
        }
        let off = wings.height_to as i32 - height;
        if off.abs() <= rate * 2 {
            rate /= 2;
        }
        if off.abs() <= rate {
            rate /= 2;
        }
        let by = off.abs().min(rate);
        height += if off <= 0 { -by } else { by };
        let at = WorldPos::new(x as u16, z as u16);
        let ground = world.land.height_at(at) as i32;
        let clears = if swoops || stooping {
            ground
        } else {
            top(world, at) as i32
        } + CLEARS as i32;
        if height <= clears {
            height = if clears - height >= CLEARS_BY as i32 {
                height + CLEARS_BY as i32
            } else {
                clears
            };
        }
        if height <= ground {
            motion.airborne = false;
            height = ground;
        } else {
            motion.airborne = true;
        }
        thing.pos = at;
        thing.height = height as i16;
    }
    // The figure that shows it.
    let wanted = if person.stage != 7 && person.stage != 8 && (swoops || stooping) {
        SWOOPING
    } else {
        FLYING
    };
    let backwards = motion.facing_held || motion.faces_backwards;
    let (mut tilt_to, mut tilts) = (0, 1);
    if !backwards && !swoops && !stooping && motion.speed < wings.speed_to as i32 {
        let speed_to = wings.speed_to as i32;
        let short = if motion.speed > speed_to / 3 {
            speed_to - motion.speed
        } else {
            100
        };
        tilt_to = short.clamp(0, 100) * MOST_TILT / 100;
        tilts = TILTS;
    }
    if person.stage == 9 && wings.step == step::HOVER {
        tilt_to = HOVER_TILT as i32;
        tilts = HOVER_TILTS;
    }
    let mut roll_to = 0;
    if (!backwards && !swoops) || turning {
        let (mut size, mut way) = (TURNING_ROLL, turning_way);
        if !turning {
            size = apart(thing.angle, motion.heading);
            way = 0;
            if size > 0x200 {
                size /= 3;
                way = side(thing.angle, motion.heading);
            }
        }
        roll_to = size.min(MOST_ROLL) * way;
    }
    let (pos, height, angle) = (thing.pos, thing.height, thing.angle);
    world.things.move_to(figure, pos);
    if let Some(shown) = world.things.get_mut(figure) {
        shown.height = height;
        shown.angle = angle;
        if let Some(figure) = shown.figure.as_mut() {
            morph(figure, wanted);
            figure.tilt = ease(figure.tilt, tilt_to, tilts);
            figure.roll = ease(figure.roll, roll_to, ROLLS);
        }
    }
    thing.person = Some(Person {
        wings: Some(wings),
        ..person
    });
    thing.motion = Some(motion);
}

/// Has the figure change to another model (`0x4de440`): to swoop it
/// counts up 5 turns first, and back down again to fly.
fn morph(figure: &mut Figure, wanted: i16) {
    if figure.model != wanted {
        figure.wanted = wanted;
    }
    if figure.wanted == figure.model {
        return;
    }
    let changes = match figure.wanted {
        SWOOPING if figure.morph >= SWOOP_TURNS => true,
        SWOOPING => {
            figure.morph += 1;
            false
        }
        FLYING if figure.morph <= 0 => true,
        FLYING => {
            figure.morph -= 1;
            false
        }
        _ => true,
    };
    if changes {
        figure.model = figure.wanted;
    }
}
