//! A map of the whole world in a corner: the land by its height, the sea,
//! everyone's people and buildings in their tribe's colours, and where
//! the camera looks, which is kept in the middle as the world wraps round.
//! A click on it looks there. H hides it with the rest of the overlay.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use pop_render::{GameWorld, ViewFocus};
use pop_world::{MAP_SIZE, ThingClass};

use crate::laying::colour_of;

/// Pixels of the map to a cell.
const SCALE: usize = 2;
const SIDE: usize = MAP_SIZE * SCALE;
/// How large it is drawn, in pixels of the window.
const SHOWN: f32 = 256.0;
/// Frames between redrawing it.
const EVERY: u32 = 6;

pub struct MinimapPlugin;

impl Plugin for MinimapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OverMinimap>()
            .add_systems(Startup, spawn_minimap)
            .add_systems(
                Update,
                (
                    draw_minimap,
                    look_there.before(crate::orders::point_and_click),
                    toggle_minimap,
                ),
            );
    }
}

/// The map's node.
#[derive(Component)]
struct Minimap;

/// Whether the pointer is over the map, so a click there is for it.
#[derive(Resource, Default)]
pub(crate) struct OverMinimap(pub bool);

#[derive(Resource)]
struct MinimapImage(Handle<Image>);

fn spawn_minimap(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    visible: Res<crate::hud::HudVisible>,
) {
    let image = images.add(Image::new_fill(
        Extent3d {
            width: SIDE as u32,
            height: SIDE as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    ));
    commands.spawn((
        Minimap,
        ImageNode::new(image.clone()),
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(12.0),
            top: Val::Px(12.0),
            width: Val::Px(SHOWN),
            height: Val::Px(SHOWN),
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.5)),
        if visible.0 {
            Visibility::Visible
        } else {
            Visibility::Hidden
        },
    ));
    commands.insert_resource(MinimapImage(image));
}

/// The colour of the ground at a height: sea below 0, then from low green
/// to high brown.
fn ground(height: u16) -> [u8; 4] {
    if height == 0 {
        return [24, 52, 96, 255];
    }
    let high = (height as f32 / 1024.0).min(1.0);
    let mix = |low: f32, top: f32| ((low + (top - low) * high) * 255.0) as u8;
    [mix(0.30, 0.55), mix(0.45, 0.42), mix(0.18, 0.28), 255]
}

fn draw_minimap(
    world: Res<GameWorld>,
    focus: Option<Res<ViewFocus>>,
    map: Res<MinimapImage>,
    mut images: ResMut<Assets<Image>>,
    mut frame: Local<u32>,
) {
    *frame += 1;
    if *frame % EVERY != 1 {
        return;
    }
    let Some(mut image) = images.get_mut(&map.0) else {
        return;
    };
    let Some(data) = image.data.as_mut() else {
        return;
    };
    // The pixel of the world's that comes to the map's corner.
    let middle = focus.as_ref().map_or(Vec2::ZERO, |focus| focus.cells);
    let corner = |cells: f32| {
        ((cells * SCALE as f32) as i64 - SIDE as i64 / 2).rem_euclid(SIDE as i64) as usize
    };
    let (cx, cz) = (corner(middle.x), corner(middle.y));
    // Puts a pixel of the world's on the map.
    let mut put = |x: usize, z: usize, rgba: [u8; 4]| {
        let (x, z) = ((x + SIDE - cx) % SIDE, (z + SIDE - cz) % SIDE);
        let at = (z * SIDE + x) * 4;
        data[at..at + 4].copy_from_slice(&rgba);
    };
    let land = &world.0.land;
    for z in 0..SIDE {
        for x in 0..SIDE {
            let height = land.height((x / SCALE) as i32, (z / SCALE) as i32);
            put(x, z, ground(height));
        }
    }
    for thing in world.0.things().filter(|thing| !thing.dormant) {
        let size = match thing.class {
            ThingClass::Person(_) => 2,
            ThingClass::Building(_) => 3,
            _ => continue,
        };
        let colour = colour_of(thing.tribe).to_srgba().to_u8_array();
        let (x, z) = (
            thing.pos.x as usize * SIDE / 0x10000,
            thing.pos.z as usize * SIDE / 0x10000,
        );
        for dz in 0..size {
            for dx in 0..size {
                put(x + dx + SIDE - size / 2, z + dz + SIDE - size / 2, colour);
            }
        }
    }
    let (x, z) = (cx + SIDE / 2, cz + SIDE / 2);
    for d in 0..7 {
        for (dx, dz) in [(d, 0), (d, 6), (0, d), (6, d)] {
            put(x + dx + SIDE - 3, z + dz + SIDE - 3, [255, 255, 255, 255]);
        }
    }
}

/// A click on the map has the camera look at the place under the
/// pointer.
fn look_there(
    window: Single<&Window>,
    map: Single<(&ComputedNode, &UiGlobalTransform, &Visibility), With<Minimap>>,
    buttons: Res<ButtonInput<MouseButton>>,
    focus: Option<ResMut<ViewFocus>>,
    mut over: ResMut<OverMinimap>,
) {
    let (node, transform, visibility) = *map;
    let scale = node.inverse_scale_factor();
    let middle = transform.translation * scale;
    let size = node.size() * scale;
    let across = window
        .cursor_position()
        .map(|pointer| (pointer - (middle - size / 2.0)) / size)
        .filter(|across| across.cmpge(Vec2::ZERO).all() && across.cmplt(Vec2::ONE).all());
    over.0 = across.is_some() && *visibility != Visibility::Hidden;
    let across = across.filter(|_| over.0);
    if let (Some(across), Some(mut focus)) = (across, focus)
        && buttons.just_pressed(MouseButton::Left)
    {
        let cells = focus.cells + (across - 0.5) * MAP_SIZE as f32;
        focus.cells = cells.rem_euclid(Vec2::splat(MAP_SIZE as f32));
    }
}

fn toggle_minimap(
    keys: Res<ButtonInput<KeyCode>>,
    mut map: Single<&mut Visibility, With<Minimap>>,
) {
    if keys.just_pressed(KeyCode::KeyH) {
        map.toggle_visible_hidden();
    }
}
