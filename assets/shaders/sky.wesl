// The sky backdrop: the style's cloud image wrapped around the viewer.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::view,
};

struct SkyParams {
    haze: vec4<f32>,
    time: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> params: SkyParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var cloud_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var cloud_sampler: sampler;

const PI: f32 = 3.14159265;

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    let d = normalize(in.world_position.xyz - view.world_position);
    // Longitude and latitude; whole numbers of repeats keep the image
    // continuous all the way round. The poles pinch, but one is behind the
    // planet and the other is rarely looked at.
    let longitude = atan2(d.z, d.x) / (2.0 * PI);
    let latitude = asin(clamp(d.y, -1.0, 1.0)) / PI;
    let drift = params.time * 0.0015;
    let near = textureSampleLevel(cloud_texture, cloud_sampler, vec2<f32>(longitude * 3.0 + drift, latitude * 3.0), 0.0).rgb;
    // A second, larger and slower copy breaks up the repetition.
    let far = textureSampleLevel(cloud_texture, cloud_sampler, vec2<f32>(longitude * 2.0 - drift * 0.6 + 0.37, latitude * 2.0 + 0.21), 0.0).rgb;
    var color = mix(near, far, 0.4);
    // Brighter towards the horizon, deeper overhead and far below.
    let horizon = 1.0 - abs(d.y);
    color = mix(color * 0.55, mix(color, params.haze.rgb, 0.25) * 1.15, smoothstep(0.2, 1.0, horizon));

    var out: FragmentOutput;
    out.color = vec4<f32>(color, 1.0);
    return out;
}
