//! Laying out a building with the mouse.
//!
//! B picks the next building the player's tribe may build (and after the
//! last, none), as does a button of the panel (`crate::panel`), T turns it a quarter, Escape puts it away. While one is
//! picked the cells it would cover follow the pointer, marked as the
//! original marks them, red where it may not stand, and a click lays it
//! out there for the people picked to build. The player's own shapes laid
//! out and not yet begun are marked on the land too; other tribes' are
//! not (see `pop_render::plans`).

use bevy::prelude::*;
use pop_render::land_field::RenderLand;
use pop_render::plans::{Mark, Plans};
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
        app.init_resource::<Laying>()
            .init_resource::<crate::sounds::Interface>()
            .add_systems(
                Update,
                (
                    pick,
                    draw_shapes,
                    lay_out.after(point_and_click).after(draw_shapes),
                )
                    .before(pop_render::plans::update_plans)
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

fn pick(
    keys: Res<ButtonInput<KeyCode>>,
    world: Res<GameWorld>,
    mut laying: ResMut<Laying>,
    mut interface: ResMut<crate::sounds::Interface>,
) {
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
        // Turned, it is heard (`0x4ace3a`).
        interface.0.push((TURNED, None));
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
    mut plans: ResMut<Plans>,
    mut interface: ResMut<crate::sounds::Interface>,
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
    let (cells, yard) = pop_sim::build::preview(&world.0, player(), kind, facing, at);
    for (cell, fits) in cells {
        plans
            .0
            .push((cell, if fits { Mark::Fits } else { Mark::Unfit }));
    }
    if let Some(yard) = yard {
        plans.0.push((yard, Mark::Yard(facing)));
    }
    if !buttons.just_pressed(MouseButton::Left) {
        return;
    }
    // Laid out, or not, it is heard everywhere alike (`0x4acbad`: `0x25`
    // as it is laid out, `0x24` with the message that it cannot be).
    if !fits {
        interface.0.push((CANNOT_BUILD, None));
        return;
    }
    interface.0.push((LAID_OUT, None));
    orders.0.push(Command::Build {
        tribe: player(),
        kind,
        facing,
        at,
    });
    laying.0 = None;
}

/// The sounds of a building laid out, and of one that cannot be there.
const LAID_OUT: u16 = 0x25;
const CANNOT_BUILD: u16 = 0x24;
/// The sound of the building being laid out turned a quarter.
const TURNED: u16 = 0x26;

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

/// Marks the cells of every shape of the player's own tribe whose
/// building is not yet begun (`0x46d070`: flag `0x400` of the cell, its
/// tribe the player's).
fn draw_shapes(world: Res<GameWorld>, mut plans: ResMut<Plans>) {
    plans.0.clear();
    for thing in world.0.things() {
        let (ThingClass::Shape, Some(shape)) = (thing.class, &thing.shape) else {
            continue;
        };
        if shape.building.is_some() || thing.tribe != Some(player()) {
            continue;
        }
        for cell in pop_sim::build::covered(&world.0, shape) {
            plans.0.push((cell, Mark::LaidOut));
        }
    }
}
