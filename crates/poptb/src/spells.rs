//! The spell panel: a button for each spell the player's tribe has, with
//! its charges. A click on one with a charge picks it (again puts it
//! away), and a click on the land then has the shaman cast it there.

use bevy::prelude::*;
use bevy::text::FontSize;
use pop_render::land_field::RenderLand;
use pop_render::{GameWorld, ViewFocus};
use pop_sim::Command;
use pop_world::World;

use crate::game::Orders;
use crate::hud::HudVisible;
use crate::orders::{ScriptedClicks, ground_under, left_click, player, world_pos};
use crate::overlay::{OverOverlay, TakesClicks, across};

/// The spell picked to cast, by its model.
#[derive(Resource, Default, Clone, Copy)]
pub struct Casting(pub Option<u8>);

pub struct SpellsPlugin;

impl Plugin for SpellsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Casting>()
            .init_resource::<crate::sounds::Interface>()
            .add_systems(Startup, spawn_panel)
            .add_systems(
                Update,
                (
                    fill_panel.run_if(resource_changed::<GameWorld>),
                    // A click that picks a spell is not also where it is cast.
                    press_panel.after(cast),
                    shade_panel,
                    toggle_panel,
                    cast.run_if(resource_exists::<RenderLand>),
                ),
            );
    }
}

#[derive(Component)]
struct Panel;

/// A button, for a spell by its model.
#[derive(Component)]
struct Button(u8);

const IDLE: Color = Color::srgba(0.08, 0.08, 0.1, 0.7);
const EMPTY: Color = Color::srgba(0.08, 0.08, 0.1, 0.4);
const CHOSEN: Color = Color::srgba(0.1, 0.3, 0.5, 0.85);

/// The spells by model, as the original numbers them.
pub(crate) fn name(spell: u8) -> Option<&'static str> {
    Some(match spell {
        1 => "Burn",
        2 => "Blast",
        3 => "Lightning",
        4 => "Whirlwind",
        5 => "Swarm",
        6 => "Invisibility",
        7 => "Hypnotise",
        8 => "Firestorm",
        9 => "Ghost army",
        10 => "Erosion",
        11 => "Swamp",
        12 => "Land bridge",
        13 => "Angel of death",
        14 => "Earthquake",
        15 => "Flatten",
        16 => "Volcano",
        17 => "Convert",
        18 => "Armageddon",
        19 => "Shield",
        20 => "Bloodlust",
        21 => "Teleport",
        _ => return None,
    })
}

/// The spells the player's tribe has, with their charges.
fn spells(world: &World) -> Vec<(u8, u8)> {
    let state = &world.tribes[player().index()];
    (1..32u8)
        .filter(|&spell| state.spells & (1 << spell) != 0 && name(spell).is_some())
        .map(|spell| (spell, state.charges[spell as usize] & 0xf))
        .collect()
}

fn spawn_panel(mut commands: Commands, visible: Res<HudVisible>) {
    commands.spawn((
        Panel,
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(12.0),
            // Below the map.
            top: Val::Px(12.0 + crate::minimap::SHOWN + 10.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(3.0),
            ..default()
        },
        if visible.0 {
            Visibility::Visible
        } else {
            Visibility::Hidden
        },
    ));
}

/// Makes the buttons again when the spells or their charges have changed.
fn fill_panel(
    mut commands: Commands,
    world: Res<GameWorld>,
    panel: Single<Entity, With<Panel>>,
    mut shown: Local<Option<Vec<(u8, u8)>>>,
) {
    let spells = spells(&world.0);
    if shown.as_ref() == Some(&spells) {
        return;
    }
    commands.entity(*panel).despawn_children();
    commands.entity(*panel).with_children(|panel| {
        for &(spell, charges) in &spells {
            panel
                .spawn((
                    Button(spell),
                    TakesClicks,
                    Node {
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
                        ..default()
                    },
                    BackgroundColor(IDLE),
                ))
                .with_child((
                    Text::new(format!("{} {charges}", name(spell).unwrap_or_default())),
                    TextFont {
                        font_size: FontSize::Px(14.0),
                        ..default()
                    },
                    TextColor(Color::srgba(1.0, 1.0, 1.0, 0.9)),
                ));
        }
    });
    *shown = Some(spells);
}

fn press_panel(
    window: Single<&Window>,
    mouse: Res<ButtonInput<MouseButton>>,
    scripted: Res<ScriptedClicks>,
    frame: Res<bevy::diagnostic::FrameCount>,
    world: Res<GameWorld>,
    buttons: Query<(
        &Button,
        &ComputedNode,
        &UiGlobalTransform,
        &InheritedVisibility,
    )>,
    mut casting: ResMut<Casting>,
) {
    let Some(pointer) = left_click(&window, &mouse, &scripted, &frame) else {
        return;
    };
    let pressed = buttons.iter().find(|(_, node, transform, visible)| {
        visible.get() && across(pointer, node, transform).is_some()
    });
    if let Some((Button(spell), ..)) = pressed {
        let charged = world.0.tribes[player().index()].charges[*spell as usize] & 0xf > 0;
        casting.0 = match casting.0 {
            Some(picked) if picked == *spell => None,
            _ if charged => Some(*spell),
            picked => picked,
        };
    }
}

/// Shows which spell is picked, and those with no charge left dimmed.
fn shade_panel(
    world: Res<GameWorld>,
    casting: Res<Casting>,
    mut buttons: Query<(&Button, &mut BackgroundColor)>,
) {
    for (Button(spell), mut background) in &mut buttons {
        let charged = world.0.tribes[player().index()].charges[*spell as usize] & 0xf > 0;
        background.0 = if casting.0 == Some(*spell) {
            CHOSEN
        } else if charged {
            IDLE
        } else {
            EMPTY
        };
    }
}

/// Hidden with the rest of the overlay.
fn toggle_panel(visible: Res<HudVisible>, mut panel: Single<&mut Visibility, With<Panel>>) {
    if visible.is_changed() {
        **panel = if visible.0 {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
}

/// With a spell picked, a click on the land has the shaman cast it there
/// (once near enough, flag `0x80`); Escape or a right click puts it away.
/// With Ctrl held its effects are made there at once, without the shaman
/// (packet `0x84`, as the panel's action `0xc4` sends), cast from there
/// too. In the opening phase there is no shaman, and a plain click casts
/// at once, from the tribe's site. (That it is cast from there is ours:
/// what the original sends then is not known.)
#[allow(clippy::too_many_arguments)]
fn cast(
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    scripted: Res<ScriptedClicks>,
    frame: Res<bevy::diagnostic::FrameCount>,
    focus: Res<ViewFocus>,
    land: Res<RenderLand>,
    world: Res<GameWorld>,
    over_overlay: Res<OverOverlay>,
    mut casting: ResMut<Casting>,
    mut orders: ResMut<Orders>,
    mut interface: ResMut<crate::sounds::Interface>,
) {
    let Some(spell) = casting.0 else {
        return;
    };
    if keys.just_pressed(KeyCode::Escape) || buttons.just_pressed(MouseButton::Right) {
        casting.0 = None;
        return;
    }
    if over_overlay.0 {
        return;
    }
    let Some(pointer) = left_click(&window, &buttons, &scripted, &frame) else {
        return;
    };
    let (camera, camera_transform) = *camera;
    let Some(cells) = camera
        .viewport_to_world(camera_transform, pointer)
        .ok()
        .and_then(|ray| ground_under(ray, &focus, &land))
    else {
        return;
    };
    let at = world_pos(cells);
    // In the opening phase the spell comes from behind what the player
    // looks at, and no farther from its site than may be.
    let opening = world.0.opening.is_some();
    if opening && !pop_sim::opening::may_cast_at(&world.0, player(), spell & 0x7f, at) {
        return;
    }
    let opening = opening.then(|| pop_sim::opening::cast_from(&world.0, player()));
    orders.0.push(
        if let Some(from) = opening {
            Command::CastAtOnce {
                tribe: player(),
                spell: spell & 0x7f,
                from,
                to: at,
            }
        } else if keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight) {
            Command::CastAtOnce {
                tribe: player(),
                spell: spell & 0x7f,
                from: ((at.x >> 8) as u8, (at.z >> 8) as u8),
                to: at,
            }
        } else {
            Command::Cast {
                tribe: player(),
                spell: spell | 0x80,
                at,
            }
        },
    );
    interface.0.push((crate::sounds::ORDERED, None));
    casting.0 = None;
}
