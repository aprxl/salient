// Draped lines of constant screen width: frontiers, missile trails, movement
// paths. One instance per straight segment, with round ends.

const BORDER = 0u;
const TRAIL = 1u;
const AHEAD = 2u;
const PATH = 3u;
const WARHEAD = 4u;

struct Varyings {
    @builtin(position) clip: vec4f,
    // Pixels along the segment and across it.
    @location(0) local: vec2f,
    // World distance along the line.
    @location(1) s: f32,
    @location(2) @interpolate(flat) ids: u32,
    @location(3) @interpolate(flat) length: f32,
    @location(4) @interpolate(flat) half_width: f32,
    @location(5) @interpolate(flat) period: f32,
    @location(6) @interpolate(flat) param: f32,
    // 0 draws the inked casing, 1 the colour. Layering all casings first
    // keeps one segment's rim from cutting into the next.
    @location(7) @interpolate(flat) layer: u32,
    // How hard this stretch of frontier is being fought over.
    @location(8) @interpolate(flat) hot: f32,
}

fn heat_at(cell: vec2f) -> f32 {
    let at = clamp(vec2i(cell), vec2i(0), vec2i(globals.map.xy) - 1);
    let stamp = textureLoad(heat_map, at, 0).r;
    return clamp(1.0 - (globals.eye.w - stamp) / HEAT_SECONDS, 0.0, 1.0);
}

@vertex
fn vertex(
    @builtin(vertex_index) index: u32,
    @location(0) a: vec3f,
    @location(1) s0: f32,
    @location(2) b: vec3f,
    @location(3) s1: f32,
    @location(4) ids: u32,
    @location(5) param: f32,
) -> Varyings {
    let corner = array<vec2f, 6>(
        vec2f(0.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
        vec2f(0.0, -1.0), vec2f(1.0, 1.0), vec2f(0.0, 1.0),
    )[index % 6u];
    let kind = (ids >> 16u) & 255u;
    let first = ids & 255u;
    let second = (ids >> 8u) & 255u;
    // Pull draped lines towards the eye so coarse terrain cannot swallow them.
    let pa = a + (globals.eye.xyz - a) * select(0.0, 0.012, kind == BORDER || kind == PATH);
    let pb = b + (globals.eye.xyz - b) * select(0.0, 0.012, kind == BORDER || kind == PATH);
    let ca = project(pa);
    let cb = project(pb);
    let half_view = globals.viewport.xy * 0.5;
    let sa = ca.xy / ca.w * half_view;
    let sb = cb.xy / cb.w * half_view;
    let delta = sb - sa;
    let len = length(delta);
    let dir = select(vec2f(1.0, 0.0), delta / len, len > 1e-4);

    // Which screen side is the first nation's: its world side is (-dz, dx).
    let world_dir = b.xz - a.xz;
    let beside = (a + b) * 0.5 + vec3f(-world_dir.y, 0.0, world_dir.x);
    let cm = project((a + b) * 0.5);
    let cn = project(beside);
    var normal = vec2f(-dir.y, dir.x);
    if dot(cn.xy / cn.w - cm.xy / cm.w, normal) < 0.0 {
        normal = -normal;
    }

    let unit = globals.right.w * clamp(globals.viewport.y / 1080.0, 0.7, 2.0);
    let far = globals.up.w;
    let player = u32(globals.map.w);
    // Near to, a frontier is a fine line; it thickens as the map shrinks so
    // that it can still be read.
    var half_width = mix(3.1, 2.4, far);
    if kind == BORDER {
        let mine = player != 0u && (first == player || second == player);
        if second == 0u { half_width *= 0.6; }
        if mine { half_width *= mix(1.35, 1.8, far); }
    } else if kind == TRAIL {
        half_width = 3.4 * param;
    } else if kind == AHEAD {
        half_width = 1.5;
    } else if kind == PATH {
        half_width = 1.8;
    } else {
        half_width = 2.2 * param;
    }
    half_width *= unit;
    var hot = 0.0;
    if kind == BORDER && second != 0u && !allied(first, second) {
        let cell = (a.xz + b.xz) * 0.5 + globals.map.xy * 0.5;
        for (var i = 0; i < 4; i++) {
            let off = array<vec2f, 4>(vec2f(2.0, 0.0), vec2f(-2.0, 0.0), vec2f(0.0, 2.0), vec2f(0.0, -2.0))[i];
            hot = max(hot, heat_at(cell + off));
        }
        hot = smoothstep(0.25, 0.8, hot);
        // Our own fighting is the strongest line on the map.
        let ours = player != 0u && (first == player || second == player);
        if !ours { hot *= 0.45; }
        half_width *= 1.0 + hot * select(0.1 + 0.3 * far, 0.25 + 0.55 * far, ours);
    }
    let reach = half_width + 2.0;

    // Dashes are a power of two of world units, so they stay put while the
    // zoom changes within a band.
    let pixels = globals.viewport.z / max(cm.w, 1.0);
    let period = exp2(ceil(log2(max(27.0 * unit, half_width * 5.0) / pixels)));

    let end = select(ca, cb, corner.x > 0.5);
    let base = select(sa, sb, corner.x > 0.5);
    let along = select(-reach, reach, corner.x > 0.5);
    let screen = base + dir * along + normal * corner.y * reach;
    let clip = vec4f(screen / half_view * end.w, end.z, end.w);
    let extra = along / max(len, 1.0) * (s1 - s0);
    return Varyings(
        clip,
        vec2f(select(0.0, len, corner.x > 0.5) + along, corner.y * reach),
        select(s0, s1, corner.x > 0.5) + extra,
        ids,
        len,
        half_width,
        period,
        param,
        index / 6u,
        hot,
    );
}

@fragment
fn fragment(v: Varyings) -> @location(0) vec4f {
    let kind = (v.ids >> 16u) & 255u;
    let first = v.ids & 255u;
    let second = (v.ids >> 8u) & 255u;
    let past = v.local.x - clamp(v.local.x, 0.0, v.length);
    let d = length(vec2f(past, v.local.y));
    let w = v.half_width;
    let outer = clamp(w + 0.5 - d, 0.0, 1.0);
    // The inked casing takes the outer part of the width.
    let core = clamp(w - 1.35 * globals.right.w + 0.5 - d, 0.0, 1.0);
    let time = globals.eye.w;
    let player = u32(globals.map.w);
    var casing = srgb(30.0, 24.0, 20.0);
    var color = vec3f(0.0);
    let step_s = fwidth(v.s);
    var alpha = outer;
    if alpha <= 0.0 { discard; }

    if kind == BORDER {
        let ca = globals.palette[first].rgb;
        let cb = globals.palette[second].rgb;
        let mine = player != 0u && (first == player || second == player);
        if second == 0u {
            color = ca * 1.08;
        } else if allied(first, second) {
            // Continuous, each half on its own nation's side.
            color = select(cb, ca, v.local.y > 0.0) * 1.1;
            let spine = clamp(1.3 - abs(v.local.y), 0.0, 1.0);
            color = mix(color, srgb(246.0, 238.0, 214.0), spine);
        } else {
            // Alternate the two inks, one period each.
            let phase = v.s / v.period;
            let edge = max(step_s / v.period, 1e-4);
            let wave = abs(fract(phase * 0.5) - 0.5) * 2.0;
            let t = clamp((wave - 0.5) / edge + 0.5, 0.0, 1.0);
            color = mix(ca, cb, t) * 1.12 + vec3f(0.015);
        }
        alpha = core;
        if mine {
            // The player's own frontiers are gilt-edged.
            alpha = clamp(w - 2.7 * globals.right.w + 0.5 - d, 0.0, 1.0);
        }
        if v.layer == 0u {
            color = casing;
            alpha = outer;
            if mine {
                let gilt = clamp(w - 1.0 * globals.right.w + 0.5 - d, 0.0, 1.0);
                color = mix(casing, srgb(255.0, 214.0, 104.0), gilt);
            }
            if v.hot > 0.0 {
                // A live front burns along its casing.
                let flicker = 0.75 + 0.25 * sin(time * 7.0 - v.s * 0.35);
                color = mix(color, srgb(232.0, 130.0, 28.0) * (0.75 + 0.35 * flicker), v.hot);
            }
        }
    } else if kind == TRAIL {
        // Exhaust: soft and ragged behind, hot just behind the head.
        let churn = noise_level(vec2f(v.s * 1.7 + v.local.x / 170.0, v.local.y / 60.0 + time * 0.2)).r;
        let soft = 1.0 - smoothstep(w * 0.25, w, d + (churn - 0.5) * w * 1.6);
        let young = smoothstep(0.55, 1.0, v.s);
        color = mix(srgb(120.0, 108.0, 96.0), srgb(236.0, 226.0, 204.0), churn);
        color = mix(color, srgb(255.0, 176.0, 70.0), young * (1.0 - smoothstep(0.0, w, d)));
        alpha = soft * clamp(v.s * 1.2, 0.0, 0.85);
    } else if kind == AHEAD {
        let on = step(fract(v.s / (v.period * 1.6)), 0.55);
        color = srgb(120.0, 24.0, 18.0);
        alpha = outer * on * 0.8;
    } else if kind == PATH {
        let on = step(fract((v.s - time * v.period * 1.4) / (v.period * 1.7)), 0.6);
        color = mix(globals.palette[first].rgb, srgb(255.0, 244.0, 214.0), 0.55);
        alpha = core * on * 0.85;
        if v.layer == 0u {
            color = srgb(34.0, 26.0, 20.0);
            alpha = outer * on * 0.6;
        }
    } else {
        color = mix(srgb(150.0, 40.0, 16.0), srgb(255.0, 236.0, 190.0), core);
        alpha = outer * clamp(v.s, 0.0, 1.0);
    }
    return vec4f(color * alpha, alpha);
}
