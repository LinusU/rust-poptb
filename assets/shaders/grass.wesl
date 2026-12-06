// Grass: blades on a camera-centred lattice, stood up by the vertex shader
// wherever the level's style grows grass.

import bevy_pbr::render::{
    view_transformations::position_world_to_clip,
    forward_io::FragmentOutput,
    pbr_types::{PbrInput, pbr_input_new},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing, calculate_view},
    mesh_types::MESH_FLAGS_SHADOW_RECEIVER_BIT,
    mesh_view_bindings::view,
};
import super::common::{globe_point, globe_rotate, field_uv, periodic_fbm, hash21, hash22, wrap, WORLD_CELLS};

struct GrassParams {
    focus: vec2<f32>,
    origin: vec2<f32>,
    radius: f32,
    time: f32,
    ramp_height: f32,
    field_texels_per_cell: f32,
    // Distance between tufts and half the side of the lattice, in cells.
    spacing: f32,
    reach: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> params: GrassParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var field_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var field_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var ramp_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var ramp_sampler: sampler;

// Tallest a blade gets, and how wide at the root, in cells.
const BLADE_HEIGHT: f32 = 0.24;
const BLADE_WIDTH: f32 = 0.018;

struct GrassVertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

struct GrassVarying {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    // 0 at the root, 1 at the tip.
    @location(3) along: f32,
}

@vertex
fn vertex(v: GrassVertex) -> GrassVarying {
    var out: GrassVarying;
    let lattice = params.origin + v.position.xz;
    // The same tuft has the same identity wherever the camera is, and
    // across the edge of the map.
    let id = wrap(round(lattice / params.spacing), WORLD_CELLS / params.spacing);
    let seed = hash22(id);
    let blade_seed = hash22(id * 1.37 + vec2<f32>(v.uv.y * 19.0 + 3.0, v.uv.y * 7.0 + 11.0));
    let cell = lattice + (seed - 0.5) * params.spacing + (blade_seed - 0.5) * 0.1;

    let field = textureSampleLevel(field_texture, field_sampler, field_uv(cell, params.field_texels_per_cell), 0.0);
    let height = field.r;
    let slope = length(field.gb);

    // What grows here: the style's grass and moss at this altitude, thinned
    // into clumps, kept off cliffs and out of the wash.
    let ramp_u = clamp(height / params.ramp_height, 0.0, 1.0);
    let w_low = textureSampleLevel(ramp_texture, ramp_sampler, vec2<f32>(ramp_u, 1.5 / 3.0), 0.0);
    let w_high = textureSampleLevel(ramp_texture, ramp_sampler, vec2<f32>(ramp_u, 2.5 / 3.0), 0.0);
    let growth = w_low.r + w_high.a * 0.7 + w_low.b * 0.12;
    let clumps = periodic_fbm(cell, 0.5);
    let fine = periodic_fbm(cell + vec2<f32>(9.0, 4.0), 4.0);
    var presence = smoothstep(0.25, 0.75, growth * (0.55 + clumps * 0.9 + fine * 0.35));
    presence *= 1.0 - smoothstep(0.6, 1.1, slope);
    presence *= smoothstep(0.05, 0.14, height);
    // Too far to be seen as blades: let them sink into the ground texture.
    let local = cell - params.focus;
    let distance_fade = 1.0 - smoothstep(params.reach * 0.6, params.reach * 0.95, length(local));
    // Some tufts are simply absent.
    let alive = step(hash21(id + 5.0), 0.45 + presence * 0.55);
    let size = presence * distance_fade * alive * (0.3 + 0.7 * blade_seed.x * blade_seed.x);

    // The blade: a triangle leaning a random way, bent by the wind.
    let turn = blade_seed.y * 6.2831853;
    let across = vec2<f32>(cos(turn), sin(turn));
    let gust = periodic_fbm(cell * 0.5 + vec2<f32>(params.time * 0.35, params.time * 0.2), 0.25);
    let sway = sin(params.time * 2.1 + cell.x * 2.3 + cell.y * 1.7 + seed.x * 6.0) * 0.25 + (gust - 0.5) * 1.6;
    let lean = (vec2<f32>(across.y, -across.x) * (blade_seed.x - 0.5) * 0.9 + vec2<f32>(0.8, 0.45) * sway * 0.5) * BLADE_HEIGHT;
    let t = v.position.y;
    let offset = across * v.uv.x * BLADE_WIDTH * 0.5 * (0.5 + size) + lean * t * t * size;
    let rise = t * BLADE_HEIGHT * size;

    let at = cell + offset;
    let world = globe_point(at - params.focus, height + rise - 0.004, params.radius);
    out.world_position = vec4<f32>(world, 1.0);
    out.position = position_world_to_clip(world);
    // Shaded as the ground it stands on, so that a meadow reads as one
    // surface instead of glittering.
    out.world_normal = globe_rotate(local, normalize(vec3<f32>(-field.g, 1.0, -field.b)), params.radius);
    let style_color = pow(textureSampleLevel(ramp_texture, ramp_sampler, vec2<f32>(ramp_u, 0.5 / 3.0), 0.0).rgb, vec3<f32>(2.2));
    out.color = style_color * (0.8 + 0.4 * seed.y);
    out.along = t;
    return out;
}

@fragment
fn fragment(in: GrassVarying) -> FragmentOutput {
    // Dark at the root where blades shade each other, light and a little
    // yellower at the tip.
    let tip = in.color * vec3<f32>(1.45, 1.5, 1.05) + vec3<f32>(0.02, 0.025, 0.0);
    let albedo = mix(in.color * 0.55, tip, in.along);

    var pbr_input: PbrInput = pbr_input_new();
    pbr_input.flags = MESH_FLAGS_SHADOW_RECEIVER_BIT;
    pbr_input.material.base_color = vec4<f32>(albedo, 1.0);
    pbr_input.material.perceptual_roughness = 0.75;
    pbr_input.material.reflectance = vec3<f32>(0.25);
    pbr_input.diffuse_occlusion = vec3<f32>(mix(0.6, 1.0, in.along));
    pbr_input.frag_coord = in.position;
    pbr_input.world_position = in.world_position;
    let normal = normalize(in.world_normal);
    pbr_input.world_normal = normal;
    pbr_input.N = normal;
    pbr_input.V = calculate_view(in.world_position, false);

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
