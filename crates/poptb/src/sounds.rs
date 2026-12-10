//! Sounds, from the game's bank of samples (`Sound/soundd2.sdt`).
//!
//! The original plays a sound by a number of its own (`0x48a050`, with a
//! thing to hear it at): a row of 12 bytes at `0x5acf60` for each gives
//! the first of its samples (`u16` at 0, counting from 1 in the bank's
//! order), how many to choose among (byte 5) and how loud (byte 10, of
//! 127); the row is read from the game's executable as it loads. (With
//! an option, `0x895db6`, and byte 11 set, the `u16` at 2 and byte 6 are
//! taken instead: not followed.) The simulation keeps the sounds it plays
//! where the original does (`World::heard`), which are played as they
//! come, each as loud as it is near where the camera looks, and not heard
//! far off.

use std::collections::HashMap;
use std::num::NonZero;

use bevy::audio::{AddAudioSource, Decodable, Volume};
use bevy::prelude::*;
use pop_assets::sound::SoundBank;
use pop_render::{GameFiles, GameWorld, ViewFocus};
use pop_world::{ThingId, WorldPos};

/// How far off, in cells, a sound is still heard.
const HEARD_WITHIN: f32 = 24.0;

/// A sample, played as it is.
#[derive(Asset, TypePath, Clone)]
pub struct Pcm {
    rate: u32,
    samples: std::sync::Arc<[f32]>,
}

impl Decodable for Pcm {
    type Decoder = rodio::buffer::SamplesBuffer;

    fn decoder(&self) -> Self::Decoder {
        rodio::buffer::SamplesBuffer::new(
            NonZero::new(1).unwrap(),
            NonZero::new(self.rate.max(1)).unwrap(),
            self.samples.to_vec(),
        )
    }
}

/// Where the original's rows for its sounds are, and how many are read.
const SOUND_ROWS: u32 = 0x5acf60;
const SOUNDS: u16 = 0x100;

/// The samples, in the bank's order, and the original's row for each of
/// its sounds.
#[derive(Resource, Default)]
pub(crate) struct Library {
    samples: Vec<Handle<Pcm>>,
    sounds: HashMap<u16, [u8; 12]>,
}

impl Library {
    /// One of a sound's samples, chosen by a number, and how loud it is.
    pub(crate) fn pick(&self, sound: u16, choice: u32) -> Option<(Handle<Pcm>, f32)> {
        let row = self.sounds.get(&sound)?;
        let first = u16::from_le_bytes([row[0], row[1]]) as usize;
        let count = (row[5] as usize).max(1);
        let sample = self
            .samples
            .get((first + choice as usize % count).checked_sub(1)?)?;
        Some((sample.clone(), row[10] as f32 / 127.0))
    }
}

pub struct SoundsPlugin;

/// The sounds the interface plays itself: the original's click as the
/// player gives an order (`0x6a`; `0x4aa8b0` for a walk, `0x4ac45b` for
/// a spell cast), heard everywhere alike, and the voices of the people
/// the player picks, heard where they are.
#[derive(Resource, Default)]
pub(crate) struct Interface(pub(crate) Vec<(u16, Option<WorldPos>)>);

/// Sounds the interface plays at things, as the original does from what
/// it draws: each heard where its thing is, and (with `true`) not while
/// the thing is sounding already.
#[derive(Resource, Default)]
pub(crate) struct Voiced(pub(crate) Vec<(u16, WorldPos, ThingId, bool)>);

/// The click of an order given.
pub(crate) const ORDERED: u16 = 0x6a;

impl Plugin for SoundsPlugin {
    fn build(&self, app: &mut App) {
        app.add_audio_source::<Pcm>()
            .init_resource::<Library>()
            .init_resource::<Interface>()
            .init_resource::<Voiced>()
            .add_systems(Startup, load_library)
            .add_systems(
                Update,
                (
                    crate::ambient::play,
                    crate::ambient::keep_going,
                    crate::ambient::heads_talk,
                    crate::ambient::battle,
                    play_what_happens,
                )
                    .chain(),
            );
    }
}

fn load_library(
    files: Res<GameFiles>,
    mut pcms: ResMut<Assets<Pcm>>,
    mut library: ResMut<Library>,
) {
    let bank = match SoundBank::load(&files.0) {
        Ok(bank) => bank,
        Err(e) => {
            warn!("no sounds: {e}");
            return;
        }
    };
    match pop_assets::executable::Executable::load(&files.0) {
        Ok(exe) => {
            for sound in 0..SOUNDS {
                if let Some(row) = exe.bytes::<12>(SOUND_ROWS + 12 * sound as u32) {
                    library.sounds.insert(sound, row);
                }
            }
        }
        Err(e) => warn!("no sounds: cannot read the game's executable: {e}"),
    }
    for sound in bank.sounds {
        let samples = sound
            .samples
            .iter()
            .map(|&s| s as f32 / 32768.0)
            .collect::<Vec<_>>()
            .into();
        let handle = pcms.add(Pcm {
            rate: sound.rate,
            samples,
        });
        library.samples.push(handle);
    }
}

/// The level last seen, to tell when a new one opens.
#[derive(Default)]
struct Seen {
    level: Option<u16>,
}

fn play_what_happens(
    mut commands: Commands,
    mut world: ResMut<GameWorld>,
    focus: Res<ViewFocus>,
    library: Res<Library>,
    mut seen: Local<Seen>,
    mut started: Local<HashMap<u16, f64>>,
    mut sounding: Local<HashMap<ThingId, (u16, Entity)>>,
    playing: Query<(), With<PlaybackSettings>>,
    time: Res<Time>,
    mut interface: ResMut<Interface>,
    mut voiced: ResMut<Voiced>,
) {
    // Taken without marking the world changed, which would have the
    // panels filled anew every frame.
    let played = std::mem::take(&mut world.bypass_change_detection().0.heard);
    let world = &world.0;
    // Everything of a level is new as it opens: none of it is heard.
    let quiet = seen.level != Some(world.info.number);
    seen.level = Some(world.info.number);
    for quiet in played.iter().filter(|played| played.stops) {
        if let Some(thing) = quiet.thing
            && let Some(&(sound, entity)) = sounding.get(&thing)
            && sound == quiet.sound
        {
            sounding.remove(&thing);
            commands.entity(entity).try_despawn();
        }
    }
    let me = crate::orders::player();
    let mut heard: Vec<(u16, Option<WorldPos>, u32, Option<(ThingId, bool)>)> = played
        .iter()
        .filter(|played| !played.stops)
        .filter_map(|played| match played.voice {
            Some((tribe, others)) if tribe != me => others.map(|sound| (sound, played)),
            _ => Some((played.sound, played)),
        })
        .enumerate()
        .map(|(i, (sound, played))| {
            (
                sound,
                played.at,
                world.tick as u32 ^ i as u32,
                played.thing.map(|thing| (thing, played.unless_sounding)),
            )
        })
        .collect();
    heard.extend(
        std::mem::take(&mut interface.0)
            .into_iter()
            .map(|(sound, at)| (sound, at, world.tick as u32, None)),
    );
    heard.extend(
        std::mem::take(&mut voiced.0)
            .into_iter()
            .map(|(sound, at, thing, unless)| {
                (sound, Some(at), world.tick as u32, Some((thing, unless)))
            }),
    );
    if quiet {
        return;
    }
    let now = time.elapsed_secs_f64();
    // A thing sounds until its sound ends.
    sounding.retain(|_, &mut (_, entity)| playing.contains(entity));
    for (sound, at, seed, thing) in heard {
        if let Some((thing, true)) = thing
            && sounding.contains_key(&thing)
        {
            continue;
        }
        let loudness = at.map_or(1.0, |at| 1.0 - distance(focus.cells, at) / HEARD_WITHIN);
        if loudness <= 0.0 {
            continue;
        }
        // The same sound does not start again within a quarter of a
        // second of the last time it did (`0x48abb0`).
        if started
            .get(&sound)
            .is_some_and(|&last| now - last < AGAIN_AFTER)
        {
            continue;
        }
        started.insert(sound, now);
        let choice = seed.wrapping_mul(0x9E37_79B1) >> 16;
        if let Some((sample, volume)) = library.pick(sound, choice) {
            let entity = commands
                .spawn((
                    AudioPlayer(sample),
                    PlaybackSettings::DESPAWN.with_volume(Volume::Linear(loudness * volume)),
                ))
                .id();
            if let Some((thing, _)) = thing {
                sounding.insert(thing, (sound, entity));
            }
        }
    }
}

/// How long, in seconds, before a sound may start again.
const AGAIN_AFTER: f64 = 0.25;

/// Cells from where the camera looks to a thing, the short way round the
/// world each way.
fn distance(cells: Vec2, pos: WorldPos) -> f32 {
    let at = pop_render::globe::cells_of(pos);
    let apart = |a: f32, b: f32| {
        let d = (a - b).rem_euclid(128.0);
        d.min(128.0 - d)
    };
    Vec2::new(apart(cells.x, at.x), apart(cells.y, at.y)).length()
}
