//! The physically based material layers the terrain blends between.
//!
//! The textures in `assets/textures/terrain` were generated with fal and
//! baked by `pop-texbake`. They are packed here into three texture arrays
//! (albedo, normal, occlusion/roughness/height), one array layer per
//! [`crate::style::Layer`], with full mip chains.

use std::path::Path;

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::style::{LAYER_COUNT, LAYER_NAMES, srgb_to_linear};
use crate::texture_util::mip_chain;

#[derive(Resource, Clone)]
pub struct TerrainLayers {
    pub albedo: Handle<Image>,
    pub normal: Handle<Image>,
    pub orh: Handle<Image>,
    /// Mean linear colour of each layer's albedo, so the shader can recolour
    /// a layer towards a style's palette while keeping its detail.
    pub mean_color: [Vec3; LAYER_COUNT],
}

impl TerrainLayers {
    pub fn load(assets_dir: &Path, images: &mut Assets<Image>) -> Result<Self, String> {
        let dir = assets_dir.join("textures/terrain");
        let mut albedo = Vec::new();
        let mut normal = Vec::new();
        let mut orh = Vec::new();
        let mut mean_color = [Vec3::ZERO; LAYER_COUNT];
        let mut size = 0u32;
        for (layer, name) in LAYER_NAMES.iter().enumerate() {
            let load = |suffix: &str| -> Result<image::RgbaImage, String> {
                let path = dir.join(format!("{name}_{suffix}.jpg"));
                image::open(&path)
                    .map(|i| i.to_rgba8())
                    .map_err(|e| format!("{}: {e}", path.display()))
            };
            let a = load("albedo")?;
            size = a.width();
            let mut sum = Vec3::ZERO;
            for p in a.pixels().step_by(13) {
                sum += srgb_to_linear([p.0[0], p.0[1], p.0[2]]);
            }
            mean_color[layer] = sum / (a.pixels().len() as f32 / 13.0).ceil();
            albedo.push(a.into_raw());
            normal.push(load("normal")?.into_raw());
            orh.push(load("orh")?.into_raw());
        }
        Ok(Self {
            albedo: images.add(array_image(
                &albedo,
                size,
                TextureFormat::Rgba8UnormSrgb,
                true,
            )),
            normal: images.add(array_image(&normal, size, TextureFormat::Rgba8Unorm, false)),
            orh: images.add(array_image(&orh, size, TextureFormat::Rgba8Unorm, false)),
            mean_color,
        })
    }
}

/// Builds a mipmapped 2D array texture from equally sized RGBA layers.
fn array_image(layers: &[Vec<u8>], size: u32, format: TextureFormat, srgb: bool) -> Image {
    let mip_count = size.ilog2() + 1;
    let mut data = Vec::new();
    for layer in layers {
        data.extend(mip_chain(
            layer.clone(),
            size as usize,
            size as usize,
            mip_count,
            srgb,
        ));
    }
    let mut image = Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: layers.len() as u32,
        },
        TextureDimension::D2,
        // Placeholder; replaced below because `Image::new` checks the size
        // against a single mip level.
        vec![0; (size * size * 4) as usize * layers.len()],
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = mip_count;
    image.data = Some(data);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    image
}
