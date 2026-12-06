//! The world is a flat, wrapping grid; we draw it wrapped around a small
//! planet centred under the camera, as the original did.
//!
//! Render space is always relative to the [`ViewFocus`]: the focus sits at
//! the origin, on top of the planet, and the world slides underneath as the
//! camera moves. One render unit is one cell.
//!
//! A point at map offset `local` from the focus and height `h` is placed by
//! walking the distance `|local|` along a great circle in the direction of
//! `local`. With the default radius the 128 cell world closes up exactly:
//! the map edge (64 cells away) lands on the far side of the planet.
//!
//! The same mapping is implemented in `assets/shaders/*.wesl` (`globe_point`)
//! for geometry displaced on the GPU.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use pop_world::{CELL_UNITS, MAP_SIZE, WorldPos};

/// Cells along one side of the world, as a float.
pub const WORLD_CELLS: f32 = MAP_SIZE as f32;
/// Ground height units per render unit. Heights are stored at twice the
/// horizontal resolution, hence half of [`CELL_UNITS`].
pub const HEIGHT_UNITS_PER_CELL: f32 = 256.0;
/// Model coordinates are in horizontal world units.
pub const MODEL_UNITS_PER_CELL: f32 = CELL_UNITS as f32;
/// Radius at which the world would wrap the planet exactly once. Any radius
/// from one to two times this is seamless: at most a hemisphere is ever
/// visible, and a hemisphere of a planet twice this size is the whole map.
pub const CLOSED_RADIUS: f32 = WORLD_CELLS / TAU;
/// Default planet radius, in cells.
pub const PLANET_RADIUS: f32 = CLOSED_RADIUS * 1.5;

/// The map position the camera looks at, in cells. Not wrapped by its users;
/// call [`ViewFocus::wrapped`] when a canonical value is needed.
#[derive(Resource, Debug, Clone, Copy)]
pub struct ViewFocus {
    pub cells: Vec2,
    pub radius: f32,
}

impl Default for ViewFocus {
    fn default() -> Self {
        Self {
            cells: Vec2::splat(WORLD_CELLS / 2.0),
            radius: PLANET_RADIUS,
        }
    }
}

impl ViewFocus {
    pub fn wrapped(&self) -> Vec2 {
        self.cells.rem_euclid(Vec2::splat(WORLD_CELLS))
    }

    pub fn look_at(&mut self, pos: WorldPos) {
        self.cells = cells_of(pos);
    }

    /// Shortest map offset from the focus to `cells`.
    pub fn local(&self, cells: Vec2) -> Vec2 {
        wrap_delta(cells - self.cells)
    }

    /// Render-space placement of a map position at height `h` (in cells).
    pub fn place(&self, cells: Vec2, h: f32) -> (Vec3, Quat) {
        globe_point(self.local(cells), h, self.radius)
    }
}

impl ViewFocus {
    /// The map position (in cells, not wrapped) and height that a point in
    /// render space is at: [`ViewFocus::place`] backwards.
    pub fn locate(&self, point: Vec3) -> (Vec2, f32) {
        let from_centre = point + Vec3::new(0.0, self.radius, 0.0);
        let distance = from_centre.length();
        let theta = (from_centre.y / distance).clamp(-1.0, 1.0).acos();
        let direction = Vec2::new(from_centre.x, from_centre.z).normalize_or_zero();
        (
            self.cells + direction * theta * self.radius,
            distance - self.radius,
        )
    }
}

pub fn cells_of(pos: WorldPos) -> Vec2 {
    Vec2::new(pos.x as f32, pos.z as f32) / CELL_UNITS as f32
}

/// Wraps a map offset into `[-64, 64)` on both axes.
pub fn wrap_delta(d: Vec2) -> Vec2 {
    (d + WORLD_CELLS / 2.0).rem_euclid(Vec2::splat(WORLD_CELLS)) - WORLD_CELLS / 2.0
}

/// Position and "upright" orientation on the planet for a map offset from
/// the focus.
pub fn globe_point(local: Vec2, h: f32, radius: f32) -> (Vec3, Quat) {
    let d = local.length();
    if d < 1e-5 {
        return (Vec3::new(0.0, h, 0.0), Quat::IDENTITY);
    }
    let theta = (d / radius).min(PI);
    let dir = local / d;
    // Tip "up" towards `dir` by theta.
    let rot = Quat::from_axis_angle(Vec3::new(dir.y, 0.0, -dir.x), theta);
    let pos = rot * Vec3::new(0.0, radius + h, 0.0) - Vec3::new(0.0, radius, 0.0);
    (pos, rot)
}
