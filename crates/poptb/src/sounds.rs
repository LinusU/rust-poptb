//! Sounds, from the game's bank of samples (`Sound/soundd2.sdt`).
//!
//! The original plays a sound by a number of its own from deep inside the
//! simulation; which sample each number stands for is not known yet. So
//! the front end plays the samples by name for what it sees happen: a
//! spell's effect or a shot as it appears, a brave starting to chop a
//! tree or to work on a building, a building catching fire. Each is as
//! loud as it is near where the camera looks, and not heard far off.

use std::collections::{HashMap, HashSet};
use std::num::NonZero;

use bevy::audio::{AddAudioSource, Decodable, Volume};
use bevy::prelude::*;
use pop_assets::sound::SoundBank;
use pop_render::{GameFiles, GameWorld, ViewFocus};
use pop_world::thing::{effect, shot};
use pop_world::{Order, State, Thing, ThingClass, ThingId, World};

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

/// The samples, by their names in lower case.
#[derive(Resource, Default)]
struct Library(HashMap<String, Handle<Pcm>>);

impl Library {
    /// One of the samples named, chosen by a number.
    fn pick(&self, names: &[&str], choice: u32) -> Option<Handle<Pcm>> {
        let found: Vec<_> = names.iter().filter_map(|name| self.0.get(*name)).collect();
        (!found.is_empty()).then(|| found[choice as usize % found.len()].clone())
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
        library.0.insert(sound.name.to_lowercase(), handle);
    }
}

/// The samples for a thing as it appears.
fn on_appearing(thing: &Thing) -> &'static [&'static str] {
    match thing.class {
        ThingClass::Marker(8, shot::BLAST) => &["blast", "blast2", "blast3", "blast4", "blast5"],
        ThingClass::Marker(8, shot::CINDER | shot::BOMB) => &[
            "volbrst1", "volbrst2", "volbrst3", "volbrst4", "volbrst5", "volbrst6",
        ],
        ThingClass::Marker(7, model) => match model {
            effect::BURST | effect::FLASH => &["blastexp", "blastexp2", "blastexp3", "blastexp4"],
            effect::IMPACT => &["fireexp"],
            effect::STRIKE => &["lghtng", "lghtng2"],
            effect::WHIRLWIND => &["wind_01", "wind_02", "wind_03", "wind_04"],
            effect::SWARM => &["swarm_01", "swarm_02", "swarm_03", "swarm_04"],
            effect::FIRESTORM => &["skyfire"],
            effect::QUAKE => &["quake"],
            effect::VOLCANO => &["volstart"],
            effect::EROSION => &["erode"],
            effect::SWAMP => &[
                "swamp01", "swamp02", "swamp03", "swamp04", "swamp05", "swamp06",
            ],
            effect::INVISIBILITY => &["invis"],
            effect::HYPNOTISE => &["hypno"],
            effect::CONVERT => &["convert"],
            effect::BRIDGE => &["l_bridge"],
            effect::FLATTENING => &["landb2"],
            effect::SHIELD => &["shield"],
            effect::ANGEL => &["angelfall"],
            effect::GHOST_ARMY => &["ghost"],
            effect::SPLASH => &["w_wtr01", "w_wtr02", "w_wtr03"],
            _ => &[],
        },
        _ => &[],
    }
}

/// What a brave under an order to build sets about, by the stage and
/// activity of the order: cutting a tree, or working on a building under
/// way (see `pop_render::sprites`).
fn at_work(world: &World, thing: &Thing) -> Option<&'static [&'static str]> {
    let person = thing.person.as_ref()?;
    let Some(Order::Build(shape)) = person.order() else {
        return None;
    };
    if person.state != State::UNDER_ORDERS {
        return None;
    }
    match (person.stage, person.activity) {
        (7, 4) if person.wood == 0 => Some(&["chop1", "chop2", "chop3", "chop4", "chop5"]),
        (2, 4)
            if world
                .things
                .get(shape)
                .and_then(|shape| shape.shape.as_ref())
                .is_some_and(|shape| shape.building.is_some()) =>
        {
            Some(&["build1", "build2", "build3", "build4", "build5"])
        }
        _ => None,
    }
}

/// What was seen last frame, to tell what is new.
#[derive(Default)]
struct Seen {
    level: Option<u16>,
    things: HashSet<ThingId>,
    working: HashSet<ThingId>,
    burning: HashSet<ThingId>,
}

fn play_what_happens(
    mut commands: Commands,
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    library: Res<Library>,
    mut seen: Local<Seen>,
) {
    let world = &world.0;
    // Everything of a level is new as it opens: none of it is heard.
    let quiet = seen.level != Some(world.info.number);
    seen.level = Some(world.info.number);
    let mut things = HashSet::new();
    let mut working = HashSet::new();
    let mut burning = HashSet::new();
    let mut heard: Vec<(&[&str], &Thing)> = Vec::new();
    for thing in world.things().filter(|thing| !thing.dormant) {
        things.insert(thing.id);
        if !seen.things.contains(&thing.id) {
            heard.push((on_appearing(thing), thing));
        }
        if let Some(names) = at_work(world, thing) {
            working.insert(thing.id);
            if !seen.working.contains(&thing.id) {
                heard.push((names, thing));
            }
        }
        if thing
            .building
            .is_some_and(|building| building.burning.is_some())
        {
            burning.insert(thing.id);
            if !seen.burning.contains(&thing.id) {
                heard.push((
                    &["bldg_fire01", "bldg_fire02", "bldg_fire03", "bldg_fire04"],
                    thing,
                ));
            }
        }
    }
    *seen = Seen {
        level: seen.level,
        things,
        working,
        burning,
    };
    if quiet {
        return;
    }
    for (names, thing) in heard {
        if names.is_empty() {
            continue;
        }
        let loudness = 1.0 - distance(focus.cells, thing) / HEARD_WITHIN;
        if loudness <= 0.0 {
            continue;
        }
        let choice = thing.id.0.wrapping_mul(0x9E37_79B1) >> 16;
        if let Some(sample) = library.pick(names, choice) {
            commands.spawn((
                AudioPlayer(sample),
                PlaybackSettings::DESPAWN.with_volume(Volume::Linear(loudness)),
            ));
        }
    }
}

/// Cells from where the camera looks to a thing, the short way round the
/// world each way.
fn distance(cells: Vec2, thing: &Thing) -> f32 {
    let at = pop_render::globe::cells_of(thing.pos);
    let apart = |a: f32, b: f32| {
        let d = (a - b).rem_euclid(128.0);
        d.min(128.0 - d)
    };
    Vec2::new(apart(cells.x, at.x), apart(cells.y, at.y)).length()
}
