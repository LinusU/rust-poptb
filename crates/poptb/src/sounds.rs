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
//! come; where it does not yet, the front end plays the original's number
//! for what it sees happen: a spell's effect or a shot as it appears, a
//! brave starting to chop a tree or to work on a building, a building
//! catching fire. Each is as loud as it is near where the camera looks,
//! and not heard far off.

use std::collections::{HashMap, HashSet};
use std::num::NonZero;

use bevy::audio::{AddAudioSource, Decodable, Volume};
use bevy::prelude::*;
use pop_assets::sound::SoundBank;
use pop_render::{GameFiles, GameWorld, ViewFocus};
use pop_world::thing::{effect, shot};
use pop_world::{Order, State, Thing, ThingClass, ThingId, World, WorldPos};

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
struct Library {
    samples: Vec<Handle<Pcm>>,
    sounds: HashMap<u16, [u8; 12]>,
}

impl Library {
    /// One of a sound's samples, chosen by a number, and how loud it is.
    fn pick(&self, sound: u16, choice: u32) -> Option<(Handle<Pcm>, f32)> {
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

impl Plugin for SoundsPlugin {
    fn build(&self, app: &mut App) {
        app.add_audio_source::<Pcm>()
            .init_resource::<Library>()
            .add_systems(Startup, load_library)
            .add_systems(Update, play_what_happens);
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

/// The original's sound for a thing as it appears.
fn on_appearing(thing: &Thing) -> Option<u16> {
    Some(match thing.class {
        ThingClass::Marker(8, shot::BLAST) => 161,
        ThingClass::Marker(8, shot::CINDER | shot::BOMB) => 188,
        ThingClass::Marker(7, model) => match model {
            effect::BURST | effect::FLASH => 178,
            effect::IMPACT => 182,
            effect::STRIKE => 162,
            effect::WHIRLWIND => 163,
            effect::FIRESTORM => 179,
            effect::INVISIBILITY => 49,
            effect::BRIDGE => 41,
            effect::SHIELD => 195,
            effect::GHOST_ARMY => 168,
            effect::SPLASH => 44,
            _ => return None,
        },
        _ => return None,
    })
}

/// What a brave under an order to build sets about, by the stage and
/// activity of the order: working on a building under way (see
/// `pop_render::sprites`).
fn at_work(world: &World, thing: &Thing) -> Option<u16> {
    let person = thing.person.as_ref()?;
    let Some(Order::Build(shape)) = person.order() else {
        return None;
    };
    if person.state != State::UNDER_ORDERS {
        return None;
    }
    match (person.stage, person.activity) {
        (2, 4)
            if world
                .things
                .get(shape)
                .and_then(|shape| shape.shape.as_ref())
                .is_some_and(|shape| shape.building.is_some()) =>
        {
            Some(BUILDING)
        }
        _ => None,
    }
}

/// The original's sound of building.
const BUILDING: u16 = 20;

/// What was seen last frame, to tell what is new.
#[derive(Default)]
struct Seen {
    level: Option<u16>,
    things: HashSet<ThingId>,
    working: HashSet<ThingId>,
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
) {
    // Taken without marking the world changed, which would have the
    // panels filled anew every frame.
    let played = std::mem::take(&mut world.bypass_change_detection().0.heard);
    let world = &world.0;
    // Everything of a level is new as it opens: none of it is heard.
    let quiet = seen.level != Some(world.info.number);
    seen.level = Some(world.info.number);
    let mut things = HashSet::new();
    let mut working = HashSet::new();
    for quiet in played.iter().filter(|played| played.stops) {
        if let Some(thing) = quiet.thing
            && let Some(&(sound, entity)) = sounding.get(&thing)
            && sound == quiet.sound
        {
            sounding.remove(&thing);
            commands.entity(entity).try_despawn();
        }
    }
    let mut heard: Vec<(u16, Option<WorldPos>, u32, Option<(ThingId, bool)>)> = played
        .iter()
        .filter(|played| !played.stops)
        .enumerate()
        .map(|(i, played)| {
            (
                match played.voice {
                    Some(tribe) if tribe != crate::orders::player() => {
                        played.sound + pop_world::VOICED_FOR_OTHERS
                    }
                    _ => played.sound,
                },
                played.at,
                world.tick as u32 ^ i as u32,
                played.thing.map(|thing| (thing, played.unless_sounding)),
            )
        })
        .collect();
    let guessed = |sound: u16, thing: &Thing| (sound, Some(thing.pos), thing.id.0, None);
    for thing in world.things().filter(|thing| !thing.dormant) {
        things.insert(thing.id);
        if !seen.things.contains(&thing.id)
            && let Some(sound) = on_appearing(thing)
        {
            heard.push(guessed(sound, thing));
        }
        if let Some(sound) = at_work(world, thing) {
            working.insert(thing.id);
            if !seen.working.contains(&thing.id) {
                heard.push(guessed(sound, thing));
            }
        }
    }
    *seen = Seen {
        level: seen.level,
        things,
        working,
    };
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
