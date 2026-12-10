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
use pop_assets::morph::Morphs;
use pop_render::ViewFocus;
use pop_render::globe::cells_of;
use pop_render::{GameFiles, GameWorld};
use pop_world::{SceneryKind, ThingClass, ThingId};

use crate::sounds::{Interface, Library, Voiced};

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

/// The sound of a stone head as its look turns past its second shape.
const HEAD_TALKS: u16 = 0xc1;

/// The models that move, of the level's bank, and each head's clock
/// (`0x37`, in quarter frames) with how it was shown when last seen, and
/// whether it got to the frame it was to move on to.
#[derive(Default)]
pub(crate) struct Mouths {
    bank: Option<(u16, u8)>,
    morphs: Morphs,
    clocks: HashMap<ThingId, (u16, (u16, Option<u8>, bool), bool)>,
}

/// A stone head whose look moves turns it on each frame drawn
/// (`0x4ee969`, by 4 of a quarter frame, from look kind 4's row at
/// `0x5a6af8`), back to the first after its last; held at a frame it does
/// not, but one to move on to that frame first does until it is there
/// (`0x40c9f0`). Its turn (`0x4a8b00`) hears it (`0xc1`) at the frame its
/// second shape starts at, and past it while it is not sounding. Here a
/// head in reach of the view is turned and heard; one whose look changes
/// starts again (as `0x4ee700` sets its clock to 0).
pub(crate) fn heads_talk(
    world: Res<GameWorld>,
    files: Res<GameFiles>,
    focus: Res<ViewFocus>,
    mut mouths: Local<Mouths>,
    mut voiced: ResMut<Voiced>,
) {
    let world = &world.0;
    let bank = (world.info.number, world.info.object_bank);
    if mouths.bank != Some(bank) {
        mouths.bank = Some(bank);
        mouths.morphs = Morphs::load_for_level(&files.0, bank.1).unwrap_or_default();
        mouths.clocks.clear();
    }
    let Mouths { morphs, clocks, .. } = &mut *mouths;
    for thing in world.things() {
        let Some(head) = thing.head.filter(|head| head.look != 0) else {
            continue;
        };
        if cells_of(thing.pos).distance(focus.cells) >= TREES_WITHIN {
            continue;
        }
        let Some(morph) = morphs.of(head.look) else {
            continue;
        };
        let shown = (head.look, head.held, head.once);
        let (clock, was, there) = clocks.entry(thing.id).or_insert((0, shown, false));
        if was.0 != shown.0 {
            *clock = 0;
        }
        if *was != shown {
            (*was, *there) = (shown, false);
        }
        let moving = head.held.is_none() || (head.once && !*there);
        if !moving {
            continue;
        }
        *clock += 4;
        if *clock >= morph.last * 4 + 4 {
            *clock = 0;
        }
        let frame = (*clock >> 2) % (morph.last + 1);
        if let Some(to) = head.held.filter(|_| head.once)
            && to as u16 == frame + 1
        {
            *there = true;
        }
        let Some(&second) = morph.starts.get(1) else {
            continue;
        };
        if frame >= second {
            voiced
                .0
                .push((HEAD_TALKS, thing.pos, thing.id, frame != second));
        }
    }
    clocks.retain(|id, _| world.things.get(*id).is_some());
}

/// The noise of fighting, kept going (`0x6c`).
const BATTLE: u16 = 0x6c;
/// How far off, in world units squared, a fight is heard (`0x9000000`).
const BATTLE_HEARD: i64 = 0x900_0000;
/// The fights not heard at first, every turn.
const BATTLE_UNHEARD: usize = 6;

/// The noise of fighting (`0x489e50`, from the turn's walk of the melees,
/// `0x4ec7fa`): every melee but the first six adds to it by how near it is
/// to where the player looks, up to 127 for one there, nothing from
/// `0x3000` off; while there is any it is kept going so loud, and it
/// stops once there is none.
pub(crate) fn battle(
    mut commands: Commands,
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    library: Res<Library>,
    mut going: Local<Option<Entity>>,
    mut sinks: Query<&mut AudioSink>,
    playing: Query<(), With<PlaybackSettings>>,
) {
    let world = &world.0;
    let melee = ThingClass::Marker(10, pop_world::thing::unseen::MELEE);
    let loudness: i64 = world
        .things()
        .filter(|thing| thing.class == melee)
        .skip(BATTLE_UNHEARD)
        .map(|thing| {
            let at = cells_of(thing.pos);
            let wrap = |d: f32| (d + 64.0).rem_euclid(128.0) - 64.0;
            let (dx, dz) = (
                (wrap(at.x - focus.cells.x) * 512.0) as i64,
                (wrap(at.y - focus.cells.y) * 512.0) as i64,
            );
            let apart = dx * dx + dz * dz;
            if apart > BATTLE_HEARD {
                return 0;
            }
            ((BATTLE_HEARD - apart) / 0x900 * 0x7f >> 16) / 4
        })
        .sum::<i64>()
        .min(0x7f);
    if going.is_some_and(|entity| !playing.contains(entity)) {
        *going = None;
    }
    if loudness == 0 {
        if let Some(entity) = going.take() {
            commands.entity(entity).try_despawn();
        }
        return;
    }
    let Some((sample, volume)) = library.pick(BATTLE, 0) else {
        return;
    };
    let volume = volume * loudness as f32 / 127.0;
    match *going {
        Some(entity) => {
            if let Ok(mut sink) = sinks.get_mut(entity) {
                sink.set_volume(Volume::Linear(volume));
            }
        }
        None => {
            *going = Some(
                commands
                    .spawn((
                        AudioPlayer(sample),
                        PlaybackSettings::LOOP.with_volume(Volume::Linear(volume)),
                    ))
                    .id(),
            );
        }
    }
}
