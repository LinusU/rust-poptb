//! The sky: the style's original cloud image, wrapped around the camera.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{
    EnvironmentMapLight, GeneratedEnvironmentMapLight, NotShadowCaster, NotShadowReceiver,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat, TextureViewDescriptor,
    TextureViewDimension,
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

/// The cloud image in linear colour, with the hard steps between its
/// fourteen colours smoothed into gradients.
fn smoothed_clouds(style: &LandStyle, haze: Vec3) -> Vec<Vec3> {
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
    pixels
}

/// The cloud image, for the sky dome.
fn cloud_image(style: &LandStyle, haze: Vec3) -> Image {
    let n = SKY_SIZE;
    let mut data = Vec::with_capacity(n * n * 4);
    for p in smoothed_clouds(style, haze) {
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

/// Texels along each side of a face of the sky's cube map.
const CUBE_SIZE: usize = 128;

/// How bright the sky is as light on the land, in cd/m².
const SKY_LIGHT: f32 = 9000.0;

/// The sky as the dome shows it (`sky.wesl`, without the drift), on the
/// six faces of a cube, for lighting and reflections.
fn environment_cubemap(style: &LandStyle, haze: Vec3) -> Image {
    let n = SKY_SIZE;
    let clouds = smoothed_clouds(style, haze);
    // Bilinear, repeating, as the dome's sampler.
    let sample = |u: f32, v: f32| {
        let x = u * n as f32 - 0.5;
        let y = v * n as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |dx: f32, dy: f32| {
            let xi = (x0 + dx).rem_euclid(n as f32) as usize;
            let yi = (y0 + dy).rem_euclid(n as f32) as usize;
            clouds[yi * n + xi]
        };
        at(0.0, 0.0)
            .lerp(at(1.0, 0.0), fx)
            .lerp(at(0.0, 1.0).lerp(at(1.0, 1.0), fx), fy)
    };
    let sky = |d: Vec3| {
        let longitude = d.z.atan2(d.x) / std::f32::consts::TAU;
        let latitude = d.y.clamp(-1.0, 1.0).asin() / std::f32::consts::PI;
        let near = sample(longitude * 3.0, latitude * 3.0);
        let far = sample(longitude * 2.0 + 0.37, latitude * 2.0 + 0.21);
        let color = near.lerp(far, 0.4);
        let horizon = 1.0 - d.y.abs();
        let t = ((horizon - 0.2) / 0.8).clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        (color * 0.55).lerp(color.lerp(haze, 0.25) * 1.15, t)
    };
    let size = CUBE_SIZE;
    let mut data = Vec::with_capacity(size * size * 6 * 4);
    // The faces in order +x, -x, +y, -y, +z, -z.
    for face in 0..6 {
        for y in 0..size {
            for x in 0..size {
                let s = 2.0 * (x as f32 + 0.5) / size as f32 - 1.0;
                let t = 2.0 * (y as f32 + 0.5) / size as f32 - 1.0;
                let d = match face {
                    0 => Vec3::new(1.0, -t, -s),
                    1 => Vec3::new(-1.0, -t, s),
                    2 => Vec3::new(s, 1.0, t),
                    3 => Vec3::new(s, -1.0, -t),
                    4 => Vec3::new(s, -t, 1.0),
                    _ => Vec3::new(-s, -t, -1.0),
                };
                let c = sky(d.normalize());
                data.extend_from_slice(&[
                    linear_to_srgb8(c.x.min(1.0)),
                    linear_to_srgb8(c.y.min(1.0)),
                    linear_to_srgb8(c.z.min(1.0)),
                    255,
                ]);
            }
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: size as u32,
            height: size as u32,
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    image
}

/// The level's sky as a cube map, to light the land with.
#[derive(Resource)]
pub struct SkyEnvironment(pub Handle<Image>);

/// Lights every camera's view with the level's sky, when a level opens.
/// The old map comes off first: Bevy filters a new one only for a view
/// that has none.
pub fn apply_sky_environment(
    mut commands: Commands,
    sky: Res<SkyEnvironment>,
    cameras: Query<Entity, With<Camera3d>>,
) {
    for camera in &cameras {
        commands
            .entity(camera)
            .remove::<EnvironmentMapLight>()
            .insert(GeneratedEnvironmentMapLight {
                environment_map: sky.0.clone(),
                intensity: SKY_LIGHT,
                ..default()
            });
    }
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
    commands.insert_resource(SkyEnvironment(
        images.add(environment_cubemap(style, tables.sky)),
    ));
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
