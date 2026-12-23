// Painted ground: where a building would join or complete a cluster, and the
// ground each completed cluster stands on. Each square knows how deep its
// corners lie in the painted shape, so outlines run smoothly across squares.
// Drawn twice over: every fill first, then every outline.

struct Varyings {
    @builtin(position) clip: vec4f,
    // Position within the square, 0 to 1.
    @location(0) at: vec2f,
    @location(1) cell: vec2f,
    @location(2) @interpolate(flat) info: u32,
    @location(3) @interpolate(flat) inside: vec4f,
    @location(4) @interpolate(flat) other: vec4f,
    @location(5) @interpolate(flat) outline: u32,
}

@vertex
fn vertex(
    @builtin(vertex_index) index: u32,
    @location(0) cell: vec2f,
    @location(1) size: f32,
    @location(2) info: u32,
    @location(3) inside: vec4f,
    @location(4) other: vec4f,
) -> Varyings {
    // A square is small enough to lie on the ground as one piece.
    var corners = array<vec2f, 6>(
        vec2f(0.0, 0.0), vec2f(1.0, 0.0), vec2f(1.0, 1.0),
        vec2f(0.0, 0.0), vec2f(1.0, 1.0), vec2f(0.0, 1.0),
    );
    let at = corners[index % 6u];
    let p = cell + at * size;
    return Varyings(project(to_world(p, 0.3)), at, p, info, inside, other, index / 6u);
}

fn kind_ink(kind: u32) -> vec3f {
    switch kind {
        case 0u: { return srgb(240.0, 112.0, 24.0); }
        case 1u: { return srgb(48.0, 132.0, 240.0); }
        case 2u: { return srgb(24.0, 196.0, 176.0); }
        case 4u: { return srgb(252.0, 222.0, 40.0); }
        case 7u: { return srgb(116.0, 204.0, 44.0); }
        case 8u: { return srgb(180.0, 92.0, 230.0); }
        case 12u: { return srgb(236.0, 242.0, 250.0); }
        default: { return srgb(230.0, 190.0, 100.0); }
    }
}

// Smooth noise in 0..1, one bump to the unit.
fn grain(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let h = vec4f(
        dot(i, vec2f(12.99, 78.23)),
        dot(i + vec2f(1.0, 0.0), vec2f(12.99, 78.23)),
        dot(i + vec2f(0.0, 1.0), vec2f(12.99, 78.23)),
        dot(i + vec2f(1.0, 1.0), vec2f(12.99, 78.23)),
    );
    let v = fract(sin(h) * 4375.85);
    return mix(mix(v.x, v.y, u.x), mix(v.z, v.w, u.x), u.y);
}

fn across(corners: vec4f, at: vec2f) -> f32 {
    return mix(mix(corners.x, corners.y, at.x), mix(corners.z, corners.w, at.x), at.y);
}

@fragment
fn fragment(v: Varyings) -> @location(0) vec4f {
    let wash = v.info & 255u;
    let kind = (v.info >> 8u) & 255u;
    // The hand that painted it wandered a little.
    let wander = (grain(v.cell * 0.45) - 0.5) * 0.55 + (grain(v.cell * 1.3) - 0.5) * 0.2;
    let depth = across(v.inside, v.at) + wander;
    let other = across(v.other, v.at) + wander;
    // Screen pixels inside the outline.
    let slope = max(length(vec2f(dpdx(depth), dpdy(depth))), 0.0001);
    let inward = depth / slope;
    let cover = clamp(inward + 0.5, 0.0, 1.0);
    let dark = srgb(24.0, 18.0, 10.0);

    // Broad stripes, the same size at any zoom.
    let slant = (v.clip.x + v.clip.y) / 14.0;
    let stripe = smoothstep(0.42, 0.5, abs(fract(slant) - 0.5) * -1.0 + 0.75);
    // Uneven, as if laid on with a dry brush.
    let brush = 0.82 + 0.36 * grain(vec2f(v.cell.x + v.cell.y, (v.cell.x - v.cell.y) * 5.0) * 0.22);

    var color: vec3f;
    var alpha: f32;
    var line: vec3f;
    var width: f32;
    if wash == 0u {
        color = mix(srgb(96.0, 70.0, 30.0), srgb(255.0, 246.0, 208.0), stripe);
        alpha = mix(0.2, 0.34, stripe);
        line = srgb(255.0, 246.0, 208.0);
        width = 2.2;
    } else if wash == 1u {
        color = mix(srgb(30.0, 140.0, 58.0), srgb(196.0, 255.0, 150.0), stripe);
        alpha = mix(0.46, 0.66, stripe);
        line = srgb(232.0, 255.0, 214.0);
        width = 3.5;
    } else if wash == 3u {
        color = kind_ink(kind);
        alpha = mix(0.34, 0.1, smoothstep(0.3, 4.0, depth)) * brush;
        line = color;
        width = 3.5;
    } else {
        color = kind_ink(kind);
        // Pooled along the edge, thin in the middle.
        alpha = mix(0.44, 0.17, smoothstep(0.3, 3.2, depth)) * brush;
        line = color;
        width = 4.0;
    }

    if v.outline == 0u {
        // One fill to a pixel, so that overlapping colours never mix.
        let hidden = select(other > depth, other > 0.0, wash == 0u);
        if hidden {
            discard;
        }
        return vec4f(color * alpha, alpha) * cover;
    }
    let on_line = cover * clamp(width - inward + 0.5, 0.0, 1.0);
    let casing = clamp(inward - width + 0.5, 0.0, 1.0) * clamp(width + 1.8 - inward + 0.5, 0.0, 1.0);
    // A dark hair outside as well, to part it from pale ground.
    let shade = (1.0 - cover) * clamp(inward + 2.0, 0.0, 1.0);
    let paint = vec4f(line, 1.0) * (0.96 * on_line);
    let under = vec4f(dark, 1.0) * (0.62 * casing + 0.5 * shade);
    return paint + under * (1.0 - paint.a);
}
