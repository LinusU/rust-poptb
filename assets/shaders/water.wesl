// The sea: a sheet at sea level wrapped around the planet. Depth, the
// shoreline and foam all come from the render land field, so the water
// follows any change to the land without knowing about it.

import bevy_pbr::render::{
    view_transformations::position_world_to_clip,
    forward_io::{VertexOutput, FragmentOutput},
    pbr_types::{PbrInput, pbr_input_new, STANDARD_MATERIAL_FLAGS_ALPHA_MODE_BLEND},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing, calculate_view},
    mesh_types::MESH_FLAGS_SHADOW_RECEIVER_BIT,
    mesh_view_bindings::view,
};
import super::common::{globe_point, globe_rotate, field_uv, periodic_fbm, PI, WORLD_CELLS};

struct WaterParams {
    focus: vec2<f32>,
    origin: vec2<f32>,
    radius: f32,
    time: f32,
    field_texels_per_cell: f32,
    _pad: f32,
    deep: vec4<f32>,
    shallow: vec4<f32>,
    sky: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> params: WaterParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var field_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var field_sampler: sampler;

struct WaterVertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

// One travelling wave. `n` is how many crests fit across the map along each
// axis; whole numbers keep the sea seamless across the map's edge.
// Returns (height, d/dx, d/dz).
fn wave(cell: vec2<f32>, n: vec2<f32>, amplitude: f32, speed: f32) -> vec3<f32> {
    let k = n * (2.0 * PI / WORLD_CELLS);
    let phase = dot(k, cell) - params.time * speed * sqrt(length(k));
    // Sharpened crests.
    let s = sin(phase);
    let c = cos(phase);
    let h = amplitude * (s + 0.25 * cos(2.0 * phase));
    let dh = amplitude * (c - 0.5 * sin(2.0 * phase));
    return vec3<f32>(h, dh * k.x, dh * k.y);
}

// Swell: the part of the sea's shape that moves the surface itself.
fn swell(cell: vec2<f32>) -> vec3<f32> {
    var w = wave(cell, vec2<f32>(23.0, 9.0), 0.022, 1.1);
    w += wave(cell, vec2<f32>(-13.0, 31.0), 0.016, 1.0);
    w += wave(cell, vec2<f32>(41.0, -27.0), 0.010, 1.2);
    return w;
}

// Ripples: only ever seen as shading.
fn ripples(cell: vec2<f32>) -> vec3<f32> {
    var w = wave(cell, vec2<f32>(97.0, 61.0), 0.0040, 1.3);
    w += wave(cell, vec2<f32>(-131.0, 83.0), 0.0032, 1.2);
    w += wave(cell, vec2<f32>(71.0, -157.0), 0.0028, 1.4);
    w += wave(cell, vec2<f32>(-211.0, -113.0), 0.0020, 1.3);
    w += wave(cell, vec2<f32>(293.0, 37.0), 0.0014, 1.5);
    w += wave(cell, vec2<f32>(-59.0, 331.0), 0.0012, 1.5);
    return w;
}

@vertex
fn vertex(v: WaterVertex) -> VertexOutput {
    var out: VertexOutput;
    let cell = params.origin + v.position.xz;
    let field = textureSampleLevel(field_texture, field_sampler, field_uv(cell, params.field_texels_per_cell), 0.0);
    let local = cell - params.focus;
    // The swell dies down in the shallows.
    let calm = smoothstep(0.0, -1.5, field.a);
    let world = globe_point(local, swell(cell).x * calm, params.radius);
    out.world_position = vec4<f32>(world, 1.0);
    out.position = position_world_to_clip(world);
    out.world_normal = globe_rotate(local, vec3<f32>(0.0, 1.0, 0.0), params.radius);
    out.uv = cell;
    return out;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let cell = in.uv;
    let field = textureSample(field_texture, field_sampler, field_uv(cell, params.field_texels_per_cell));
    let depth = -field.r;
    let offshore = -field.a;
    if depth < -0.05 {
        discard;
    }
    let local = cell - params.focus;
    let distance = length(in.world_position.xyz - view.world_position);

    let calm = smoothstep(0.0, 1.5, offshore);
    // Ripples blur into a rougher surface with distance instead of aliasing.
    let ripple_fade = 1.0 - smoothstep(15.0, 60.0, distance);
    let shape = swell(cell) * calm + ripples(cell) * mix(0.35, 1.0, calm) * ripple_fade;
    let flat_normal = normalize(vec3<f32>(-shape.y, 1.0, -shape.z));
    let normal = globe_rotate(local, flat_normal, params.radius);
    let V = calculate_view(in.world_position, false);
    let fresnel = 0.02 + 0.98 * pow(1.0 - max(dot(normal, V), 0.0), 5.0);

    // Body colour: light over the shallows, the style's deep colour further out.
    let murk = 1.0 - exp(-max(depth, 0.0) * 4.5);
    let body = mix(params.shallow.rgb, params.deep.rgb, smoothstep(0.1, 0.65, depth));

    // Foam: a broken line of froth where water meets land, and faint bands
    // that roll in behind it.
    let breakup = periodic_fbm(cell + vec2<f32>(params.time * 0.03, params.time * 0.011), 3.0);
    let lap = 0.5 + 0.5 * sin(params.time * 0.7 + breakup * 6.0);
    let roll = sin(offshore * 11.0 + params.time * 0.8 + breakup * 7.0) * 0.5 + 0.5;
    let bands = smoothstep(0.8, 1.0, roll) * (1.0 - smoothstep(0.05, 0.55, offshore)) * smoothstep(0.35, 0.65, breakup);
    let edge = (1.0 - smoothstep(0.0, 0.025 + 0.04 * lap * breakup, offshore)) * smoothstep(0.38, 0.62, breakup + 0.15 * lap);
    let foam = clamp(bands * 0.3 + edge * 0.5, 0.0, 1.0) * smoothstep(-0.02, 0.01, depth);

    let albedo = mix(body, vec3<f32>(0.9), foam);
    let alpha = clamp(max(murk * 0.92 + fresnel, foam), 0.0, 1.0) * smoothstep(-0.02, 0.005, depth);

    var pbr_input: PbrInput = pbr_input_new();
    pbr_input.flags = MESH_FLAGS_SHADOW_RECEIVER_BIT;
    pbr_input.material.flags = STANDARD_MATERIAL_FLAGS_ALPHA_MODE_BLEND;
    pbr_input.material.base_color = vec4<f32>(albedo, alpha);
    pbr_input.material.perceptual_roughness = mix(0.09, 0.3, 1.0 - ripple_fade) + foam * 0.6;
    pbr_input.material.reflectance = vec3<f32>(0.35);
    // What the calm sea mirrors: the sky. Alpha zero keeps it out of
    // exposure: it is a colour on screen, not a physical radiance.
    let sky = params.sky.rgb * 0.8 * fresnel * (1.0 - foam);
    pbr_input.material.emissive = vec4<f32>(sky, 0.0);
    // Without an environment map the ambient term mirrors plain white at
    // grazing angles; the sky reflection above stands in for it there.
    pbr_input.diffuse_occlusion = vec3<f32>(mix(1.0, 0.1, smoothstep(0.02, 0.5, fresnel)));
    pbr_input.frag_coord = in.position;
    pbr_input.world_position = in.world_position;
    pbr_input.world_normal = normal;
    pbr_input.N = normal;
    pbr_input.V = V;

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
