//! The end of a level: whether it was completed, and what was done in it,
//! under the original's own words for them (the language file's). The
//! original draws this on a panel of its own, with the spells and
//! buildings vaults gave; neither is ours.

use bevy::prelude::*;
use pop_render::GameWorld;
use pop_world::{World, tally};

use crate::levels::Ending;
use crate::told::GameTexts;

pub struct EndingPlugin;

impl Plugin for EndingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn)
            .add_systems(Update, show);
    }
}

/// The texts, by number: the two headings, what to do next, the lines'
/// labels and the two a level's status can be.
const COMPLETE: u16 = 248;
const FAILED_HEADING: u16 = 249;
const PRESS_SPACE: u16 = 250;
const LEVEL_STATUS: u16 = 735;
const COMPLETED: u16 = 736;
const FAILED: u16 = 737;
const TIME_TAKEN: u16 = 740;

/// The counts shown, each with the number of its label, in the
/// original's order (`0x5add30`).
const COUNTS: [(u16, usize); 10] = [
    (741, tally::FIGHTS_WON),
    (742, tally::FIGHTS_LOST),
    (743, tally::TRIBES_DESTROYED),
    (744, tally::FOLLOWERS_KILLED),
    (745, tally::BUILDINGS_RAZED),
    (746, tally::SHAMAN_KILLS),
    (747, tally::FOLLOWERS_LOST),
    (748, tally::BUILDINGS_LOST),
    (749, tally::SHAMAN_DEATHS),
    (750, tally::VAULTS_RAIDED),
];

#[derive(Component)]
struct Screen;

fn spawn(mut commands: Commands) {
    commands.spawn((
        Screen,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(20.0),
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.92, 0.6)),
        TextLayout::justify(Justify::Center),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Percent(18.0),
            left: Val::Percent(28.0),
            width: Val::Percent(44.0),
            padding: UiRect::all(Val::Px(18.0)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.8)),
        Visibility::Hidden,
    ));
}

fn show(
    world: Res<GameWorld>,
    texts: Option<Res<GameTexts>>,
    mut screen: Query<(&mut Text, &mut Visibility), With<Screen>>,
    mut shown: Local<Option<Ending>>,
) {
    let ending = Ending::of(&world.0);
    if ending == *shown {
        return;
    }
    *shown = ending;
    for (mut text, mut visibility) in &mut screen {
        match (ending, texts.as_deref()) {
            (Some(ending), Some(texts)) => {
                text.0 = summary(&world.0, ending, texts);
                *visibility = Visibility::Visible;
            }
            _ => *visibility = Visibility::Hidden,
        }
    }
}

/// What the screen says of a level that has ended, as it was then.
fn summary(world: &World, ending: Ending, texts: &GameTexts) -> String {
    let text = |number: u16| texts.0.get(number).unwrap_or_default();
    let (heading, status) = match ending {
        Ending::Won => (COMPLETE, COMPLETED),
        Ending::Lost => (FAILED_HEADING, FAILED),
    };
    let seconds = world.tick / pop_sim::TICKS_PER_SECOND as u64;
    let mut lines = vec![
        text(heading).to_string(),
        String::new(),
        format!("{}: {}", text(LEVEL_STATUS), text(status)),
        format!(
            "{}: {}:{:02}",
            text(TIME_TAKEN),
            seconds / 60,
            seconds % 60
        ),
    ];
    let tallies = &world.tallies[crate::orders::player().index()];
    lines.extend(
        COUNTS
            .iter()
            .map(|&(label, count)| format!("{}: {}", text(label), tallies[count])),
    );
    lines.push(String::new());
    lines.push(text(PRESS_SPACE).to_string());
    lines.join("\n")
}
