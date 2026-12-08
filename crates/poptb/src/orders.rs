//! Picking people and sending them places with the mouse.
//!
//! As in the original: a click on one of your people picks it (with shift,
//! as well as those already picked), a click on the ground sends the
//! picked ones there, and a right click lets them go.

use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use pop_render::globe::cells_of;
use pop_render::land_field::RenderLand;
use pop_render::{GameWorld, ViewFocus};
use pop_sim::Command;
use pop_world::{CELL_UNITS, Thing, ThingClass, Tribe, WORLD_UNITS, WorldPos};

use crate::game::Orders;
use crate::laying::Laying;

/// The tribe at the mouse.
pub const PLAYER: Tribe = Tribe::Blue;

/// How near the pointer has to be to a person to mean it, in pixels.
const REACH: f32 = 16.0;
/// How tall a person is taken to be when pointed at, in cells.
const HEIGHT: f32 = 0.22;
/// A right click that moved further than this was turning the camera.
const STILL: f32 = 4.0;

/// Clicks to make on set frames, for trying things out unattended.
#[derive(Resource, Default)]
pub struct ScriptedClicks(pub Vec<(u32, Vec2)>);

pub struct OrdersPlugin;

impl Plugin for OrdersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ScriptedClicks>().add_systems(
            Update,
            (point_and_click, mark_selected).run_if(resource_exists::<RenderLand>),
        );
    }
}

fn is_follower(thing: &Thing) -> bool {
    thing.tribe == Some(PLAYER)
        && !thing.dormant
        && matches!(thing.class, ThingClass::Person(kind) if pop_sim::people::takes_orders(kind))
}

/// Where a ray meets the land or the sea, as a map position in cells.
pub(crate) fn ground_under(ray: Ray3d, focus: &ViewFocus, land: &RenderLand) -> Option<Vec2> {
    const STEP: f32 = 0.25;
    let below = |along: f32| {
        let (cells, height) = focus.locate(ray.get_point(along));
        height <= land.height_at(cells).max(0.0)
    };
    let mut far = (1..2000)
        .map(|step| step as f32 * STEP)
        .find(|&along| below(along))?;
    let mut near = far - STEP;
    for _ in 0..12 {
        let middle = (near + far) / 2.0;
        if below(middle) {
            far = middle;
        } else {
            near = middle;
        }
    }
    Some(focus.locate(ray.get_point(far)).0)
}

pub(crate) fn world_pos(cells: Vec2) -> WorldPos {
    let units =
        |cells: f32| ((cells * CELL_UNITS as f32) as i64).rem_euclid(WORLD_UNITS as i64) as u16;
    WorldPos::new(units(cells.x), units(cells.y))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn point_and_click(
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    land: Res<RenderLand>,
    scripted: Res<ScriptedClicks>,
    laying: Res<Laying>,
    mut orders: ResMut<Orders>,
    mut turned: Local<f32>,
    mut frame: Local<u32>,
) {
    *frame += 1;
    if buttons.just_pressed(MouseButton::Right) {
        *turned = 0.0;
    }
    if buttons.pressed(MouseButton::Right) {
        *turned += motion.delta.length();
    }
    if buttons.just_released(MouseButton::Right) && *turned < STILL {
        orders.0.push(Command::Deselect { tribe: PLAYER });
    }
    let scripted = scripted.0.iter().find(|(at, _)| *at == *frame);
    let pointer = match scripted {
        Some(&(_, pointer)) => Some(pointer),
        // A click while a building is laid out is for that.
        None if buttons.just_pressed(MouseButton::Left) && laying.0.is_none() => {
            window.cursor_position()
        }
        None => None,
    };
    let Some(pointer) = pointer else {
        return;
    };
    let (camera, camera_transform) = *camera;

    // The person whose figure the pointer is nearest to, if near enough.
    let pointed_at = world
        .0
        .things()
        .filter(|thing| is_follower(thing))
        .filter_map(|thing| {
            let cells = cells_of(thing.pos);
            let (foot, upright) = focus.place(cells, land.height_at(cells).max(0.0));
            let head = foot + upright * Vec3::Y * HEIGHT;
            let foot = camera.world_to_viewport(camera_transform, foot).ok()?;
            let head = camera.world_to_viewport(camera_transform, head).ok()?;
            let along = ((pointer - foot).dot(head - foot)
                / (head - foot).length_squared().max(1e-6))
            .clamp(0.0, 1.0);
            let apart = pointer.distance(foot + (head - foot) * along);
            (apart < REACH).then_some((apart, thing.id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));

    if let Some((_, thing)) = pointed_at {
        let add = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        orders.0.push(Command::Select {
            tribe: PLAYER,
            thing,
            add,
        });
    } else if world
        .0
        .things()
        .any(|thing| thing.selected && is_follower(thing))
        && let Ok(ray) = camera.viewport_to_world(camera_transform, pointer)
        && let Some(cells) = ground_under(ray, &focus, &land)
    {
        orders.0.push(Command::Walk {
            tribe: PLAYER,
            to: world_pos(cells),
        });
    }
}

/// Rings the feet of the people who are picked.
fn mark_selected(
    world: Res<GameWorld>,
    focus: Res<ViewFocus>,
    land: Res<RenderLand>,
    mut gizmos: Gizmos,
) {
    for thing in world.0.things().filter(|thing| thing.selected) {
        let cells = cells_of(thing.pos);
        let (foot, upright) = focus.place(cells, land.height_at(cells).max(0.0) + 0.02);
        let flat = upright * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        gizmos.circle(
            Isometry3d::new(foot, flat),
            0.12,
            Color::srgb(1.0, 0.95, 0.4),
        );
    }
}
