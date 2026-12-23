// Trees, rocks and tufts.

struct Varyings {
    @builtin(position) clip: vec4f,
    @location(0) color: vec3f,
    @location(1) world: vec3f,
}

@vertex
fn vertex(
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec3f,
    @location(3) base: vec3f,
    @location(4) scale: f32,
    @location(5) angle: f32,
    @location(6) shade: f32,
) -> Varyings {
    let cell = base.xz + globals.map.xy * 0.5;
    let at = clamp(vec2i(cell), vec2i(0), vec2i(globals.map.xy) - 1);
    let held = textureLoad(owner_map, at, 0).rg;

    // Grow in as the view approaches. Strikes clear the ground.
    let range = globals.viewport.z / 4.5;
    var size = scale * (1.0 - smoothstep(range * 0.72, range, distance(base, globals.eye.xyz)));
    let kind = held.g & 3u;
    if kind == 2u { size = 0.0; }
    let burnt = kind == 1u;
    if burnt { size *= 0.55; }

    let s = sin(angle);
    let c = cos(angle);
    let turn = mat3x3f(vec3f(c, 0.0, s), vec3f(0.0, 1.0, 0.0), vec3f(-s, 0.0, c));
    var p = turn * position * size;
    // A little life in the wind.
    p.x += sin(globals.eye.w * 1.4 + base.x * 0.7 + base.z * 0.4) * 0.035 * p.y * p.y;
    let world = base + p;
    let n = turn * normal;

    let sun = normalize(globals.sun.xyz);
    let lit = max(dot(n, sun), 0.0);
    let shadow = textureSampleLevel(geo_map, clamped, cell / globals.map.xy, 0.0).b;
    let light = (0.52 + 0.86 * lit * mix(0.4, 1.0, shadow)) * mix(0.72, 1.06, clamp(position.y * 1.4, 0.0, 1.0));
    var tone = color * shade;
    if burnt { tone = vec3f(luma(tone)) * vec3f(0.45, 0.36, 0.3); }
    // A breath of the owner's ink, so woods do not hide the territory.
    if held.r != 0u && held.r != WATER_OWNER {
        let ink = globals.palette[held.r].rgb;
        tone = mix(tone, ink * (0.25 + luma(tone) * 2.4), 0.16);
    }
    return Varyings(project(world), tone * light, world);
}

@fragment
fn fragment(v: Varyings) -> @location(0) vec4f {
    return vec4f(haze(v.color, v.world), 1.0);
}
