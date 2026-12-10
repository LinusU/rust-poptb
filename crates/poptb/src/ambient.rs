//! The sounds of what is in view (`0x489770`, every frame drawn, from
//! `0x411212`). The original goes by counts its drawing keeps (copied at
//! `0x467342`): the land points drawn in the nearer half of the view
//! (`0x87cb74`) and those of them at sea (`0x87cbc0`, bit 2 of the cell
//! kind's row at `0x5aa328`), and the trees drawn (`0x87cbbc`, scenery
//! models 1 to 6 big enough on the screen, `0x48b2c0`). Here the land
//! within a few cells of where the view looks stands for the first two,
//! and the trees within the view's reach for the third.
//!
//! It also keeps sounds going: the land's ambience (`0x489a30`), the
//! three loudest of five loops by how much of the land near the view is
//! low, coast, high or sea, and a hum (`0xc3`) while something shielded
//! is drawn (`0x87cb4c`). (Not ported: `0x54` outside the game.)

use std::collections::HashMap;

use bevy::audio::Volume;
use bevy::prelude::*;
use pop_render::GameWorld;
use pop_render::ViewFocus;
use pop_render::globe::cells_of;
use pop_world::{SceneryKind, ThingClass};

use crate::sounds::{Interface, Library};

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

/// The land's loops: low land, coast, high land, one never heard, and
/// sea (`0x1d`, `0x1e`, `0x1f`, `0x21`, `0x20`; the sea's `0xd5` in land
/// style 16, and `199`, `200`, `201`, `0x21`, `202` in style 30).
fn land_loops(style: u8) -> [u16; 5] {
    match style {
        16 => [0x1d, 0x1e, 0x1f, 0x21, 0xd5],
        30 => [199, 200, 0xc9, 0x21, 0xca],
        _ => [0x1d, 0x1e, 0x1f, 0x21, 0x20],
    }
}

/// The hum of something shielded in view.
const SHIELDED: u16 = 0xc3;

/// Land above this is high (as `0x467bdc` splits the land drawn).
const HIGH: u16 = 0x200;

/// How many of the loops are heard at once.
const HEARD_LOOPS: usize = 3;

/// The sounds kept going, as `0x489770` starts its loops (with flag 5)
/// and stops the hum (`0x48b010`).
pub(crate) fn keep_going(
    mut commands: Commands,
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    library: Res<Library>,
    mut going: Local<HashMap<u16, Entity>>,
    playing: Query<(), With<PlaybackSettings>>,
) {
    let world = &world.0;
    let (fx, fz) = (focus.cells.x.floor() as i32, focus.cells.y.floor() as i32);
    let (mut sea, mut low, mut high) = (0u32, 0u32, 0u32);
    for dz in -NEAR..=NEAR {
        for dx in -NEAR..=NEAR {
            let (x, z) = ((fx + dx).rem_euclid(128), (fz + dz).rem_euclid(128));
            if world.land.is_sea(x, z) {
                sea += 1;
            } else if world.land.height(x, z) > HIGH {
                high += 1;
            } else {
                low += 1;
            }
        }
    }
    let near = (sea + low + high).max(1);
    // The coast is as `0x489a30` reckons it: twice the lesser of the sea
    // and the low land, not over the land drawn.
    let levels = [
        (low << 8) / near,
        2 * sea.min(low),
        (high << 8) / near,
        0,
        (sea << 8) / near,
    ];
    let mut order: Vec<usize> = (0..levels.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(levels[i]));
    let loops = land_loops(world.info.land_style);
    let mut wanted: Vec<u16> = order
        .into_iter()
        .take(HEARD_LOOPS)
        .filter(|&i| levels[i] != 0)
        .map(|i| loops[i])
        .collect();
    let shielded = world.things().any(|thing| {
        thing.person.is_some_and(|person| person.shielded != 0)
            && cells_of(thing.pos).distance(focus.cells) < TREES_WITHIN
    });
    if shielded {
        wanted.push(SHIELDED);
    }
    going.retain(|sound, entity| {
        let keep = wanted.contains(sound) && playing.contains(*entity);
        if !keep {
            commands.entity(*entity).try_despawn();
        }
        keep
    });
    for sound in wanted {
        if going.contains_key(&sound) {
            continue;
        }
        if let Some((sample, volume)) = library.pick(sound, 0) {
            let entity = commands
                .spawn((
                    AudioPlayer(sample),
                    PlaybackSettings::LOOP.with_volume(Volume::Linear(volume)),
                ))
                .id();
            going.insert(sound, entity);
        }
    }
}
