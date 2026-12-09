// Terrain: a camera-centred grid displaced on the GPU from the render land
// field, wrapped around the planet, shaded with layered PBR materials chosen
// by the level's landscape style.

import bevy_pbr::render::{
    view_transformations::position_world_to_clip,
    forward_io::{VertexOutput, FragmentOutput},
    pbr_types::{PbrInput, pbr_input_new},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing, calculate_view},
    mesh_types::MESH_FLAGS_SHADOW_RECEIVER_BIT,
    mesh_view_bindings::view,
};
import super::common::{globe_point, globe_rotate, field_uv, periodic_fbm, WORLD_CELLS};

const LAYER_COUNT: i32 = 8;
const LAYER_GRASS: i32 = 0;
const LAYER_SAND: i32 = 1;
const LAYER_DIRT: i32 = 2;
const LAYER_ROCK: i32 = 3;
const LAYER_SNOW: i32 = 4;
const LAYER_GRAVEL: i32 = 5;
const LAYER_ASH: i32 = 6;
const LAYER_MOSS: i32 = 7;

// Texture repeats per map cell, close up and far away. Both divide the map
// a whole number of times so the tiling survives the wrap.
const NEAR_TILING: f32 = 1.0;
const FAR_TILING: f32 = 23.0 / 128.0;

struct TerrainParams {
    // Map position (cells) at the top of the planet.
    focus: vec2<f32>,
    // Map position of the mesh's local origin; snapped to the mesh lattice.
    origin: vec2<f32>,
    radius: f32,
    time: f32,
    // Height (cells) of the last entry of the style ramps.
    ramp_height: f32,
    field_texels_per_cell: f32,
    water_deep: vec4<f32>,
    water_shallow: vec4<f32>,
    // Mean linear albedo of each material layer.
    layer_mean: array<vec4<f32>, 8>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> params: TerrainParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var field_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var field_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var ramp_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var ramp_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var layer_albedo: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var layer_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var layer_normal: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var layer_orh: texture_2d_array<f32>;
// How hot each cell's ground is, 0 to 1 (`terrain.rs`).
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var heat_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var heat_sampler: sampler;

struct TerrainVertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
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
    out.world_normal = globe_rotate(local, normalize(vec3<f32>(-field.g, 1.0, -field.b)), params.radius);
    out.uv = cell;
    return out;
}

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// What the surface is made of at one point.
struct Surface {
    albedo: vec3<f32>,
    // How the fine detail tilts the surface, in the flat map frame (x east,
    // y up, z south); added to the land's own normal.
    tilt: vec3<f32>,
    occlusion: f32,
    roughness: f32,
}

// One projection of a layer's textures.
struct Texels {
    albedo: vec3<f32>,
    normal: vec3<f32>,
    orh: vec3<f32>,
}

fn sample_layer(layer: i32, uv: vec2<f32>) -> Texels {
    let dx = dpdx(uv);
    let dy = dpdy(uv);
    var t: Texels;
    t.albedo = textureSampleGrad(layer_albedo, layer_sampler, uv, layer, dx, dy).rgb;
    t.normal = textureSampleGrad(layer_normal, layer_sampler, uv, layer, dx, dy).rgb * 2.0 - 1.0;
    t.orh = textureSampleGrad(layer_orh, layer_sampler, uv, layer, dx, dy).rgb;
    return t;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let cell = in.uv;
    let field = textureSample(field_texture, field_sampler, field_uv(cell, params.field_texels_per_cell));
    let height = field.r;
    let shore = field.a;
    let local = cell - params.focus;
    let slope = length(field.gb);
    let distance = length(in.world_position.xyz - view.world_position);

    // --- What the style says this altitude looks like -----------------------
    // Like the original's displacement map, noise keeps the bands of colour
    // from following the contour lines exactly.
    let band_noise = periodic_fbm(cell, 0.25) - 0.5;
    let patch_noise = periodic_fbm(cell + vec2<f32>(37.0, 11.0), 0.0625) - 0.5;
    let ramp_height = max(height, 0.0) + (band_noise * 0.22 + patch_noise * 0.12) * smoothstep(0.0, 0.3, height);
    let ramp_u = clamp(ramp_height / params.ramp_height, 0.0, 1.0);
    let style_color = pow(textureSampleLevel(ramp_texture, ramp_sampler, vec2<f32>(ramp_u, 0.5 / 3.0), 0.0).rgb, vec3<f32>(2.2));
    let w_low = textureSampleLevel(ramp_texture, ramp_sampler, vec2<f32>(ramp_u, 1.5 / 3.0), 0.0);
    let w_high = textureSampleLevel(ramp_texture, ramp_sampler, vec2<f32>(ramp_u, 2.5 / 3.0), 0.0);
    var weights = array<f32, 8>(w_low.r, w_low.g, w_low.b, w_low.a, w_high.r, w_high.g, w_high.b, w_high.a);

    // --- What the shape of the land adds -----------------------------------
    // Soft ground does not hold on steep faces: bare rock shows through.
    let cliff = smoothstep(0.75, 1.5, slope + band_noise * 0.3);
    var moved = 0.0;
    for (var i = 0; i < LAYER_COUNT; i++) {
        if i != LAYER_ROCK && i != LAYER_ASH && i != LAYER_GRAVEL {
            moved += weights[i] * cliff;
            weights[i] *= 1.0 - cliff;
        }
    }
    weights[LAYER_ROCK] += moved * 0.75;
    weights[LAYER_DIRT] += moved * 0.25;
    // Under water everything turns to sand and silt.
    let under = smoothstep(0.02, -0.12, height);
    for (var i = 0; i < LAYER_COUNT; i++) {
        weights[i] *= 1.0 - under;
    }
    weights[LAYER_SAND] += under * 0.7;
    weights[LAYER_GRAVEL] += under * 0.3;

    // --- Sample and blend the layers ---------------------------------------
    let uv_near = cell * NEAR_TILING;
    let uv_far = cell * FAR_TILING + vec2<f32>(0.37, 0.71);
    let dx_near = dpdx(uv_near);
    let dy_near = dpdy(uv_near);
    let dx_far = dpdx(uv_far);
    let dy_far = dpdy(uv_far);
    let far = smoothstep(12.0, 45.0, distance);

    // Steep faces are textured from the side as well, so that nothing
    // smears down a cliff.
    let base = normalize(vec3<f32>(-field.g, 1.0, -field.b));
    var side = pow(abs(base), vec3<f32>(4.0));
    side = side / (side.x + side.y + side.z);
    let uv_side_x = vec2<f32>(cell.y, -height) * NEAR_TILING;
    let uv_side_z = vec2<f32>(cell.x, -height) * NEAR_TILING;

    var surface: Surface;
    surface.albedo = vec3<f32>(0.0);
    surface.tilt = vec3<f32>(0.0);
    surface.occlusion = 0.0;
    surface.roughness = 0.0;
    var total = 0.0;
    var best = 0.0;
    // First pass: heights, so layers can interlock instead of cross-fading.
    var scores = array<f32, 8>(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    var tops = array<Texels, 8>();
    for (var i = 0; i < LAYER_COUNT; i++) {
        if weights[i] < 0.004 {
            continue;
        }
        tops[i].albedo = textureSampleGrad(layer_albedo, layer_sampler, uv_near, i, dx_near, dy_near).rgb;
        tops[i].normal = textureSampleGrad(layer_normal, layer_sampler, uv_near, i, dx_near, dy_near).rgb * 2.0 - 1.0;
        tops[i].orh = textureSampleGrad(layer_orh, layer_sampler, uv_near, i, dx_near, dy_near).rgb;
        scores[i] = weights[i] + tops[i].orh.b * 0.35 * min(weights[i] * 4.0, 1.0);
        best = max(best, scores[i]);
    }
    for (var i = 0; i < LAYER_COUNT; i++) {
        let b = max(scores[i] - (best - 0.18), 0.0);
        if b <= 0.0 || weights[i] < 0.004 {
            continue;
        }
        let mean = params.layer_mean[i].rgb;
        var near_albedo = tops[i].albedo * side.y;
        var orh = tops[i].orh * side.y;
        var tilt = vec3<f32>(tops[i].normal.x, 0.0, tops[i].normal.y) * side.y;
        if side.x > 0.02 {
            let t = sample_layer(i, uv_side_x);
            near_albedo += t.albedo * side.x;
            orh += t.orh * side.x;
            tilt += vec3<f32>(0.0, -t.normal.y, t.normal.x) * side.x;
        } else {
            near_albedo += tops[i].albedo * side.x;
            orh += tops[i].orh * side.x;
        }
        if side.z > 0.02 {
            let t = sample_layer(i, uv_side_z);
            near_albedo += t.albedo * side.z;
            orh += t.orh * side.z;
            tilt += vec3<f32>(t.normal.x, -t.normal.y, 0.0) * side.z;
        } else {
            near_albedo += tops[i].albedo * side.z;
            orh += tops[i].orh * side.z;
        }
        let far_albedo = textureSampleGrad(layer_albedo, layer_sampler, uv_far, i, dx_far, dy_far).rgb;
        // Large scale variation hides the repetition of the small scale.
        // On cliffs the far copy would smear, so it fades out there.
        let macro_tone = mix(vec3<f32>(1.0), far_albedo / mean, 0.6 * side.y);
        var albedo = mix(near_albedo * macro_tone, mix(near_albedo, far_albedo, side.y), far);

        // Pull the layer's colour to what the style paints here, keeping the
        // texture's own variation. Rock on cliffs keeps more of itself.
        var wanted = style_color;
        var strength = 0.9;
        if i == LAYER_ROCK {
            let own = mean * (luminance(style_color) / max(luminance(mean), 1e-3));
            wanted = mix(style_color, own, 0.45 * cliff) * mix(1.0, 0.8, cliff);
        }
        albedo *= mix(vec3<f32>(1.0), clamp(wanted / mean, vec3<f32>(0.0), vec3<f32>(6.0)), strength);

        surface.albedo += albedo * b;
        surface.tilt += tilt * b;
        surface.occlusion += orh.r * b;
        surface.roughness += orh.g * b;
        total += b;
    }
    surface.albedo /= total;
    surface.tilt /= total;
    surface.occlusion /= total;
    surface.roughness /= total;

    // Broad, gentle variation in tone.
    surface.albedo *= 1.0 + patch_noise * 0.25;

    // Wet at the waterline; below it, sand lit through the water.
    let wet = smoothstep(0.045, 0.0, height);
    surface.albedo *= mix(1.0, 0.7, wet);
    surface.roughness = mix(surface.roughness, 0.3, wet * 0.8);
    let depth_tint = smoothstep(0.0, -0.6, height);
    surface.albedo = mix(surface.albedo, params.water_shallow.rgb, depth_tint * 0.6);

    // Hot ground: charred, and glowing through cracks that crawl as it
    // seethes; dimmer as it cools.
    let heat = textureSample(heat_texture, heat_sampler, cell / WORLD_CELLS).r;
    let seethe = periodic_fbm(cell + vec2<f32>(params.time * 0.05, -params.time * 0.03), 2.0);
    let cracks = smoothstep(0.42, 0.5, seethe) * (1.0 - smoothstep(0.5, 0.6, seethe));
    let char_ = smoothstep(0.0, 0.25, heat);
    surface.albedo = mix(surface.albedo, vec3<f32>(0.035, 0.028, 0.024), char_);
    surface.roughness = mix(surface.roughness, 0.9, char_);
    let glow = vec3<f32>(1.0, 0.32, 0.05) * heat * heat * (0.06 + 1.5 * cracks + 0.12 * seethe);

    // --- Shade ------------------------------------------------------------
    let detail = mix(1.0, 0.35, far);
    let flat_normal = normalize(base + surface.tilt * detail);
    let normal = globe_rotate(local, flat_normal, params.radius);

    var pbr_input: PbrInput = pbr_input_new();
    pbr_input.flags = MESH_FLAGS_SHADOW_RECEIVER_BIT;
    pbr_input.material.base_color = vec4<f32>(surface.albedo, 1.0);
    pbr_input.material.perceptual_roughness = clamp(surface.roughness, 0.08, 1.0);
    pbr_input.material.reflectance = vec3<f32>(0.35);
    pbr_input.diffuse_occlusion = vec3<f32>(mix(1.0, surface.occlusion, 0.8));
    // Alpha zero: a colour on screen, not lit by exposure (see water.wesl).
    pbr_input.material.emissive = vec4<f32>(glow * 2.0, 0.0);
    pbr_input.frag_coord = in.position;
    pbr_input.world_position = in.world_position;
    pbr_input.world_normal = normal;
    pbr_input.N = normal;
    pbr_input.V = calculate_view(in.world_position, false);

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
