//! Laying out a building with the mouse.
//!
//! B picks the next building the player's tribe may build (and after the
//! last, none), as does a button of the panel (`crate::panel`), T turns it a quarter, Escape puts it away. While one is
//! picked the cells it would cover follow the pointer, green where it may
//! stand and red where it may not, and a click lays it out there for the
//! people picked to build. Shapes laid out and not yet begun are outlined
//! in their tribe's colour.

use bevy::prelude::*;
use pop_render::land_field::RenderLand;
use pop_render::{GameWorld, ViewFocus};
use pop_sim::Command;
use pop_world::{BuildingKind, ThingClass, Tribe, World};

use crate::game::Orders;
use crate::orders::{ground_under, player, point_and_click, world_pos};

/// The building being laid out, and the way it faces.
#[derive(Resource, Default, Clone, Copy)]
pub struct Laying(pub Option<(BuildingKind, u8)>);

pub struct LayingPlugin;

impl Plugin for LayingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Laying>().add_systems(
            Update,
            (pick, lay_out.after(point_and_click), draw_shapes)
                .run_if(resource_exists::<RenderLand>),
        );
    }
}

/// The buildings a tribe may build, in the original's order. Medium and
/// large huts are left out, as small ones grow into them, and so are a
/// vault of knowledge and a prison, which a level may allow but nobody
/// builds.
pub(crate) fn may_build(world: &World) -> Vec<BuildingKind> {
    let state = &world.tribes[player().index()];
    let allowed = state.buildings | state.buildings_once;
    (1..32)
        .filter(|number| allowed & (1 << number) != 0)
        .filter_map(BuildingKind::from_number)
        .filter(|kind| {
            !matches!(
                kind,
                BuildingKind::MediumHut
                    | BuildingKind::LargeHut
                    | BuildingKind::VaultOfKnowledge
                    | BuildingKind::Prison
            )
        })
        .collect()
}

fn pick(keys: Res<ButtonInput<KeyCode>>, world: Res<GameWorld>, mut laying: ResMut<Laying>) {
    if keys.just_pressed(KeyCode::Escape) {
        laying.0 = None;
    }
    if keys.just_pressed(KeyCode::KeyB) {
        let kinds = may_build(&world.0);
        let next = match laying.0 {
            None => kinds.first(),
            Some((kind, _)) => kinds.iter().skip_while(|k| **k != kind).nth(1),
        };
        let facing = laying.0.map_or(0, |(_, facing)| facing);
        laying.0 = next.map(|kind| (*kind, facing));
    }
    if keys.just_pressed(KeyCode::KeyT)
        && let Some((_, facing)) = &mut laying.0
    {
        *facing = (*facing + 1) & 3;
    }
}

#[allow(clippy::too_many_arguments)]
fn lay_out(
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>,
    buttons: Res<ButtonInput<MouseButton>>,
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    land: Res<RenderLand>,
    over_overlay: Res<crate::overlay::OverOverlay>,
    mut laying: ResMut<Laying>,
    mut orders: ResMut<Orders>,
    mut gizmos: Gizmos,
) {
    let Some((kind, facing)) = laying.0 else {
        return;
    };
    if over_overlay.0 {
        return;
    }
    let (camera, camera_transform) = *camera;
    let Some(cells) = window
        .cursor_position()
        .and_then(|pointer| camera.viewport_to_world(camera_transform, pointer).ok())
        .and_then(|ray| ground_under(ray, &focus, &land))
    else {
        return;
    };
    // The half cell under the pointer.
    let pos = world_pos(cells);
    let at = ((pos.x >> 8) as u8, (pos.z >> 8) as u8);
    let fits = pop_sim::build::may_stand(&world.0, player(), kind, facing, at);
    let colour = if fits {
        Color::srgb(0.4, 1.0, 0.4)
    } else {
        Color::srgb(1.0, 0.3, 0.3)
    };
    for cell in pop_sim::build::would_cover(&world.0, kind, facing, at) {
        outline(&mut gizmos, &focus, &land, cell, colour);
    }
    if buttons.just_pressed(MouseButton::Left) && fits {
        orders.0.push(Command::Build {
            tribe: player(),
            kind,
            facing,
            at,
        });
        laying.0 = None;
    }
}

/// Draws a square just inside a cell, on the land.
fn outline(
    gizmos: &mut Gizmos,
    focus: &ViewFocus,
    land: &RenderLand,
    (x, z): (i32, i32),
    colour: Color,
) {
    let corner = |dx: f32, dz: f32| {
        let cells = Vec2::new(x as f32 + dx, z as f32 + dz);
        focus.place(cells, land.height_at(cells).max(0.0) + 0.02).0
    };
    let (inset, far) = (0.06, 0.94);
    gizmos.linestrip(
        [
            corner(inset, inset),
            corner(far, inset),
            corner(far, far),
            corner(inset, far),
            corner(inset, inset),
        ],
        colour,
    );
}

/// A tribe's colour, for marks on the land.
pub(crate) fn colour_of(tribe: Option<Tribe>) -> Color {
    match tribe {
        Some(Tribe::Blue) => Color::srgb(0.3, 0.5, 1.0),
        Some(Tribe::Red) => Color::srgb(1.0, 0.25, 0.2),
        Some(Tribe::Yellow) => Color::srgb(1.0, 0.9, 0.2),
        Some(Tribe::Green) => Color::srgb(0.3, 0.9, 0.3),
        None => Color::WHITE,
    }
}

/// Outlines the cells of every shape whose building is not yet begun.
fn draw_shapes(
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    land: Res<RenderLand>,
    mut gizmos: Gizmos,
) {
    for thing in world.0.things() {
        let (ThingClass::Shape, Some(shape)) = (thing.class, &thing.shape) else {
            continue;
        };
        if shape.building.is_some() {
            continue;
        }
        let colour = colour_of(thing.tribe);
        for cell in pop_sim::build::covered(&world.0, shape) {
            outline(&mut gizmos, &focus, &land, cell, colour);
        }
    }
}
