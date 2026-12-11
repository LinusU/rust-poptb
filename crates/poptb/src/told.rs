//! What the game tells the player: the scripts' messages (`0x48eae0`)
//! and the advisor's (`0x499d90`), as the one saying the spells charge too
//! slowly. Each is a mark at the foot of the screen's right side, with the
//! original's pop-up sound (`0xe3`, `0x430bd0`), and its text, from the
//! language file, is read in a box across the top: a click on the mark
//! opens or shuts it, a click on the box shuts it, and a right click on the
//! mark throws it away. A script may have a message open of itself, or give
//! it a time. (The original's marks fall down the screen's side and its box
//! is of its own interface; neither is copied.)

use bevy::prelude::*;
use bevy::text::FontSize;
use pop_assets::Texts;
use pop_render::{GameFiles, GameWorld};

use crate::overlay::{TakesClicks, across};

/// The sound of something told popping up.
const POPS_UP: u16 = 0xe3;

/// How many the original keeps at once; the oldest makes room.
const MOST_KEPT: usize = 32;

const MARK: Color = Color::srgba(0.35, 0.28, 0.08, 0.85);
const MARK_OPEN: Color = Color::srgba(0.75, 0.6, 0.15, 0.95);

pub struct ToldPlugin;

impl Plugin for ToldPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<crate::sounds::Interface>()
            .init_resource::<Messages>()
            .add_systems(Startup, spawn_told)
            .add_systems(Update, (take_told, press_told, show_told).chain());
    }
}

#[derive(Resource)]
pub(crate) struct GameTexts(pub(crate) Texts);

struct Message {
    said: String,
    /// The turn it goes by itself, if it does.
    until: Option<u64>,
    /// It is to open of itself and has not yet.
    to_open: bool,
    /// It is thrown away as its box is shut.
    goes_shut: bool,
    mark: Entity,
}

#[derive(Resource, Default)]
struct Messages {
    kept: Vec<Message>,
    /// The mark of the one whose box is open, and of the one whose was.
    open: Option<Entity>,
    shown: Option<Entity>,
}

#[derive(Component)]
struct Marks;

#[derive(Component)]
struct Mark;

#[derive(Component)]
struct MessageBox;

fn spawn_told(mut commands: Commands, files: Res<GameFiles>) {
    let texts = Texts::load(&files.0).unwrap_or_else(|e| {
        eprintln!("Could not read the game's texts: {e}");
        Texts::default()
    });
    commands.insert_resource(GameTexts(texts));
    commands.spawn((
        Marks,
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(12.0),
            bottom: Val::Px(10.0),
            flex_direction: FlexDirection::ColumnReverse,
            flex_wrap: FlexWrap::WrapReverse,
            max_height: Val::Percent(40.0),
            row_gap: Val::Px(3.0),
            column_gap: Val::Px(3.0),
            ..default()
        },
    ));
    commands.spawn((
        MessageBox,
        TakesClicks,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(18.0),
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.92, 0.6)),
        TextLayout::justify(Justify::Center),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(16.0),
            left: Val::Percent(20.0),
            width: Val::Percent(60.0),
            padding: UiRect::all(Val::Px(10.0)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.7)),
        Visibility::Hidden,
    ));
}

/// Takes what the game has told, and lets go of what has had its time.
fn take_told(
    mut commands: Commands,
    mut world: ResMut<GameWorld>,
    texts: Option<Res<GameTexts>>,
    mut interface: ResMut<crate::sounds::Interface>,
    marks: Query<Entity, With<Marks>>,
    mut messages: ResMut<Messages>,
) {
    // Taken without marking the world changed, which would have the
    // panels filled anew every frame.
    let said = std::mem::take(&mut world.bypass_change_detection().0.told);
    let now = world.0.tick;
    let (Some(texts), Ok(marks)) = (texts, marks.single()) else {
        return;
    };
    for told in said {
        let Some(said) = texts.0.get(told.text) else {
            continue;
        };
        let mark = commands
            .spawn((
                Mark,
                TakesClicks,
                Node {
                    width: Val::Px(28.0),
                    height: Val::Px(28.0),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                BackgroundColor(MARK),
                ChildOf(marks),
            ))
            .with_child((
                Text::new("!"),
                TextFont {
                    font_size: FontSize::Px(18.0),
                    ..default()
                },
                TextColor(Color::WHITE),
            ))
            .id();
        messages.kept.push(Message {
            said: said.to_string(),
            until: (told.lasts != 0).then(|| now + told.lasts as u64),
            to_open: told.opens,
            goes_shut: told.goes_shut,
            mark,
        });
        interface.0.push((POPS_UP, None));
    }
    let mut over = messages.kept.len().saturating_sub(MOST_KEPT);
    messages.kept.retain(|message| {
        let gone = over > 0 || message.until.is_some_and(|until| now >= until);
        over = over.saturating_sub(1);
        if gone {
            commands.entity(message.mark).despawn();
        }
        !gone
    });
}

fn press_told(
    mut commands: Commands,
    window: Single<&Window>,
    mouse: Res<ButtonInput<MouseButton>>,
    marks: Query<(Entity, &ComputedNode, &UiGlobalTransform), With<Mark>>,
    boxes: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility), With<MessageBox>>,
    mut messages: ResMut<Messages>,
) {
    let Some(pointer) = window.cursor_position() else {
        return;
    };
    let opens = mouse.just_pressed(MouseButton::Left);
    let throws = mouse.just_pressed(MouseButton::Right);
    if !opens && !throws {
        return;
    }
    let pressed = marks
        .iter()
        .find(|(_, node, transform)| across(pointer, node, transform).is_some())
        .map(|(mark, ..)| mark);
    if let Some(mark) = pressed {
        if throws {
            messages.kept.retain(|message| message.mark != mark);
            commands.entity(mark).despawn();
        } else {
            messages.open = (messages.open != Some(mark)).then_some(mark);
        }
    } else if opens
        && boxes.iter().any(|(node, transform, visible)| {
            visible.get() && across(pointer, node, transform).is_some()
        })
    {
        messages.open = None;
    }
}

fn show_told(
    mut commands: Commands,
    mut messages: ResMut<Messages>,
    mut boxes: Query<(&mut Text, &mut Visibility), With<MessageBox>>,
    mut marks: Query<&mut BackgroundColor, With<Mark>>,
) {
    let Ok((mut text, mut visibility)) = boxes.single_mut() else {
        return;
    };
    if messages
        .open
        .is_some_and(|open| !messages.kept.iter().any(|message| message.mark == open))
    {
        messages.open = None;
    }
    // One that goes as it is shut, its box just shut for whatever
    // reason.
    if let Some(shut) = messages.shown
        && messages.open != Some(shut)
    {
        messages.kept.retain(|message| {
            let gone = message.mark == shut && message.goes_shut;
            if gone {
                commands.entity(message.mark).despawn();
            }
            !gone
        });
    }
    // One that opens of itself waits until the box is free.
    if messages.open.is_none()
        && let Some(next) = messages.kept.iter_mut().find(|message| message.to_open)
    {
        next.to_open = false;
        messages.open = Some(next.mark);
    }
    messages.shown = messages.open;
    for message in &messages.kept {
        if let Ok(mut colour) = marks.get_mut(message.mark) {
            let open = messages.open == Some(message.mark);
            colour.set_if_neq(BackgroundColor(if open { MARK_OPEN } else { MARK }));
        }
    }
    let open = messages
        .kept
        .iter()
        .find(|message| messages.open == Some(message.mark));
    match open {
        Some(message) => {
            if text.0 != message.said {
                text.0.clone_from(&message.said);
            }
            visibility.set_if_neq(Visibility::Visible);
        }
        None => {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}
