//! A line of text saying where you are and how to get around.

use bevy::prelude::*;
use bevy::text::FontSize;
use pop_render::GameWorld;

use crate::levels::Ending;

/// Whether the overlay starts visible.
#[derive(Resource)]
pub struct HudVisible(pub bool);

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_hud).add_systems(
            Update,
            (
                toggle_hud,
                toggle_markers,
                describe_level.run_if(resource_changed::<GameWorld>),
            ),
        );
    }
}

#[derive(Component)]
struct HudText;

fn spawn_hud(mut commands: Commands, visible: Res<HudVisible>) {
    commands.spawn((
        HudText,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(15.0),
            ..default()
        },
        TextColor(Color::srgba(1.0, 1.0, 1.0, 0.85)),
        TextShadow::default(),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(14.0),
            bottom: Val::Px(10.0),
            ..default()
        },
        if visible.0 {
            Visibility::Visible
        } else {
            Visibility::Hidden
        },
    ));
}

fn describe_level(world: Res<GameWorld>, mut text: Query<&mut Text, With<HudText>>) {
    let info = &world.0.info;
    let ending = match Ending::of(&world.0) {
        Some(Ending::Won) => "Won! The next level opens shortly.\n",
        Some(Ending::Lost) => "Your tribe is beaten. The level begins again shortly.\n",
        None => "",
    };
    for mut text in &mut text {
        text.0 = format!(
            "{ending}Level {}  ·  landscape {}  ·  {} tribes\nWASD move   Q/E turn   R/F tilt   wheel zoom   PgUp/PgDn level   B/T/Esc build   U/Y let out of a vehicle/building   I pick those in it   O pick one   [Ctrl+]1-5 group   [Ctrl+]Alt+1-4 view   G dry a swamp   [ ] lower/raise land   V towers call to arms   F5/F9 save/load   H hide",
            info.number,
            char::from_digit(info.land_style as u32, 36).unwrap_or('?'),
            info.num_players,
        );
    }
}

/// F3 marks triggers and discoveries, or stops marking them.
fn toggle_markers(
    keys: Res<ButtonInput<KeyCode>>,
    mut markers: ResMut<pop_render::effects::ShowMarkers>,
) {
    if keys.just_pressed(KeyCode::F3) {
        markers.0 = !markers.0;
    }
}

fn toggle_hud(keys: Res<ButtonInput<KeyCode>>, mut hud: Query<&mut Visibility, With<HudText>>) {
    if keys.just_pressed(KeyCode::KeyH) {
        for mut visibility in &mut hud {
            visibility.toggle_visible_hidden();
        }
    }
}
