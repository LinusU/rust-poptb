//! The render-side view of the landscape.
//!
//! The simulation owns a coarse 128x128 integer height grid. Nothing on the
//! GPU reads that grid directly. Instead, whenever `Land::revision` changes,
//! this module rebuilds a much denser floating point field from it:
//!
//! * heights smoothly interpolated between grid points,
//! * a sea bed that the original never had, sloping away from the coast,
//! * surface gradient,
//! * signed distance to the coastline.
//!
//! Terrain, water and vegetation shaders all sample that one texture, and the
//! CPU keeps the same data to stand objects on the ground. Terrain
//! deformation therefore needs no renderer cooperation beyond bumping the
//! revision.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use half::f16;
use pop_world::{Land, MAP_SIZE};

use crate::globe::HEIGHT_UNITS_PER_CELL;

/// Field texels per cell along each axis.
pub const TEXELS_PER_CELL: usize = 8;
/// Field resolution along each axis.
pub const FIELD_SIZE: usize = MAP_SIZE * TEXELS_PER_CELL;
/// Deepest the invented sea bed goes, in cells.
const SEA_DEPTH: f32 = 0.7;
/// Distance from the coast (cells) over which the sea bed approaches
/// [`SEA_DEPTH`].
const SEA_FALLOFF: f32 = 3.0;
/// Shore distances are clamped to this many cells.
const MAX_SHORE_DISTANCE: f32 = 64.0;
/// Land lower than this (in height units) counts as water when finding the
/// coastline.
const COAST_EPSILON: f32 = 0.5;
/// How far (in height units) land is raised clear of the waves, reached
/// this many cells inland.
const BEACH_LIFT: f32 = 14.0;
const BEACH_WIDTH: f32 = 0.6;
/// Ground below roughly this height (in height units) has its shape
/// loosened to make natural looking shores.
const COAST_BAND: f32 = 110.0;
/// Radius of the blur that rounds off the shoreline.
const COAST_BLUR_TEXELS: usize = 3;

#[derive(Resource)]
pub struct RenderLand {
    /// Height in cells; negative under water. `z * FIELD_SIZE + x`.
    height: Vec<f32>,
    /// Signed distance to the coast in cells: positive on land.
    shore: Vec<f32>,
    /// d(height)/dx and d(height)/dz.
    gradient: Vec<Vec2>,
    /// `Land::revision` this was built from.
    pub revision: u64,
    pub texture: Handle<Image>,
}

impl RenderLand {
    pub fn new(land: &Land, images: &mut Assets<Image>) -> Self {
        let mut this = Self {
            height: Vec::new(),
            shore: Vec::new(),
            gradient: Vec::new(),
            revision: 0,
            texture: Handle::default(),
        };
        this.rebuild(land);
        this.texture = images.add(this.to_image());
        this
    }

    /// Recomputes the field from the simulation's land.
    pub fn rebuild(&mut self, land: &Land) {
        let n = FIELD_SIZE;
        let grid: Vec<f32> = land.heights().iter().map(|&h| h as f32).collect();

        // 1. Smooth interpolation of the grid. Catmull-Rom passes through the
        //    grid points, so the ground is where the simulation thinks it is.
        //    Low ground is then loosened up: the original's coasts follow
        //    the grid, which reads as staircases at this level of detail. A
        //    noise warp makes the shoreline wander and a blur rounds its
        //    corners; both fade out with altitude so hills keep their shape.
        let sample = |x: f32, z: f32| catmull_rom_2d(&grid, x, z).max(0.0);
        let mut raw = vec![0.0f32; n * n];
        for z in 0..n {
            for x in 0..n {
                let cell = Vec2::new(x as f32, z as f32) / TEXELS_PER_CELL as f32;
                let straight = sample(cell.x, cell.y);
                let loosen = 1.0 - smoothstep(COAST_BAND * 0.5, COAST_BAND * 1.5, straight);
                raw[z * n + x] = if loosen > 0.0 {
                    let warped = cell + coast_warp(cell) * loosen;
                    sample(warped.x, warped.y)
                } else {
                    straight
                };
            }
        }
        let blurred = blur(&blur(&raw, COAST_BLUR_TEXELS), COAST_BLUR_TEXELS);
        for i in 0..n * n {
            let keep = smoothstep(COAST_BAND * 0.25, COAST_BAND, raw[i].max(blurred[i]));
            raw[i] = blurred[i] + (raw[i] - blurred[i]) * keep;
        }

        // 2. Distance to the coastline, both ways.
        let is_land: Vec<bool> = raw.iter().map(|&h| h > COAST_EPSILON).collect();
        let to_land = distance_transform(&is_land, true);
        let to_water = distance_transform(&is_land, false);
        let texel = 1.0 / TEXELS_PER_CELL as f32;

        // The mask is all or nothing per texel, which would put steps in
        // everything drawn along the shore; a small blur of the signed
        // distance recovers a smooth line.
        let signed: Vec<f32> = (0..n * n)
            .map(|i| {
                if is_land[i] {
                    to_water[i] - 0.5
                } else {
                    0.5 - to_land[i]
                }
            })
            .collect();
        let signed = blur(&blur(&signed, 1), 1);

        // 3. Final height: the land as is, the sea bed falling away from it.
        let mut height = vec![0.0f32; n * n];
        let mut shore = vec![0.0f32; n * n];
        for i in 0..n * n {
            shore[i] = (signed[i] * texel).clamp(-MAX_SHORE_DISTANCE, MAX_SHORE_DISTANCE);
            if is_land[i] {
                // The original's sea was flat, so land one unit high stayed
                // dry and levels are full of it. Ours has waves: lift the
                // land a little clear of them just behind the shoreline.
                let lift = BEACH_LIFT * smoothstep(0.0, BEACH_WIDTH, shore[i]);
                height[i] = (raw[i] + lift) / HEIGHT_UNITS_PER_CELL;
            } else {
                let d = (-shore[i]).max(0.0);
                height[i] = -SEA_DEPTH * (1.0 - (-d / SEA_FALLOFF).exp());
            }
        }

        // 4. Gradient, by central differences (in cells per cell).
        let mut gradient = vec![Vec2::ZERO; n * n];
        let scale = TEXELS_PER_CELL as f32 / 2.0;
        for z in 0..n {
            let (zm, zp) = ((z + n - 1) % n, (z + 1) % n);
            for x in 0..n {
                let (xm, xp) = ((x + n - 1) % n, (x + 1) % n);
                gradient[z * n + x] = Vec2::new(
                    (height[z * n + xp] - height[z * n + xm]) * scale,
                    (height[zp * n + x] - height[zm * n + x]) * scale,
                );
            }
        }

        self.height = height;
        self.shore = shore;
        self.gradient = gradient;
        self.revision = land.revision();
    }

    /// Packs the field as an `Rgba16Float` texture:
    /// R = height, G/B = gradient, A = signed shore distance.
    pub fn to_image(&self) -> Image {
        let mut data = Vec::with_capacity(FIELD_SIZE * FIELD_SIZE * 8);
        for i in 0..FIELD_SIZE * FIELD_SIZE {
            for v in [
                self.height[i],
                self.gradient[i].x,
                self.gradient[i].y,
                self.shore[i],
            ] {
                data.extend_from_slice(&f16::from_f32(v).to_le_bytes());
            }
        }
        let mut image = Image::new(
            Extent3d {
                width: FIELD_SIZE as u32,
                height: FIELD_SIZE as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba16Float,
            RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
        );
        image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::Repeat,
            address_mode_v: ImageAddressMode::Repeat,
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            ..default()
        });
        image
    }

    fn bilinear<T>(&self, cells: Vec2, get: impl Fn(usize) -> T) -> T
    where
        T: std::ops::Mul<f32, Output = T> + std::ops::Add<Output = T>,
    {
        let n = FIELD_SIZE as i32;
        let p = cells * TEXELS_PER_CELL as f32;
        let (fx, fz) = (p.x.floor(), p.y.floor());
        let (tx, tz) = (p.x - fx, p.y - fz);
        let (x0, z0) = ((fx as i32).rem_euclid(n), (fz as i32).rem_euclid(n));
        let (x1, z1) = ((x0 + 1) % n, (z0 + 1) % n);
        let at = |x: i32, z: i32| get((z * n + x) as usize);
        (at(x0, z0) * (1.0 - tx) + at(x1, z0) * tx) * (1.0 - tz)
            + (at(x0, z1) * (1.0 - tx) + at(x1, z1) * tx) * tz
    }

    /// Rendered ground height (cells) at a map position (cells).
    pub fn height_at(&self, cells: Vec2) -> f32 {
        self.bilinear(cells, |i| self.height[i])
    }

    /// Signed distance to the coast (cells), positive on land.
    pub fn shore_at(&self, cells: Vec2) -> f32 {
        self.bilinear(cells, |i| self.shore[i])
    }

    /// Surface normal in the flat map frame (x east, y up, z south).
    pub fn normal_at(&self, cells: Vec2) -> Vec3 {
        let g = self.bilinear(cells, |i| self.gradient[i]);
        Vec3::new(-g.x, 1.0, -g.y).normalize()
    }
}

/// Catmull-Rom interpolation of the wrapping 128x128 grid at map position
/// `(x, z)` in cells.
fn catmull_rom_2d(grid: &[f32], x: f32, z: f32) -> f32 {
    let m = MAP_SIZE as i32;
    let (fx, fz) = (x.floor(), z.floor());
    let (cx, cz) = (fx as i32, fz as i32);
    let wx = catmull_rom_weights(x - fx);
    let wz = catmull_rom_weights(z - fz);
    let mut sum = 0.0;
    for (j, wzj) in wz.iter().enumerate() {
        let gz = (cz + j as i32 - 1).rem_euclid(m);
        let mut row = 0.0;
        for (i, wxi) in wx.iter().enumerate() {
            let gx = (cx + i as i32 - 1).rem_euclid(m);
            row += grid[(gz * m + gx) as usize] * wxi;
        }
        sum += row * wzj;
    }
    sum
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far (in cells) the shoreline is pushed around at a map position.
fn coast_warp(cell: Vec2) -> Vec2 {
    let broad = Vec2::new(
        periodic_noise(cell, 48, 1) - 0.5,
        periodic_noise(cell, 48, 2) - 0.5,
    );
    let fine = Vec2::new(
        periodic_noise(cell, 160, 3) - 0.5,
        periodic_noise(cell, 160, 4) - 0.5,
    );
    broad * 1.0 + fine * 0.35
}

/// Value noise in 0..1 with `period` lattice cells across the whole map, so
/// that it wraps.
fn periodic_noise(cell: Vec2, period: u32, seed: u32) -> f32 {
    let p = cell * period as f32 / MAP_SIZE as f32;
    let (fx, fz) = (p.x.floor(), p.y.floor());
    let (tx, tz) = (p.x - fx, p.y - fz);
    let (ux, uz) = (tx * tx * (3.0 - 2.0 * tx), tz * tz * (3.0 - 2.0 * tz));
    let at = |dx: i32, dz: i32| -> f32 {
        let x = (fx as i32 + dx).rem_euclid(period as i32) as u32;
        let z = (fz as i32 + dz).rem_euclid(period as i32) as u32;
        let mut h = x.wrapping_mul(0x9E37_79B1)
            ^ z.wrapping_mul(0x85EB_CA77)
            ^ seed.wrapping_mul(0xC2B2_AE3D);
        h ^= h >> 15;
        h = h.wrapping_mul(0x2C1B_3C6D);
        h ^= h >> 12;
        h = h.wrapping_mul(0x297A_2D39);
        h ^= h >> 15;
        (h & 0xFFFF) as f32 / 65535.0
    };
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * ux;
    let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * ux;
    top + (bottom - top) * uz
}

/// Separable box blur of a field on the torus.
fn blur(src: &[f32], radius: usize) -> Vec<f32> {
    let n = FIELD_SIZE;
    let norm = 1.0 / (2 * radius + 1) as f32;
    let mut tmp = vec![0.0f32; n * n];
    for z in 0..n {
        for x in 0..n {
            let mut sum = 0.0;
            for d in 0..=2 * radius {
                sum += src[z * n + (x + n + d - radius) % n];
            }
            tmp[z * n + x] = sum * norm;
        }
    }
    let mut out = vec![0.0f32; n * n];
    for z in 0..n {
        for x in 0..n {
            let mut sum = 0.0;
            for d in 0..=2 * radius {
                sum += tmp[((z + n + d - radius) % n) * n + x];
            }
            out[z * n + x] = sum * norm;
        }
    }
    out
}

fn catmull_rom_weights(t: f32) -> [f32; 4] {
    let t2 = t * t;
    let t3 = t2 * t;
    [
        -0.5 * t3 + t2 - 0.5 * t,
        1.5 * t3 - 2.5 * t2 + 1.0,
        -1.5 * t3 + 2.0 * t2 + 0.5 * t,
        0.5 * t3 - 0.5 * t2,
    ]
}

/// Chamfer distance (in texels) from every texel to the nearest texel whose
/// mask equals `target`, on the torus.
fn distance_transform(mask: &[bool], target: bool) -> Vec<f32> {
    const BIG: f32 = 1e9;
    const DIAG: f32 = std::f32::consts::SQRT_2;
    let n = FIELD_SIZE;
    let mut d: Vec<f32> = mask
        .iter()
        .map(|&m| if m == target { 0.0 } else { BIG })
        .collect();
    let idx = |x: usize, z: usize| (z % n) * n + (x % n);
    // Two rounds so that distances propagate across the wrap seam.
    for _ in 0..2 {
        for z in 0..n {
            for x in 0..n {
                let mut v = d[idx(x, z)];
                v = v.min(d[idx(x + n - 1, z)] + 1.0);
                v = v.min(d[idx(x, z + n - 1)] + 1.0);
                v = v.min(d[idx(x + n - 1, z + n - 1)] + DIAG);
                v = v.min(d[idx(x + 1, z + n - 1)] + DIAG);
                d[idx(x, z)] = v;
            }
        }
        for z in (0..n).rev() {
            for x in (0..n).rev() {
                let mut v = d[idx(x, z)];
                v = v.min(d[idx(x + 1, z)] + 1.0);
                v = v.min(d[idx(x, z + 1)] + 1.0);
                v = v.min(d[idx(x + 1, z + 1)] + DIAG);
                v = v.min(d[idx(x + n - 1, z + 1)] + DIAG);
                d[idx(x, z)] = v;
            }
        }
    }
    d
}
