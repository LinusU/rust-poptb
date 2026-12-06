//! The sea surface.
//!
//! Like the terrain, a camera-centred grid whose shader reads everything it
//! needs (depth, distance to shore) from the [`RenderLand`] field.

use bevy::camera::visibility::NoFrustumCulling;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use crate::globe::ViewFocus;
use crate::land_field::{RenderLand, TEXELS_PER_CELL};
use crate::style::StyleTables;
use crate::terrain::grid_mesh;

/// Mesh vertices per cell along each axis.
const MESH_SUBDIVISION: usize = 2;

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct WaterParams {
    pub focus: Vec2,
    pub origin: Vec2,
    pub radius: f32,
    pub time: f32,
    pub field_texels_per_cell: f32,
    pub _pad: f32,
    pub deep: Vec4,
    pub shallow: Vec4,
    pub sky: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct WaterMaterial {
    #[uniform(0)]
    pub params: WaterParams,
    #[texture(1)]
    #[sampler(2)]
    pub field: Handle<Image>,
}

impl Material for WaterMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/water.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "shaders/water.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Component)]
pub struct WaterSurface;

pub fn spawn_water(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<WaterMaterial>,
    land: &RenderLand,
    style: &StyleTables,
) -> Entity {
    let material = materials.add(WaterMaterial {
        params: WaterParams {
            field_texels_per_cell: TEXELS_PER_CELL as f32,
            deep: style.water_deep.extend(1.0),
            shallow: style.water_shallow.extend(1.0),
            sky: style.sky.extend(1.0),
            ..default()
        },
        field: land.texture.clone(),
    });
    commands
        .spawn((
            WaterSurface,
            Mesh3d(meshes.add(grid_mesh(MESH_SUBDIVISION))),
            MeshMaterial3d(material),
            NoFrustumCulling,
        ))
        .id()
}

pub fn update_water_params(
    focus: Res<ViewFocus>,
    time: Res<Time>,
    surfaces: Query<&MeshMaterial3d<WaterMaterial>, With<WaterSurface>>,
    mut materials: ResMut<Assets<WaterMaterial>>,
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
