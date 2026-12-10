//! What a level's script does with the player's camera: puts it at a
//! place (`0x53`), holds the player off (`0x54`, `0x55`) and flies it
//! about (`0xb1` to `0xba`), as at a level's start. A flight is moves,
//! turns and zooms, each from a time on over a time, in tenths of a
//! second, the three going on side by side. Where the script allows it,
//! Space or Escape goes straight to where the flight ends.
//!
//! The original eases each in and out by its own rule, scales the times by
//! the rate it draws at and blends two views of its own to zoom: here
//! they are eased smoothly and a zoom moves the camera out or in, a
//! positive one taken to be out. A box of help during a flight (`0xb9`)
//! has the original's text about the head or the building there, shown
//! across the foot of the screen; the original's box is not copied.

use bevy::prelude::*;
use bevy::text::FontSize;
use pop_assets::Texts;
use pop_render::globe::WORLD_CELLS;
use pop_render::{GameFiles, GameWorld, ViewFocus};
use pop_world::{Show, ThingClass, Tribe, World, WorldPos};

use crate::camera::OrbitCamera;

/// How many turns old what the script said may be and still be done: a
/// game loaded or run ahead says much at once, of times gone by.
const STILL_NEW: u64 = 24;
/// A zoom of 100 moves the camera this much of its distance.
const ZOOM_REACH: f32 = 0.6;

pub struct FlybyPlugin;

impl Plugin for FlybyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Flight>()
            .add_systems(Startup, spawn_help)
            .add_systems(Update, (fly, show_help).chain());
    }
}

/// The flight under way or being put together, and whether the player is
/// held off.
#[derive(Resource, Default)]
pub struct Flight {
    held: bool,
    flying: bool,
    skippable: bool,
    clock: f32,
    legs: Vec<Leg>,
    helps: Vec<Help>,
    end: Option<(Vec2, f32, i8)>,
    /// The player's own distance, which zooms are taken from.
    distance: f32,
    /// The level and the turn last seen, to tell a level opening anew.
    seen: (u16, u64),
}

impl Flight {
    /// Whether the camera and the player's orders are out of their hands.
    pub fn busy(&self) -> bool {
        self.held || self.flying
    }
}

/// Whether the player may steer.
pub fn free(flight: Option<Res<Flight>>) -> bool {
    flight.is_none_or(|flight| !flight.busy())
}

/// A box of help, about what is at a half cell, from a time on for a
/// time.
struct Help {
    x: u8,
    z: u8,
    head: bool,
    from: f32,
    over: f32,
}

#[derive(Resource)]
struct HelpTexts(Texts);

#[derive(Component)]
struct HelpBox;

#[derive(Clone, Copy)]
enum To {
    Place(Vec2),
    Facing(f32),
    Distance(i8),
}

struct Leg {
    from: f32,
    over: f32,
    to: To,
    /// Where it set out from, once it has.
    since: Option<(Vec2, f32)>,
    done: bool,
}

/// The place of a half cell, in cells.
fn place(x: u8, z: u8) -> Vec2 {
    Vec2::new((x & 0xfe) as f32 + 1.0, (z & 0xfe) as f32 + 1.0) / 2.0
}

/// The camera's turn that faces an angle of the game's (2048 to the turn,
/// from +z towards +x).
fn yaw(angle: i32) -> f32 {
    angle as f32 * std::f32::consts::TAU / 2048.0 + std::f32::consts::PI
}

fn distance(own: f32, percent: i8) -> f32 {
    own * (1.0 + percent as f32 / 100.0 * ZOOM_REACH)
}

/// The shortest way between two places of the world, which goes round.
fn way(from: Vec2, to: Vec2) -> Vec2 {
    let size = WORLD_CELLS;
    let short = |d: f32| (d + size / 2.0).rem_euclid(size) - size / 2.0;
    Vec2::new(short(to.x - from.x), short(to.y - from.y))
}

fn turn_between(from: f32, to: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (to - from + PI).rem_euclid(TAU) - PI
}

fn fly(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut world: ResMut<GameWorld>,
    mut flight: ResMut<Flight>,
    focus: Option<ResMut<ViewFocus>>,
    orbit: Option<ResMut<OrbitCamera>>,
) {
    let (Some(mut focus), Some(mut orbit)) = (focus, orbit) else {
        return;
    };
    let level = world.0.info.number;
    let turn = world.0.tick;
    if flight.seen.0 != level || turn < flight.seen.1 {
        *flight = Flight::default();
    }
    flight.seen = (level, turn);
    // Taken without marking the world changed, as what is told is.
    let shows = std::mem::take(&mut world.bypass_change_detection().0.shows);
    for (when, show) in shows {
        let leg = |from: u16, over: u16, to: To| Leg {
            from: from as f32 / 10.0,
            over: over as f32 / 10.0,
            to,
            since: None,
            done: false,
        };
        if let Show::Held(held) = show {
            flight.held = held;
            continue;
        }
        if turn.saturating_sub(when) > STILL_NEW {
            continue;
        }
        match show {
            Show::Held(_) => {}
            Show::Look { x, z, angle } => {
                focus.cells = place(x, z);
                orbit.yaw = yaw(angle);
            }
            Show::New => {
                flight.legs.clear();
                flight.helps.clear();
                flight.end = None;
                flight.skippable = false;
            }
            Show::Skippable(may) => flight.skippable = may,
            Show::Move { x, z, from, over } => {
                flight.legs.push(leg(from, over, To::Place(place(x, z))));
            }
            Show::Turn { angle, from, over } => {
                flight.legs.push(leg(from, over, To::Facing(yaw(angle))));
            }
            Show::Zoom {
                percent,
                from,
                over,
            } => flight.legs.push(leg(from, over, To::Distance(percent))),
            Show::Help {
                x,
                z,
                head,
                from,
                over,
            } => flight.helps.push(Help {
                x,
                z,
                head,
                from: from as f32 / 10.0,
                over: over as f32 / 10.0,
            }),
            Show::End {
                x,
                z,
                angle,
                percent,
            } => flight.end = Some((place(x, z), yaw(angle), percent)),
            Show::Start => {
                flight.flying = true;
                flight.clock = 0.0;
                flight.distance = orbit.distance;
            }
            Show::Stop => flight.flying = false,
        }
    }
    if !flight.flying {
        return;
    }
    if flight.skippable && keys.any_just_pressed([KeyCode::Space, KeyCode::Escape]) {
        if let Some((at, facing, percent)) = flight.end {
            focus.cells = at;
            orbit.yaw = facing;
            orbit.distance = distance(flight.distance, percent);
        }
        flight.flying = false;
        return;
    }
    flight.clock += time.delta_secs();
    let (clock, own) = (flight.clock, flight.distance);
    for leg in &mut flight.legs {
        if leg.done || clock < leg.from {
            continue;
        }
        let since = *leg.since.get_or_insert(match leg.to {
            To::Place(_) => (focus.cells, 0.0),
            To::Facing(_) => (Vec2::ZERO, orbit.yaw),
            To::Distance(_) => (Vec2::ZERO, orbit.distance),
        });
        let part = ((clock - leg.from) / leg.over.max(0.01)).min(1.0);
        let eased = part * part * (3.0 - 2.0 * part);
        match leg.to {
            To::Place(to) => focus.cells = since.0 + way(since.0, to) * eased,
            To::Facing(to) => orbit.yaw = since.1 + turn_between(since.1, to) * eased,
            To::Distance(percent) => {
                orbit.distance = since.1 + (distance(own, percent) - since.1) * eased;
            }
        }
        leg.done = part >= 1.0;
    }
    let helped = flight
        .helps
        .iter()
        .all(|help| clock >= help.from + help.over);
    if helped && flight.legs.iter().all(|leg| leg.done) {
        flight.flying = false;
    }
}

fn spawn_help(mut commands: Commands, files: Res<GameFiles>) {
    let texts = Texts::load(&files.0).unwrap_or_else(|e| {
        eprintln!("Could not read the game's texts: {e}");
        Texts::default()
    });
    commands.insert_resource(HelpTexts(texts));
    commands.spawn((
        HelpBox,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(18.0),
            ..default()
        },
        TextColor(Color::WHITE),
        TextLayout::justify(Justify::Center),
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(70.0),
            left: Val::Percent(25.0),
            width: Val::Percent(50.0),
            padding: UiRect::all(Val::Px(10.0)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.7)),
        Visibility::Hidden,
    ));
}

/// The number of the text about the head or the building at a half cell.
fn about(world: &World, help: &Help) -> Option<u16> {
    let (cx, cz) = (help.x >> 1, help.z >> 1);
    if help.head {
        // What the trigger under it is of says which (`0x4f0f90`).
        let kind = world
            .things
            .in_cell(cx as usize, cz as usize)
            .find_map(|id| world.things.get(id)?.trigger)
            .map(|trigger| trigger.kind);
        return Some(match kind? {
            3 => 0x379,
            5 => 899,
            _ => 0x378,
        });
    }
    let at = WorldPos::new((cx as u16) << 9 | 0x100, (cz as u16) << 9 | 0x100);
    // The nearest building about there.
    let (model, owner) = world
        .things
        .iter()
        .filter_map(|thing| match thing.class {
            ThingClass::Building(kind) => {
                let far = |a: u16, b: u16| (a.wrapping_sub(b) as i16 as i32).abs();
                let off = far(thing.pos.x, at.x).max(far(thing.pos.z, at.z));
                (off <= 3 * 512).then_some((off, kind, thing.tribe))
            }
            _ => None,
        })
        .min_by_key(|&(off, ..)| off)
        .map(|(_, kind, tribe)| (kind.number(), tribe))?;
    let texts = world.rules.building_help.get(model as usize)?;
    let theirs = owner != Some(Tribe::Blue) && texts[1] != 0;
    Some(texts[theirs as usize]).filter(|&text| text != 0)
}

fn show_help(
    flight: Res<Flight>,
    world: Res<GameWorld>,
    texts: Res<HelpTexts>,
    mut boxes: Query<(&mut Text, &mut Visibility), With<HelpBox>>,
) {
    let Ok((mut text, mut visibility)) = boxes.single_mut() else {
        return;
    };
    let said = flight
        .flying
        .then(|| {
            flight.helps.iter().find(|help| {
                flight.clock >= help.from && flight.clock < help.from + help.over
            })
        })
        .flatten()
        .and_then(|help| about(&world.0, help))
        .and_then(|number| texts.0.get(number));
    match said {
        Some(said) => {
            if text.0 != said {
                text.0 = said.to_string();
            }
            visibility.set_if_neq(Visibility::Visible);
        }
        None => {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}
