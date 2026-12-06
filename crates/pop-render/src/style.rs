//! Turning an original landscape style into modern material parameters.
//!
//! The original renderer coloured every texel with
//! `palette[cliff[bigf[altitude][brightness]]]` (see
//! `pop_assets::land_style`). That table *is* the look of a style: sandy
//! beaches rising into green hills in one, ash into glowing rock in another.
//! Rather than hand-author 36 biomes we read the table and derive from it:
//!
//! * an albedo ramp over altitude (what colour the ground should be),
//! * per-altitude blend weights of the physically based material layers
//!   (grass, sand, dirt, rock, snow...) chosen by what that colour most
//!   plausibly is,
//! * the colours of the sea.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use pop_assets::land_style::{LAND_ALTITUDE_BIAS, LandStyle, WATER_ALTITUDE_BIAS};

/// Entries in the altitude ramps.
pub const RAMP_SIZE: usize = 256;
/// Ground height (in height units) the last ramp entry corresponds to.
pub const RAMP_MAX_HEIGHT: f32 = 1024.0;

/// Material layers every style blends between. The order is the layer order
/// of the texture arrays in `assets/textures/terrain`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum Layer {
    Grass = 0,
    Sand = 1,
    Dirt = 2,
    Rock = 3,
    Snow = 4,
    Gravel = 5,
    Ash = 6,
    Moss = 7,
}

pub const LAYER_COUNT: usize = 8;
pub const LAYER_NAMES: [&str; LAYER_COUNT] = [
    "grass", "sand", "dirt", "rock", "snow", "gravel", "ash", "moss",
];

/// Everything the renderer needs to know about a style.
#[derive(Resource, Debug, Clone)]
pub struct StyleTables {
    pub index: u8,
    /// Linear RGB ground colour per altitude.
    pub albedo: Vec<Vec3>,
    /// Layer weights per altitude; each entry sums to one.
    pub weights: Vec<[f32; LAYER_COUNT]>,
    pub water_deep: Vec3,
    pub water_shallow: Vec3,
    /// Average colour of the style's sky image, used for fog and ambience.
    pub sky: Vec3,
}

impl StyleTables {
    pub fn derive(style: &LandStyle) -> Self {
        // The table's columns run from fully lit (0) to fully shaded (255);
        // level, evenly lit ground sat at 128 and the mini map used 64. A
        // material's albedo is its colour in full light, so read a window
        // on the lit side. Averaging also removes the table's dithering.
        let sample = |row: f32| -> Vec3 {
            let mut sum = Vec3::ZERO;
            let mut n = 0.0;
            for dr in -3..=3 {
                let r = (row as i32 + dr).clamp(0, 1151) as usize;
                for b in (60..=100).step_by(4) {
                    sum += srgb_to_linear(style.color(r, b as u8));
                    n += 1.0;
                }
            }
            sum / n
        };

        let albedo: Vec<Vec3> = (0..RAMP_SIZE)
            .map(|i| {
                let height = i as f32 / (RAMP_SIZE - 1) as f32 * RAMP_MAX_HEIGHT;
                sample((height + LAND_ALTITUDE_BIAS as f32).min(1024.0))
            })
            .collect();
        let weights = albedo.iter().map(|&c| classify(c)).collect();

        // The sea was drawn from one row of the table, its brightness
        // rippling around the middle.
        let water = |columns: std::ops::RangeInclusive<usize>| -> Vec3 {
            let mut sum = Vec3::ZERO;
            let mut n = 0.0;
            for r in WATER_ALTITUDE_BIAS as usize - 4..=WATER_ALTITUDE_BIAS as usize + 4 {
                for b in columns.clone().step_by(4) {
                    sum += srgb_to_linear(style.color(r, b as u8));
                    n += 1.0;
                }
            }
            sum / n
        };
        let water_shallow = water(72..=112);
        let water_deep = water(136..=176);

        let sky = style
            .sky_rgb()
            .map(|pixels| {
                let mut sum = Vec3::ZERO;
                for &p in pixels.iter().step_by(37) {
                    sum += srgb_to_linear(p);
                }
                sum / pixels.iter().step_by(37).count() as f32
            })
            .unwrap_or(Vec3::new(0.3, 0.4, 0.6));

        Self {
            index: style.index,
            albedo,
            weights,
            water_deep,
            water_shallow,
            sky,
        }
    }

    /// The ramps as a `RAMP_SIZE` x 3 texture: row 0 albedo (sRGB), rows 1
    /// and 2 the eight layer weights.
    pub fn to_image(&self) -> Image {
        let mut data = vec![0u8; RAMP_SIZE * 3 * 4];
        for i in 0..RAMP_SIZE {
            let c = self.albedo[i];
            data[i * 4..i * 4 + 4].copy_from_slice(&[
                linear_to_srgb8(c.x),
                linear_to_srgb8(c.y),
                linear_to_srgb8(c.z),
                255,
            ]);
            for l in 0..LAYER_COUNT {
                let row = 1 + l / 4;
                data[(row * RAMP_SIZE + i) * 4 + l % 4] =
                    (self.weights[i][l] * 255.0).round() as u8;
            }
        }
        let mut image = Image::new(
            Extent3d {
                width: RAMP_SIZE as u32,
                height: 3,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            // Stored as plain numbers; the shader decodes the albedo row.
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::ClampToEdge,
            address_mode_v: ImageAddressMode::ClampToEdge,
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            ..default()
        });
        image
    }
}

/// Guesses what a ground colour is made of.
fn classify(c: Vec3) -> [f32; LAYER_COUNT] {
    let max = c.max_element();
    let min = c.min_element();
    let value = max;
    let saturation = if max > 1e-4 { (max - min) / max } else { 0.0 };
    let hue = hue_degrees(c);
    let luma = c.dot(Vec3::new(0.2126, 0.7152, 0.0722));

    // Soft membership of a hue in a band centred on `centre`.
    let band = |centre: f32, width: f32| -> f32 {
        let d = ((hue - centre + 540.0).rem_euclid(360.0) - 180.0).abs();
        (1.0 - d / width).clamp(0.0, 1.0)
    };
    let colourful = smooth(0.12, 0.35, saturation);
    let grey = 1.0 - colourful;

    let mut w = [0.0f32; LAYER_COUNT];
    // Greens are vegetation: bright ones grass, dark ones moss. So are the
    // dull yellows and olives the original was fond of (dry grass), as long
    // as they are not bright enough to be sand.
    let olive = band(58.0, 30.0) * (1.0 - smooth(0.28, 0.5, luma));
    let green = band(100.0, 55.0).max(olive) * colourful;
    w[Layer::Grass as usize] = green * smooth(0.02, 0.12, luma);
    w[Layer::Moss as usize] = green * (1.0 - smooth(0.02, 0.12, luma));
    // Yellows and oranges: light ones sand, dark ones earth.
    let warm = band(35.0, 40.0) * colourful * (1.0 - olive);
    w[Layer::Sand as usize] = warm * smooth(0.12, 0.35, luma);
    w[Layer::Dirt as usize] =
        warm * (1.0 - smooth(0.12, 0.35, luma)) + band(15.0, 25.0) * colourful * 0.6;
    // Greys by brightness: snow, rock, ash.
    w[Layer::Snow as usize] = grey * smooth(0.45, 0.8, value) + smooth(0.75, 0.95, luma);
    w[Layer::Rock as usize] = grey * (1.0 - smooth(0.45, 0.8, value)) * smooth(0.03, 0.15, value);
    w[Layer::Ash as usize] = grey * (1.0 - smooth(0.03, 0.15, value));
    // Cold hues (blue, purple) have no natural ground; read them as stone.
    w[Layer::Gravel as usize] = band(240.0, 90.0) * colourful;

    let sum: f32 = w.iter().sum();
    if sum < 1e-3 {
        w = [0.0; LAYER_COUNT];
        w[Layer::Dirt as usize] = 1.0;
    } else {
        for v in &mut w {
            *v /= sum;
        }
    }
    w
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hue_degrees(c: Vec3) -> f32 {
    let max = c.max_element();
    let min = c.min_element();
    let d = max - min;
    if d < 1e-5 {
        return 0.0;
    }
    let h = if max == c.x {
        ((c.y - c.z) / d).rem_euclid(6.0)
    } else if max == c.y {
        (c.z - c.x) / d + 2.0
    } else {
        (c.x - c.y) / d + 4.0
    };
    h * 60.0
}

pub fn srgb_to_linear(c: [u8; 3]) -> Vec3 {
    let f = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    Vec3::new(f(c[0]), f(c[1]), f(c[2]))
}

pub fn linear_to_srgb8(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round() as u8
}
