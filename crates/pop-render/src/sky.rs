//! The sky: the style's original cloud image, wrapped around the camera.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;
use pop_assets::land_style::{LandStyle, SKY_SIZE};

use crate::style::{StyleTables, linear_to_srgb8, srgb_to_linear};

/// Distance of the backdrop from the origin; inside the camera's far plane.
const SKY_RADIUS: f32 = 600.0;

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct SkyParams {
    /// Average colour of the sky, used where the image is missing detail.
    pub haze: Vec4,
    pub time: f32,
    pub _pad: Vec3,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct SkyMaterial {
    #[uniform(0)]
    pub params: SkyParams,
    #[texture(1)]
    #[sampler(2)]
    pub clouds: Handle<Image>,
}

impl Material for SkyMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/sky.wesl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Component)]
pub struct SkyDome;

/// The cloud image, with the hard steps between its fourteen colours
/// smoothed into gradients.
fn cloud_image(style: &LandStyle, haze: Vec3) -> Image {
    let n = SKY_SIZE;
    let mut pixels: Vec<Vec3> = match style.sky_rgb() {
        Some(rgb) => rgb.into_iter().map(srgb_to_linear).collect(),
        None => vec![haze; n * n],
    };
    for _ in 0..2 {
        let mut next = vec![Vec3::ZERO; n * n];
        for y in 0..n {
            for x in 0..n {
                let mut sum = Vec3::ZERO;
                for (dx, dy) in [(0, 0), (1, 0), (n - 1, 0), (0, 1), (0, n - 1)] {
                    sum += pixels[((y + dy) % n) * n + (x + dx) % n];
                }
                next[y * n + x] = sum / 5.0;
            }
        }
        pixels = next;
    }
    let mut data = Vec::with_capacity(n * n * 4);
    for p in pixels {
        data.extend_from_slice(&[
            linear_to_srgb8(p.x),
            linear_to_srgb8(p.y),
            linear_to_srgb8(p.z),
            255,
        ]);
    }
    let mut image = Image::new(
        Extent3d {
            width: n as u32,
            height: n as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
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

pub fn spawn_sky(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<SkyMaterial>,
    images: &mut Assets<Image>,
    style: &LandStyle,
    tables: &StyleTables,
) -> Entity {
    let material = materials.add(SkyMaterial {
        params: SkyParams {
            haze: tables.sky.extend(1.0),
            ..default()
        },
        clouds: images.add(cloud_image(style, tables.sky)),
    });
    commands
        .spawn((
            SkyDome,
            Mesh3d(meshes.add(Sphere::new(SKY_RADIUS).mesh().uv(48, 24))),
            MeshMaterial3d(material),
            // Mirrored so that its inside is the front.
            Transform::from_scale(Vec3::new(-1.0, 1.0, 1.0)),
            NotShadowCaster,
            NotShadowReceiver,
            NoFrustumCulling,
        ))
        .id()
}

pub fn update_sky_params(
    time: Res<Time>,
    domes: Query<&MeshMaterial3d<SkyMaterial>, With<SkyDome>>,
    mut materials: ResMut<Assets<SkyMaterial>>,
) {
    for handle in &domes {
        if let Some(mut material) = materials.get_mut(&handle.0) {
            material.params.time = time.elapsed_secs();
        }
    }
}
