//! Raising and lowering the land by hand (effect models 44 and 45, set up
//! at `0x513d20`; made by packet `0x85`, the panel's actions `0xc3` and
//! `0xc2` in a mode with flag `0x20` of `0x89d17c`). The effect does its
//! work as it is set up, and is gone.

use pop_world::{ThingClass, Tribe, World, WorldPos};

use crate::volcano::{apart, cell};

/// The effect models that raise and lower the land.
const RAISES: u8 = 44;
const LOWERS: u8 = 45;
/// How far above or below the point's own height the land is brought
/// (`0x5aa5d8`), the highest the land goes, and how far the bump
/// reaches.
const STEP: i32 = 32;
const HIGHEST: i32 = 0x400;
const REACH: i32 = 0x400;

/// Raises or lowers the land round a grid point (`0x513d20`), the tribe's
/// effect being made there and gone at once. Its target is the point's
/// height 32 higher or lower, kept within 0 and `0x400`. Each of the five
/// by five grid points round it (from two cells before it) within `0x400`
/// (`0x450370`) is brought to a cosine bump of that: raised to the target
/// times the cosine of half its distance (a quarter turn at `0x400`), if
/// that is higher; or lowered to `0x400` less `0x400` less the target
/// times that cosine, if that is lower. Each point changed is kept within
/// 0 and `0x400` and jolted (`0x44f2f0` with flag 1), and the land four
/// round is set up again at the end of the turn (`0x44ddf0`).
pub fn shape(world: &mut World, tribe: Tribe, raise: bool, at: (u8, u8)) {
    let at = (at.0 & 0xfe, at.1 & 0xfe);
    let pos = WorldPos::new(u16::from(at.0) << 8, u16::from(at.1) << 8);
    let model = if raise { RAISES } else { LOWERS };
    let Some(made) = world
        .things
        .make(ThingClass::Marker(7, model), Some(tribe), pos)
    else {
        return;
    };
    let made = made.id;
    let (cx, cz) = cell(at);
    let now = |world: &World, x: i32, z: i32| world.land.height(x, z) as i16 as i32;
    let step = if raise { STEP } else { -STEP };
    let target = (now(world, cx, cz) + step).clamp(0, HIGHEST);
    for row in 0..5u8 {
        for column in 0..5u8 {
            let point = (
                at.0.wrapping_sub(4).wrapping_add(column * 2),
                at.1.wrapping_sub(4).wrapping_add(row * 2),
            );
            let far = apart(at, point);
            if far > REACH {
                continue;
            }
            let bump = crate::motion::cosine(far / 2);
            let (gx, gz) = cell(point);
            let height = now(world, gx, gz);
            let to = if raise {
                (bump * target) >> 16
            } else {
                HIGHEST - ((bump * (HIGHEST - target)) >> 16)
            };
            let changes = if raise { to > height } else { to < height };
            if changes {
                world.land.write_height(gx, gz, to.clamp(0, HIGHEST) as u16);
                crate::effects::shake_within(world, gx, gz, 1);
            }
        }
    }
    world.land.set_up_later(cx, cz, 4);
    world.things.remove(made);
}
