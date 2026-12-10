//! What the game tells the player (`0x499d90`), as the advisor saying the
//! spells charge too slowly: its text, from the language file, is shown
//! across the top of the screen for a while, one after another, and the
//! original's pop-up
//! sound (`0xe3`, `0x430bd0`) is heard. (The original shows it in a box
//! of its own interface, which is not built.)

use std::collections::VecDeque;

use bevy::prelude::*;
use bevy::text::FontSize;
use pop_assets::Texts;
use pop_render::{GameFiles, GameWorld};

/// The sound of something told popping up.
const POPS_UP: u16 = 0xe3;

/// How long, in seconds, what was told stays on the screen at least, and
/// how fast it is taken to be read.
const SHOWN_FOR: f32 = 8.0;
const CHARACTERS_A_SECOND: f32 = 15.0;
/// How many may wait to be shown.
const MOST_WAITING: usize = 4;

pub struct ToldPlugin;

impl Plugin for ToldPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<crate::sounds::Interface>()
            .add_systems(Startup, spawn_told)
            .add_systems(Update, show_told);
    }
}

#[derive(Resource)]
struct GameTexts(Texts);

#[derive(Component)]
struct Told {
    left: f32,
    /// What is still to be shown, the earliest first.
    waiting: VecDeque<u16>,
}

fn spawn_told(mut commands: Commands, files: Res<GameFiles>) {
    let texts = Texts::load(&files.0).unwrap_or_else(|e| {
        eprintln!("Could not read the game's texts: {e}");
        Texts::default()
    });
    commands.insert_resource(GameTexts(texts));
    commands.spawn((
        Told {
            left: 0.0,
            waiting: VecDeque::new(),
        },
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(18.0),
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.92, 0.6)),
        TextShadow::default(),
        TextLayout::justify(Justify::Center),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(16.0),
            left: Val::Percent(20.0),
            width: Val::Percent(60.0),
            ..default()
        },
        Visibility::Hidden,
    ));
}

fn show_told(
    mut world: ResMut<GameWorld>,
    texts: Option<Res<GameTexts>>,
    time: Res<Time>,
    mut interface: ResMut<crate::sounds::Interface>,
    mut told: Query<(&mut Told, &mut Text, &mut Visibility)>,
) {
    // Taken without marking the world changed, which would have the
    // panels filled anew every frame.
    let said = std::mem::take(&mut world.bypass_change_detection().0.told);
    let Ok((mut told, mut text, mut visibility)) = told.single_mut() else {
        return;
    };
    told.waiting.extend(said);
    // A game loaded or run ahead says much at once: only the latest of
    // it is still worth showing.
    while told.waiting.len() > MOST_WAITING {
        told.waiting.pop_front();
    }
    if told.left > 0.0 {
        told.left -= time.delta_secs();
        if told.left > 0.0 {
            return;
        }
        *visibility = Visibility::Hidden;
    }
    let Some(texts) = texts else {
        return;
    };
    while let Some(number) = told.waiting.pop_front() {
        let Some(said) = texts.0.get(number) else {
            continue;
        };
        text.0 = said.to_string();
        // Long enough to be read.
        told.left = (said.len() as f32 / CHARACTERS_A_SECOND).max(SHOWN_FOR);
        *visibility = Visibility::Visible;
        interface.0.push((POPS_UP, None));
        break;
    }
}
