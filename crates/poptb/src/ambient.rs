//! The sounds of what is in view (`0x489770`, every frame drawn, from
//! `0x411212`). The original goes by counts its drawing keeps (copied at
//! `0x467342`): the land points drawn in the nearer half of the view
//! (`0x87cb74`) and those of them at sea (`0x87cbc0`, bit 2 of the cell
//! kind's row at `0x5aa328`), and the trees drawn (`0x87cbbc`, scenery
//! models 1 to 6 big enough on the screen, `0x48b2c0`). Here the land
//! within a few cells of where the view looks stands for the first two,
//! and the trees within the view's reach for the third.
//!
//! (Not ported: `0xc3` kept going while something shielded is drawn,
//! `0x87cb4c`; the three loudest of five kinds of thing in view,
//! `0x489a30`; and `0x54` outside the game.)

use bevy::prelude::*;
use pop_render::GameWorld;
use pop_render::ViewFocus;
use pop_render::globe::cells_of;
use pop_world::{SceneryKind, ThingClass};

use crate::sounds::Interface;

/// The sea about the view (one in 256 frames, all near it at sea, but in
/// land style 30), and the trees in view (one in 128 frames: `0xc2` in
/// style 22, `0xc6` in 30, else `0x1c`).
const SEA: u16 = 0x50;
const TREES: u16 = 0x1c;
const TREES_22: u16 = 0xc2;
const TREES_30: u16 = 0xc6;

/// How near the view's middle the land counts as the nearer half of the
/// view, and how far trees are heard, in cells.
const NEAR: i32 = 6;
const TREES_WITHIN: f32 = 16.0;

/// A draw of the sounds' own numbers (as `0x89bc72` is drawn).
fn draw(seed: &mut u32) -> u32 {
    let next = seed.wrapping_mul(0x24a1).wrapping_add(0x24df);
    *seed = next.rotate_right(13);
    *seed
}

/// Each frame drawn, as `0x489770`.
pub(crate) fn play(
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    mut seed: Local<u32>,
    mut interface: ResMut<Interface>,
) {
    let world = &world.0;
    let style = world.info.land_style;
    let (fx, fz) = (focus.cells.x.floor() as i32, focus.cells.y.floor() as i32);
    let all_sea = (-NEAR..=NEAR)
        .flat_map(|dz| (-NEAR..=NEAR).map(move |dx| (dx, dz)))
        .all(|(dx, dz)| {
            world
                .land
                .is_sea((fx + dx).rem_euclid(128), (fz + dz).rem_euclid(128))
        });
    if all_sea && draw(&mut seed) & 0xff == 0 && style != 30 {
        interface.0.push((SEA, None));
    }
    let roll = draw(&mut seed);
    if roll & 0x7f == 0 {
        let trees = world.things().any(|thing| {
            matches!(thing.class, ThingClass::Scenery(SceneryKind::Tree(_)))
                && cells_of(thing.pos).distance(focus.cells) < TREES_WITHIN
        });
        if trees {
            let sound = match style {
                22 => TREES_22,
                30 => TREES_30,
                _ => TREES,
            };
            interface.0.push((sound, None));
        }
    }
}
