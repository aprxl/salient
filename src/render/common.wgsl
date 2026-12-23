struct Globals {
    view_proj: mat4x4f,
    // xyz eye, w time in seconds
    eye: vec4f,
    // xyz camera right, w interface scale
    right: vec4f,
    // xyz camera up, w how far out the view is, 0 near to 1 whole map
    up: vec4f,
    // width, height, focal length in pixels, setting index
    viewport: vec4f,
    // map width, map height, highest ground, player nation
    map: vec4f,
    // xyz towards the sun
    sun: vec4f,
    palette: array<vec4f, 64>,
    // Allied bitmask of each nation, low and high words.
    allies: array<vec4u, 64>,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var clamped: sampler;
@group(0) @binding(2) var tiled: sampler;
@group(0) @binding(3) var noise_map: texture_2d<f32>;
@group(0) @binding(4) var geo_map: texture_2d<f32>;
@group(0) @binding(5) var water_map: texture_2d<f32>;
@group(0) @binding(6) var albedo_map: texture_2d<f32>;
@group(0) @binding(7) var material_map: texture_2d<f32>;
@group(0) @binding(8) var owner_map: texture_2d<u32>;
@group(0) @binding(9) var heat_map: texture_2d<f32>;
@group(0) @binding(10) var edge_map: texture_2d<f32>;
@group(0) @binding(11) var icon_map: texture_2d<f32>;

const WATER_OWNER = 255u;
// Seconds a captured cell keeps glowing.
const HEAT_SECONDS = 2.0;

// Palette entries are written in sRGB and the targets encode on store.
fn srgb(r: f32, g: f32, b: f32) -> vec3f {
    return pow(vec3f(r, g, b) / 255.0, vec3f(2.2));
}

fn luma(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

fn noise(p: vec2f) -> vec4f {
    return textureSample(noise_map, tiled, p);
}

fn noise_level(p: vec2f) -> vec4f {
    return textureSampleLevel(noise_map, tiled, p, 0.0);
}

fn terrain_height(cell: vec2f) -> f32 {
    return textureSampleLevel(geo_map, clamped, cell / globals.map.xy, 0.0).r;
}

fn to_world(cell: vec2f, lift: f32) -> vec3f {
    let half = globals.map.xy * 0.5;
    return vec3f(cell.x - half.x, terrain_height(cell) + lift, cell.y - half.y);
}

fn project(world: vec3f) -> vec4f {
    return globals.view_proj * vec4f(world, 1.0);
}

fn allied(a: u32, b: u32) -> bool {
    let row = globals.allies[a & 63u];
    let word = select(row.x, row.y, b >= 32u);
    return (word & (1u << (b & 31u))) != 0u;
}

// Distance haze towards the dim operations room.
fn haze(color: vec3f, world: vec3f) -> vec3f {
    let d = distance(world, globals.eye.xyz);
    let reach = globals.map.x * 2.6;
    let k = clamp((d - reach * 0.55) / reach, 0.0, 0.55);
    return mix(color, srgb(24.0, 22.0, 22.0), k);
}
