//! The terrain surface.
//!
//! One grid mesh, as large as the world, permanently centred under the
//! camera. Its vertices carry only their lattice position; height, normals
//! and all shading inputs come from the [`RenderLand`] field texture in the
//! shader, so the mesh never needs rebuilding: moving the camera only moves
//! a uniform, and deforming the land only updates the texture.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;
use pop_world::{Land, MAP_SIZE};

use crate::GameWorld;
use crate::globe::{HEIGHT_UNITS_PER_CELL, ViewFocus, WORLD_CELLS};
use crate::land_field::{RenderLand, TEXELS_PER_CELL};
use crate::style::{LAYER_COUNT, RAMP_MAX_HEIGHT, StyleTables};
use crate::terrain_layers::TerrainLayers;

/// Mesh vertices per cell along each axis. Independent of the simulation
/// grid and of the field resolution.
pub const MESH_SUBDIVISION: usize = 4;

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct TerrainParams {
    pub focus: Vec2,
    pub origin: Vec2,
    pub radius: f32,
    pub time: f32,
    pub ramp_height: f32,
    pub field_texels_per_cell: f32,
    pub water_deep: Vec4,
    pub water_shallow: Vec4,
    pub layer_mean: [Vec4; LAYER_COUNT],
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct TerrainMaterial {
    #[uniform(0)]
    pub params: TerrainParams,
    #[texture(1)]
    #[sampler(2)]
    pub field: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub ramp: Handle<Image>,
    #[texture(5, dimension = "2d_array")]
    #[sampler(6)]
    pub layer_albedo: Handle<Image>,
    #[texture(7, dimension = "2d_array")]
    pub layer_normal: Handle<Image>,
    #[texture(8, dimension = "2d_array")]
    pub layer_orh: Handle<Image>,
    #[texture(9)]
    #[sampler(10)]
    pub heat: Handle<Image>,
}

impl Material for TerrainMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/terrain.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "shaders/terrain.wesl".into()
    }

    /// Only for the sun's shadow maps, which need the land displaced as
    /// the main pass has it.
    fn prepass_vertex_shader() -> ShaderRef {
        "shaders/terrain_prepass.wesl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        true
    }
}

#[derive(Component)]
pub struct TerrainSurface;

/// How hot each cell's ground is, 0 to 255: a cell whose steepness a
/// spell holds at `0x80` or more (a volcano, a crack of an earthquake)
/// is hot ground, cooling as its steepness falls. The original drew such
/// a cell from the glowing half of the style's `cliff0` rows, which it
/// picks by steepness over four.
fn heat_of(land: &Land) -> Vec<u8> {
    let n = MAP_SIZE as i32;
    let mut heat = Vec::with_capacity(MAP_SIZE * MAP_SIZE);
    for cz in 0..n {
        for cx in 0..n {
            let steepness = land.steepness(cx, cz);
            heat.push(if land.is_held(cx, cz) && steepness >= 0x80 {
                ((steepness - 0x80) as u32 * 255 / 0x7f) as u8
            } else {
                0
            });
        }
    }
    heat
}

fn heat_image(land: &Land) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: MAP_SIZE as u32,
            height: MAP_SIZE as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        heat_of(land),
        TextureFormat::R8Unorm,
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

/// Keeps the heat of the ground current as spells heat it and it cools.
pub fn update_heat(
    world: Res<GameWorld>,
    surfaces: Query<&MeshMaterial3d<TerrainMaterial>, With<TerrainSurface>>,
    materials: Res<Assets<TerrainMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let heat = heat_of(&world.0.land);
    for handle in &surfaces {
        let Some(material) = materials.get(&handle.0) else {
            continue;
        };
        if images
            .get(&material.heat)
            .is_some_and(|image| image.data.as_deref() != Some(&heat[..]))
            && let Some(mut image) = images.get_mut(&material.heat)
        {
            image.data = Some(heat.clone());
        }
    }
}

/// A flat grid covering the whole world, centred on the origin. `uv` is
/// unused by the shader but keeps the standard vertex layout.
pub fn grid_mesh(subdivision: usize) -> Mesh {
    let n = WORLD_CELLS as usize * subdivision;
    let step = 1.0 / subdivision as f32;
    let half = WORLD_CELLS / 2.0;
    let mut positions = Vec::with_capacity((n + 1) * (n + 1));
    let mut uvs = Vec::with_capacity((n + 1) * (n + 1));
    for z in 0..=n {
        for x in 0..=n {
            let p = [x as f32 * step - half, 0.0, z as f32 * step - half];
            positions.push(p);
            uvs.push([p[0], p[2]]);
        }
    }
    let mut indices = Vec::with_capacity(n * n * 6);
    let row = (n + 1) as u32;
    for z in 0..n as u32 {
        for x in 0..n as u32 {
            let i = z * row + x;
            indices.extend_from_slice(&[i, i + row, i + 1, i + 1, i + row, i + row + 1]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

pub fn spawn_terrain(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<TerrainMaterial>,
    land: &RenderLand,
    ramp: Handle<Image>,
    style: &StyleTables,
    layers: &TerrainLayers,
    images: &mut Assets<Image>,
    world_land: &Land,
) -> Entity {
    let material = materials.add(TerrainMaterial {
        params: TerrainParams {
            ramp_height: RAMP_MAX_HEIGHT / HEIGHT_UNITS_PER_CELL,
            field_texels_per_cell: TEXELS_PER_CELL as f32,
            water_deep: style.water_deep.extend(1.0),
            water_shallow: style.water_shallow.extend(1.0),
            layer_mean: layers.mean_color.map(|c| c.extend(1.0)),
            ..default()
        },
        field: land.texture.clone(),
        ramp,
        layer_albedo: layers.albedo.clone(),
        layer_normal: layers.normal.clone(),
        layer_orh: layers.orh.clone(),
        heat: images.add(heat_image(world_land)),
    });
    commands
        .spawn((
            TerrainSurface,
            Mesh3d(meshes.add(grid_mesh(MESH_SUBDIVISION))),
            MeshMaterial3d(material),
            NoFrustumCulling,
        ))
        .id()
}

/// Keeps the per-frame uniforms current.
pub fn update_terrain_params(
    focus: Res<ViewFocus>,
    time: Res<Time>,
    surfaces: Query<&MeshMaterial3d<TerrainMaterial>, With<TerrainSurface>>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
) {
    let lattice = MESH_SUBDIVISION as f32;
    for handle in &surfaces {
        let Some(mut material) = materials.get_mut(&handle.0) else {
            continue;
        };
        let f = focus.wrapped();
        material.params.focus = f;
        material.params.origin = (f * lattice).floor() / lattice;
        material.params.radius = focus.radius;
        material.params.time = time.elapsed_secs();
    }
}
