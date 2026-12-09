//! Grass.
//!
//! One mesh of blades on a lattice that stays centred under the camera. The
//! blades know nothing about the land: the vertex shader looks up, for each
//! tuft, the ground height and what the style grows at that altitude, and
//! stands the tuft up, shrinks it away or sways it accordingly. Nothing is
//! placed on the CPU, so grass follows any change to the land for free.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use crate::globe::{HEIGHT_UNITS_PER_CELL, ViewFocus};
use crate::land_field::{RenderLand, TEXELS_PER_CELL};
use crate::style::RAMP_MAX_HEIGHT;

/// A square of tufts around the camera.
#[derive(Clone, Copy)]
struct Lattice {
    /// Distance between tufts, in cells. Must divide a cell evenly.
    spacing: f32,
    /// Half the side of the square, in cells.
    reach: f32,
}

/// The grass as far as it is seen as blades, and a finer ring of it close
/// up, where the far lattice alone looks thin; each fades out towards its
/// edge.
const LATTICES: [Lattice; 2] = [
    Lattice {
        spacing: 0.125,
        reach: 22.0,
    },
    Lattice {
        spacing: 0.0625,
        reach: 5.0,
    },
];
const BLADES_PER_TUFT: usize = 5;

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct GrassParams {
    pub focus: Vec2,
    pub origin: Vec2,
    pub radius: f32,
    pub time: f32,
    pub ramp_height: f32,
    pub field_texels_per_cell: f32,
    pub spacing: f32,
    pub reach: f32,
    pub _pad: Vec2,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct GrassMaterial {
    #[uniform(0)]
    pub params: GrassParams,
    #[texture(1)]
    #[sampler(2)]
    pub field: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub ramp: Handle<Image>,
}

impl Material for GrassMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/grass.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "shaders/grass.wesl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Component)]
pub struct GrassField;

/// Every blade as one triangle (drawn from both sides). `position.xz` is the
/// tuft's place on the lattice, `position.y` is 0 at the root and 1 at the
/// tip; `uv.x` is which side of the blade a root vertex is on and `uv.y`
/// which blade of the tuft it belongs to.
fn blade_mesh(lattice: Lattice) -> Mesh {
    let Lattice { spacing, reach } = lattice;
    let n = (2.0 * reach / spacing) as usize;
    let mut positions = Vec::with_capacity(n * n * BLADES_PER_TUFT * 3);
    let mut uvs = Vec::with_capacity(positions.capacity());
    let mut indices = Vec::with_capacity(n * n * BLADES_PER_TUFT * 6);
    for z in 0..n {
        for x in 0..n {
            let (px, pz) = (x as f32 * spacing - reach, z as f32 * spacing - reach);
            for blade in 0..BLADES_PER_TUFT {
                let base = positions.len() as u32;
                positions.extend_from_slice(&[[px, 0.0, pz], [px, 0.0, pz], [px, 1.0, pz]]);
                let b = blade as f32;
                uvs.extend_from_slice(&[[-1.0, b], [1.0, b], [0.0, b]]);
                indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 1]);
            }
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

pub fn spawn_grass(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<GrassMaterial>,
    land: &RenderLand,
    ramp: Handle<Image>,
) -> Vec<Entity> {
    LATTICES
        .iter()
        .map(|&lattice| {
            let material = materials.add(GrassMaterial {
                params: GrassParams {
                    ramp_height: RAMP_MAX_HEIGHT / HEIGHT_UNITS_PER_CELL,
                    field_texels_per_cell: TEXELS_PER_CELL as f32,
                    spacing: lattice.spacing,
                    reach: lattice.reach,
                    ..default()
                },
                field: land.texture.clone(),
                ramp: ramp.clone(),
            });
            commands
                .spawn((
                    GrassField,
                    Mesh3d(meshes.add(blade_mesh(lattice))),
                    MeshMaterial3d(material),
                    NotShadowCaster,
                    NoFrustumCulling,
                ))
                .id()
        })
        .collect()
}

pub fn update_grass_params(
    focus: Res<ViewFocus>,
    time: Res<Time>,
    fields: Query<&MeshMaterial3d<GrassMaterial>, With<GrassField>>,
    mut materials: ResMut<Assets<GrassMaterial>>,
) {
    for handle in &fields {
        let Some(mut material) = materials.get_mut(&handle.0) else {
            continue;
        };
        let f = focus.wrapped();
        material.params.focus = f;
        // Snapped to the lattice, so that tufts stay put as the view moves.
        let spacing = material.params.spacing;
        material.params.origin = (f / spacing).floor() * spacing;
        material.params.radius = focus.radius;
        material.params.time = time.elapsed_secs();
    }
}
