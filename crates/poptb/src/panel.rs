//! The building panel: a button for each building the player's tribe may
//! build. A click on one lays it out (as B does), and again puts it away.

use bevy::prelude::*;
use bevy::text::FontSize;
use pop_render::GameWorld;
use pop_world::BuildingKind;

use crate::hud::HudVisible;
use crate::laying::{Laying, may_build};
use crate::overlay::{TakesClicks, across};

pub struct PanelPlugin;

impl Plugin for PanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_panel).add_systems(
            Update,
            (
                fill_panel.run_if(resource_changed::<GameWorld>),
                press_panel,
                shade_panel,
                toggle_panel,
            ),
        );
    }
}

#[derive(Component)]
struct Panel;

/// A button, for laying out a kind of building.
#[derive(Component)]
struct Button(BuildingKind);

const IDLE: Color = Color::srgba(0.08, 0.08, 0.1, 0.7);
const CHOSEN: Color = Color::srgba(0.45, 0.38, 0.1, 0.85);

fn spawn_panel(mut commands: Commands, visible: Res<HudVisible>) {
    commands.spawn((
        Panel,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(12.0),
            top: Val::Px(12.0),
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

pub(crate) fn name(kind: BuildingKind) -> &'static str {
    match kind {
        BuildingKind::SmallHut => "Hut",
        BuildingKind::MediumHut => "Medium hut",
        BuildingKind::LargeHut => "Large hut",
        BuildingKind::GuardTower => "Guard tower",
        BuildingKind::Temple => "Temple",
        BuildingKind::SpyTrainer => "Spy training hut",
        BuildingKind::WarriorTrainer => "Warrior training hut",
        BuildingKind::FirewarriorTrainer => "Firewarrior training hut",
        BuildingKind::BoatHut => "Boat hut",
        BuildingKind::BalloonHut => "Balloon hut",
        BuildingKind::VaultOfKnowledge => "Vault of knowledge",
        BuildingKind::Prison => "Prison",
    }
}

/// Makes the buttons again when what the tribe may build has changed.
fn fill_panel(
    mut commands: Commands,
    world: Res<GameWorld>,
    panel: Single<Entity, With<Panel>>,
    mut shown: Local<Option<Vec<BuildingKind>>>,
) {
    let kinds = may_build(&world.0);
    if shown.as_ref() == Some(&kinds) {
        return;
    }
    commands.entity(*panel).despawn_children();
    commands.entity(*panel).with_children(|panel| {
        for &kind in &kinds {
            panel
                .spawn((
                    Button(kind),
                    TakesClicks,
                    Node {
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
                        ..default()
                    },
                    BackgroundColor(IDLE),
                ))
                .with_child((
                    Text::new(name(kind)),
                    TextFont {
                        font_size: FontSize::Px(14.0),
                        ..default()
                    },
                    TextColor(Color::srgba(1.0, 1.0, 1.0, 0.9)),
                ));
        }
    });
    *shown = Some(kinds);
}

fn press_panel(
    window: Single<&Window>,
    mouse: Res<ButtonInput<MouseButton>>,
    buttons: Query<(
        &Button,
        &ComputedNode,
        &UiGlobalTransform,
        &InheritedVisibility,
    )>,
    mut laying: ResMut<Laying>,
    mut interface: Option<ResMut<crate::sounds::Interface>>,
) {
    let Some(pointer) = window.cursor_position() else {
        return;
    };
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let pressed = buttons.iter().find(|(_, node, transform, visible)| {
        visible.get() && across(pointer, node, transform).is_some()
    });
    if let Some((Button(kind), ..)) = pressed {
        // The panel clicks as the original's does (`0x4aab80`).
        if let Some(interface) = interface.as_mut() {
            interface.0.push((crate::sounds::ORDERED, None));
        }
        laying.0 = match laying.0 {
            Some((laid, _)) if laid == *kind => None,
            Some((_, facing)) => Some((*kind, facing)),
            None => Some((*kind, 0)),
        };
    }
}

/// The button of the building being laid out stands out.
fn shade_panel(laying: Res<Laying>, mut buttons: Query<(&Button, &mut BackgroundColor)>) {
    for (Button(kind), mut colour) in &mut buttons {
        let chosen = laying.0.is_some_and(|(laid, _)| laid == *kind);
        colour.0 = if chosen { CHOSEN } else { IDLE };
    }
}

fn toggle_panel(keys: Res<ButtonInput<KeyCode>>, mut panel: Single<&mut Visibility, With<Panel>>) {
    if keys.just_pressed(KeyCode::KeyH) {
        panel.toggle_visible_hidden();
    }
}
