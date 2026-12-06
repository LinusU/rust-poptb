// Shared by every shader that draws on the planet.

const PI: f32 = 3.14159265;
const WORLD_CELLS: f32 = 128.0;

// Places a point `local` cells from the view focus, `h` above sea level, on a
// planet of the given radius whose top is at the origin.
fn globe_point(local: vec2<f32>, h: f32, radius: f32) -> vec3<f32> {
    let d = length(local);
    let theta = min(d / radius, PI);
    let dir = local / max(d, 1e-5);
    let r = radius + h;
    return vec3<f32>(dir.x * sin(theta) * r, cos(theta) * r - radius, dir.y * sin(theta) * r);
}

// Rotates a vector from the flat map frame into the planet's frame at `local`.
fn globe_rotate(local: vec2<f32>, v: vec3<f32>, radius: f32) -> vec3<f32> {
    let d = length(local);
    if d < 1e-5 {
        return v;
    }
    let theta = min(d / radius, PI);
    let dir = local / d;
    let axis = vec3<f32>(dir.y, 0.0, -dir.x);
    return v * cos(theta) + cross(axis, v) * sin(theta) + axis * dot(axis, v) * (1.0 - cos(theta));
}

// Texture coordinate of a map position in the render land field.
fn field_uv(cell: vec2<f32>, texels_per_cell: f32) -> vec2<f32> {
    return cell / WORLD_CELLS + 0.5 / (WORLD_CELLS * texels_per_cell);
}

fn hash21(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn hash22(p: vec2<f32>) -> vec2<f32> {
    var q = fract(vec3<f32>(p.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yzx + 33.33);
    return fract((q.xx + q.yz) * q.zy);
}

fn wrap(p: vec2<f32>, period: f32) -> vec2<f32> {
    return p - period * floor(p / period);
}

// Value noise in 0..1 that repeats every `period` lattice cells, so it is
// seamless across the edge of the map.
fn periodic_noise(p: vec2<f32>, period: f32) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(wrap(i, period));
    let b = hash21(wrap(i + vec2<f32>(1.0, 0.0), period));
    let c = hash21(wrap(i + vec2<f32>(0.0, 1.0), period));
    let d = hash21(wrap(i + vec2<f32>(1.0, 1.0), period));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// Four octaves of `periodic_noise`; `cell` in map cells, `scale` lattice
// cells per map cell (128 * scale must be a whole number).
fn periodic_fbm(cell: vec2<f32>, scale: f32) -> f32 {
    var sum = 0.0;
    var amplitude = 0.5;
    var s = scale;
    for (var i = 0; i < 4; i++) {
        sum += amplitude * periodic_noise(cell * s + vec2<f32>(f32(i) * 17.0, f32(i) * 5.0), WORLD_CELLS * s);
        amplitude *= 0.5;
        s *= 2.0;
    }
    return sum / 0.9375;
}
