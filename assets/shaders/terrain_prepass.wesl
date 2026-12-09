// The terrain in the prepass, which draws the sun's shadow maps: the same
// grid displaced from the render land field as in `terrain.wesl`, so that
// hills shade the land behind them.

import bevy_pbr::{
    prepass::io::VertexOutput,
    render::view_transformations::position_world_to_clip,
};
import super::common::{globe_point, globe_rotate, field_uv};

struct TerrainParams {
    focus: vec2<f32>,
    origin: vec2<f32>,
    radius: f32,
    time: f32,
    ramp_height: f32,
    field_texels_per_cell: f32,
    water_deep: vec4<f32>,
    water_shallow: vec4<f32>,
    layer_mean: array<vec4<f32>, 8>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> params: TerrainParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var field_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var field_sampler: sampler;

struct TerrainVertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
}

@vertex
fn vertex(v: TerrainVertex) -> VertexOutput {
    var out: VertexOutput;
    let cell = params.origin + v.position.xz;
    let field = textureSampleLevel(field_texture, field_sampler, field_uv(cell, params.field_texels_per_cell), 0.0);
    let local = cell - params.focus;
    let world = globe_point(local, field.r, params.radius);
    out.world_position = vec4<f32>(world, 1.0);
    out.position = position_world_to_clip(world);
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
        out.unclipped_depth = out.position.z;
        out.position.z = min(out.position.z, 1.0);
    }
    @if(VERTEX_UVS_A)
    out.uv = cell;
    @if(NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal = globe_rotate(local, normalize(vec3<f32>(-field.g, 1.0, -field.b)), params.radius);
    return out;
}
