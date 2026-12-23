// The wooden table, the sides of the map slab and its brass-cornered frame.

const WOOD = 0u;
const FRAME = 1u;
const BRASS = 2u;
const EDGE = 3u;

struct Varyings {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) @interpolate(flat) surface: u32,
}

@vertex
fn vertex(
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) surface: u32,
) -> Varyings {
    var p = position;
    // The slab's paper edge follows the land it was cut from.
    if surface == EDGE && position.y > -0.5 {
        p.y = terrain_height(position.xz + globals.map.xy * 0.5);
    }
    return Varyings(project(p), p, normal, surface);
}

@fragment
fn fragment(v: Varyings) -> @location(0) vec4f {
    let p = v.world;
    let scale = globals.map.x / 1280.0;
    let half = globals.map.xy * 0.5;
    // Grain runs along x, along the length of each plank.
    var q = p.xz / scale;
    if abs(v.normal.x) > 0.5 { q = p.zy / scale; }
    if abs(v.normal.z) > 0.5 { q = p.xy / scale; }
    let plank = floor(q.y / 118.0);
    let shift = fract(plank * 0.618) * 900.0;
    let warp = noise(vec2f((q.x + shift) / 640.0, q.y / 210.0)).r;
    let fibre = noise(vec2f((q.x + shift) / 900.0, q.y / 34.0 + warp * 2.2)).g;
    let fine = noise(vec2f(q.x / 160.0, q.y / 9.0)).b;
    var color = mix(srgb(70.0, 42.0, 26.0), srgb(122.0, 80.0, 46.0), fibre * 0.8 + (fract(plank * 0.377) * 0.3));
    color *= 0.86 + fine * 0.3;
    let seam = abs(fract(q.y / 118.0 - 0.5) - 0.5) * 118.0;
    color *= 1.0 - (1.0 - smoothstep(0.5, 2.6, seam)) * 0.5;

    // Distance outwards from the edge of the printed sheet.
    let beyond = max(abs(p.x) - half.x, abs(p.z) - half.y) / (globals.map.x * 0.016);
    let brushed = noise(q / 23.0).a;
    if v.surface == FRAME {
        // Dark polished walnut with a brass stringing let into it.
        color = color * 0.45 + srgb(34.0, 14.0, 8.0) * 0.35;
        if v.normal.y > 0.5 {
            let bevel = smoothstep(0.0, 0.16, beyond) * (1.0 - smoothstep(0.84, 1.0, beyond));
            color *= 0.6 + 0.55 * bevel;
            let inlay = 1.0 - smoothstep(0.045, 0.075, abs(beyond - 0.52));
            color = mix(color, srgb(190.0, 150.0, 76.0) * (0.7 + brushed * 0.5), inlay);
        }
    } else if v.surface == BRASS {
        // Polished on the high spots, brown in the hollows.
        let tarnish = smoothstep(0.42, 0.72, noise(q / 71.0).r);
        let metal = mix(srgb(150.0, 112.0, 48.0), srgb(84.0, 62.0, 34.0), tarnish * 0.7);
        color = metal * (0.86 + brushed * 0.28);
        // Measured inwards from the outer corner, in strap widths.
        let rim = globals.map.x * 0.016;
        let wide = rim * 1.24;
        let at = (half + rim * 1.12 - abs(p.xz)) / wide;
        let long = 4.4 / 1.24;
        // Signed distance to the outline: two arms with rounded ends and a
        // slanted gusset, negative inside.
        let end_x = length(max(vec2f(at.x - (long - 0.5), abs(at.y - 0.5)), vec2f(0.0, 0.0))) - 0.5;
        let end_y = length(max(vec2f(at.y - (long - 0.5), abs(at.x - 0.5)), vec2f(0.0, 0.0))) - 0.5;
        let arm_x = select(max(-at.y, max(at.y - 1.0, -at.x)), end_x, at.x > long - 0.5);
        let arm_y = select(max(-at.x, max(at.x - 1.0, -at.y)), end_y, at.y > long - 0.5);
        let gusset = max((at.x + at.y - 2.9) * 0.707, max(1.0 - at.x, 1.0 - at.y));
        let edge = min(min(arm_x, arm_y), gusset);
        if edge > 0.02 { discard; }
        if v.normal.y > 0.5 {
            color *= 1.0 + 0.45 * (1.0 - smoothstep(0.03, 0.11, -edge));
            color *= 1.0 - 0.45 * (1.0 - smoothstep(0.012, 0.035, abs(edge + 0.2)));
            for (var i = 0; i < 3; i++) {
                let screw = array<vec2f, 3>(vec2f(0.62, 0.62), vec2f(long - 0.55, 0.5), vec2f(0.5, long - 0.55))[i];
                let off = (at - screw) / 0.27;
                let r = length(off);
                if r < 1.35 {
                    // A shadowed seat, a domed head and its slot.
                    let lit = dot(off * sign(p.xz), vec2f(-0.7, -0.7));
                    let head = metal * (1.0 + 0.6 * lit * min(r, 1.0));
                    let slot = 1.0 - smoothstep(0.1, 0.2, abs(dot(off, vec2f(0.8, -0.6))));
                    color = mix(color, metal * 0.3, 1.0 - smoothstep(1.1, 1.35, r));
                    color = mix(color, mix(head, metal * 0.22, slot), 1.0 - smoothstep(0.92, 1.02, r));
                }
            }
        } else {
            color *= 0.62;
        }
    } else if v.surface == EDGE {
        // Layers of pasted card under the printed sheet.
        let layer = fract(p.y * 1.3 + noise(q / 60.0).r * 0.6);
        color = srgb(186.0, 170.0, 132.0) * (0.8 + 0.3 * step(0.25, layer));
    }

    let sun = normalize(globals.sun.xyz);
    var light = 0.55 + 0.75 * max(dot(v.normal, sun), 0.0);
    if v.surface == WOOD {
        // Shadow of the slab and frame, falling away from the sun.
        let rim = globals.map.x * 0.016;
        let q2 = abs(p.xz + sun.xz * 9.0 * scale) - half - rim;
        let out = length(max(q2, vec2f(0.0))) + min(max(q2.x, q2.y), 0.0);
        light *= mix(0.35, 1.0, smoothstep(-2.0, 34.0 * scale, out));
        // Lamp falloff.
        let r = length(p.xz / (half * 2.3));
        light *= 1.08 - smoothstep(0.35, 1.25, r) * 0.82;
    }
    let view = normalize(globals.eye.xyz - p);
    let gloss = pow(max(dot(v.normal, normalize(view + sun)), 0.0), 40.0);
    let shine = select(0.07, 0.16 + 0.3 * noise(q / 47.0).g, v.surface == BRASS);
    return vec4f(haze(color * light + vec3f(gloss * shine) * vec3f(1.0, 0.85, 0.6), p), 1.0);
}
