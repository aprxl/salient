// Plotting-table pieces: a disc base, a brass pole and a stamped card sign,
// or a flat chit for things that move. One quad per piece, composed here.

const SELECTED = 1u;
const BUILDING = 4u;
const DOT = 8u;
const COUNTER = 16u;
const MINE = 32u;
const UNIT = 64u;
const FIRING = 128u;
const FADED = 256u;
const THEIRS = 512u;
const HUSH = 1024u;
const COUNT_SHIFT = 11u;

// Half extents of the quad in units of the sign's half width.
const LOW = vec2f(-2.1, -1.2);
const HIGH = vec2f(2.1, 4.0);

struct Varyings {
    @builtin(position) clip: vec4f,
    @location(0) p: vec2f,
    @location(1) @interpolate(flat) info: u32,
    @location(2) @interpolate(flat) unit: f32,
    // level, progress, health, lean
    @location(3) @interpolate(flat) state: vec4f,
}

@vertex
fn vertex(
    @builtin(vertex_index) index: u32,
    @location(0) anchor: vec3f,
    @location(1) unit: f32,
    @location(2) info: u32,
    @location(3) state: vec4f,
) -> Varyings {
    let corner = array<vec2f, 6>(
        vec2f(0.0, 0.0), vec2f(1.0, 0.0), vec2f(1.0, 1.0),
        vec2f(0.0, 0.0), vec2f(1.0, 1.0), vec2f(0.0, 1.0),
    )[index];
    var local = mix(LOW, HIGH, corner);
    if ((info >> 16u) & UNIT) != 0u {
        local = mix(vec2f(-2.4, -2.1), vec2f(2.4, 3.6), corner);
    }
    var clip = project(anchor);
    clip = vec4f(clip.xy + local * unit / (globals.viewport.xy * 0.5) * clip.w, clip.zw);
    return Varyings(clip, local, info, unit, state);
}

struct Paint {
    color: vec3f,
    alpha: f32,
}

fn over(under: Paint, color: vec3f, alpha: f32) -> Paint {
    let a = clamp(alpha, 0.0, 1.0);
    let out = a + under.alpha * (1.0 - a);
    let mixed = (color * a + under.color * under.alpha * (1.0 - a)) / max(out, 1e-4);
    return Paint(mixed, out);
}

fn fill(d: f32, px: f32) -> f32 {
    return clamp(0.5 - d / px, 0.0, 1.0);
}

fn ellipse(p: vec2f, r: vec2f) -> f32 {
    return (length(p / r) - 1.0) * min(r.x, r.y);
}

fn rect(p: vec2f, half_size: vec2f, round: f32) -> f32 {
    let d = abs(p) - half_size + round;
    return length(max(d, vec2f(0.0))) + min(max(d.x, d.y), 0.0) - round;
}

// The outline of each family of sign.
fn sign_shape(kind: u32, p: vec2f) -> f32 {
    switch kind {
        // City, hospital: an arched card.
        case 4u, 6u: {
            let body = rect(p + vec2f(0.0, 0.22), vec2f(1.12, 0.76), 0.06);
            let arch = ellipse(p - vec2f(0.0, 0.5), vec2f(1.12, 0.66));
            return min(body, arch);
        }
        // Base, outpost, silo: a shield.
        case 5u, 7u, 8u: {
            let body = rect(p - vec2f(0.0, 0.14), vec2f(1.1, 0.86), 0.1);
            let point = dot(vec2f(abs(p.x), -p.y), normalize(vec2f(0.6, 1.0))) - 1.02;
            return max(min(body, max(abs(p.x) - 1.1, abs(p.y + 0.55) - 0.6)), point);
        }
        // Tank, warship: a heavy square counter.
        case 9u, 10u: {
            return rect(p, vec2f(1.26, 0.96), 0.14);
        }
        // Flak Tower: a round boss, like a gun pit seen from above.
        case 12u: {
            return length(p) - 1.14;
        }
        // Spawn: a swallow-tailed pennant.
        case 11u: {
            let body = rect(p, vec2f(1.2, 0.92), 0.04);
            let notch = 0.55 - p.x + abs(p.y) * 0.9 - 1.0;
            return max(body, -(notch + 0.0));
        }
        // Trade and industry: a card with clipped corners.
        default: {
            let body = rect(p, vec2f(1.15, 0.95), 0.03);
            let chamfer = (abs(p.x) + abs(p.y) - 1.8) * 0.7071;
            return max(body, chamfer);
        }
    }
}

fn icon(kind: u32, p: vec2f, lod: f32) -> f32 {
    if max(abs(p.x), abs(p.y)) > 1.0 { return 0.0; }
    let tile = vec2f(f32(kind % 4u), f32(kind / 4u));
    let uv = (tile + 0.5 + p * vec2f(0.5, -0.5) / 1.14) / 4.0;
    return textureSampleLevel(icon_map, clamped, uv, lod).r;
}

// A numeral from seven strokes, about one unit high.
fn digit(n: u32, p: vec2f) -> f32 {
    // Top, upper right, lower right, foot, lower left, upper left, middle.
    var lit = array<u32, 10>(63u, 6u, 91u, 79u, 102u, 109u, 125u, 7u, 127u, 111u)[n];
    var d = 10.0;
    for (var i = 0u; i < 7u; i++) {
        if (lit & (1u << i)) == 0u { continue; }
        let centre = array<vec2f, 7>(
            vec2f(0.0, 0.42), vec2f(0.24, 0.21), vec2f(0.24, -0.21), vec2f(0.0, -0.42),
            vec2f(-0.24, -0.21), vec2f(-0.24, 0.21), vec2f(0.0, 0.0),
        )[i];
        let flat_stroke = i == 0u || i == 3u || i == 6u;
        let half_size = select(vec2f(0.09, 0.28), vec2f(0.31, 0.09), flat_stroke);
        d = min(d, rect(p - centre, half_size, 0.04));
    }
    return d;
}

fn turned(p: vec2f, angle: f32) -> vec2f {
    let c = cos(angle);
    let s = sin(angle);
    return vec2f(c * p.x + s * p.y, -s * p.x + c * p.y);
}

// The block a model is carved from: an arrow for a tank, a hull for a ship.
fn block(q: vec2f, ship: bool) -> f32 {
    if ship {
        let lens = max(length(q - vec2f(0.0, 1.25)) - 2.15, length(q + vec2f(0.0, 1.25)) - 2.15);
        return max(lens, -q.x - 1.55);
    }
    let body = rect(q + vec2f(0.1, 0.0), vec2f(1.55, 0.98), 0.1);
    let nose = dot(vec2f(q.x, abs(q.y)), vec2f(0.6, 0.8)) - 1.12;
    return max(body, nose);
}

// A carved table model: never mistaken for a sign on a pole.
fn model(p: vec2f, kind: u32, nation: u32, flags: u32, facing: f32, health: f32, unit: f32) -> vec4f {
    let px = 1.0 / unit;
    let time = globals.eye.w;
    let ink = srgb(30.0, 22.0, 16.0);
    let card = srgb(240.0, 230.0, 200.0);
    let gold = srgb(255.0, 214.0, 96.0);
    let theirs = (flags & THEIRS) != 0u;
    var team = globals.palette[nation].rgb;
    if theirs { team = mix(team, vec3f(luma(team)) * vec3f(0.95, 0.9, 0.8), 0.3) * 0.82; }
    let ship = kind == 10u;
    let mine = (flags & MINE) != 0u;
    let selected = (flags & SELECTED) != 0u;
    var out = Paint(vec3f(0.0), 0.0);

    let ground = vec2f(p.x, p.y / 0.75);
    let q = turned(ground, facing);
    // Shadow thrown on the table, and the ring of the chosen piece.
    let thrown = block(turned(ground - vec2f(0.4, -0.45), facing), ship);
    out = over(out, vec3f(0.0), (1.0 - smoothstep(-0.2, 0.45, thrown)) * 0.5);
    // Ours stand in a pool of light.
    if mine {
        let pool = ellipse(p, vec2f(2.2, 1.65));
        out = over(out, srgb(255.0, 244.0, 205.0), (1.0 - smoothstep(-1.1, 0.1, pool)) * 0.55);
    }
    if selected {
        // A broad white and gold ring that breathes.
        let beat = 0.07 * sin(time * 5.0);
        let ring = abs(ellipse(p, vec2f(2.1, 1.6) + beat));
        let wide = max(0.2, 2.6 * px);
        out = over(out, ink, fill(ring - wide - 1.4 * px, px));
        out = over(out, gold, fill(ring - wide, px));
        out = over(out, srgb(255.0, 255.0, 250.0), fill(ring - wide * 0.45, px));
    }
    // The side of the block, then its painted top.
    let low = block(turned(vec2f(p.x, (p.y + 0.34) / 0.75), facing), ship);
    let top = block(q, ship);
    if mine {
        out = over(out, ink, fill(min(low, top) - max(0.34, 3.4 * px), px));
        out = over(out, srgb(255.0, 236.0, 160.0), fill(min(low, top) - max(0.25, 2.4 * px), px));
    }
    out = over(out, ink, fill(min(low, top) - 0.13, px));
    out = over(out, srgb(92.0, 58.0, 32.0), fill(low, px));
    let grain = noise_level(q * vec2f(0.08, 0.5)).r;
    out = over(out, ink, fill(top - 0.07, px));
    out = over(out, select(ink, gold, mine), fill(top, px));
    out = over(out, team * (0.78 + grain * 0.4), fill(top + 0.17, px));

    if ship {
        // Deck, two turrets with their guns, and a funnel.
        let deck = rect(q, vec2f(1.05, 0.22), 0.2);
        out = over(out, ink, fill(deck - 0.1, px));
        out = over(out, card, fill(deck, px));
        for (var i = 0; i < 2; i++) {
            let at = select(-0.72, 0.68, i == 1);
            let gun = rect(q - vec2f(at + 0.38, 0.0), vec2f(0.34, 0.075), 0.03);
            let turret = length(q - vec2f(at, 0.0)) - 0.29;
            out = over(out, ink, fill(min(gun, turret) - 0.1, px));
            out = over(out, card, fill(min(gun, turret), px));
        }
        out = over(out, ink, fill(length(q) - 0.22, px));
    } else {
        // Tracks, hull, turret and a long barrel.
        let tracks = rect(vec2f(q.x + 0.18, abs(q.y) - 0.55), vec2f(0.98, 0.2), 0.14);
        out = over(out, ink, fill(tracks - 0.06, px));
        out = over(out, card, fill(length(vec2f(fract(q.x * 2.6) - 0.5, (abs(q.y) - 0.55) * 2.6)) - 0.24, px * 2.6) * fill(tracks, px) * 0.8);
        let hull = rect(q + vec2f(0.2, 0.0), vec2f(0.85, 0.36), 0.1);
        out = over(out, ink, fill(hull - 0.09, px));
        out = over(out, card, fill(hull, px));
        let barrel = rect(q - vec2f(0.82, 0.0), vec2f(0.72, 0.09), 0.03);
        let turret = length(q + vec2f(0.22, 0.0)) - 0.35;
        out = over(out, ink, fill(min(barrel, turret) - 0.1, px));
        out = over(out, card, fill(min(barrel, turret), px));
        out = over(out, team * 0.9, fill(turret + 0.19, px));
    }

    if (flags & FIRING) != 0u {
        let muzzle = turned(vec2f(1.85, 0.0), -facing) * vec2f(1.0, 0.75);
        let d = p - muzzle;
        let spikes = abs(fract((atan2(d.y, d.x) + time * 9.0) * 1.27) - 0.5) * 2.0;
        let kick = 0.6 + 0.4 * step(0.5, fract(time * 7.0));
        let star = length(d) - (0.22 + 0.5 * spikes * spikes) * kick;
        out = over(out, srgb(188.0, 44.0, 20.0), fill(star - 0.1, px));
        out = over(out, srgb(255.0, 200.0, 70.0), fill(star, px));
        out = over(out, card, fill(length(d) - 0.17 * kick, px));
    }

    // Our pennant in the nation's ink, standing high over everything.
    if mine {
    let foot = turned(vec2f(-0.95, 0.0), -facing) * vec2f(1.0, 0.75);
    let pole = rect(p - foot - vec2f(0.0, 1.35), vec2f(0.06, 1.35), 0.03);
    out = over(out, ink, fill(pole - 0.07, px));
    out = over(out, gold, fill(pole, px));
    let f = p - foot - vec2f(0.06, 2.3);
    let wave = sin(f.x * 5.0 - time * 5.0) * 0.07 * clamp(f.x, 0.0, 1.0);
    let along = vec2f(f.x, f.y - wave);
    var flag = max(-along.x, dot(vec2f(along.x, abs(along.y)), normalize(vec2f(0.45, 1.3))) - 0.43);
    if ship {
        // Swallow-tailed, for the navy.
        flag = max(rect(along - vec2f(0.6, 0.0), vec2f(0.6, 0.4), 0.02), 0.34 - (1.2 - along.x) - abs(along.y) * 0.9);
    }
    out = over(out, ink, fill(flag - 0.11, px));
    out = over(out, card, fill(flag - 0.03, px));
    out = over(out, team * 1.08, fill(flag + 0.09, px));
    }

    // Over the piece in hand, an arrow that bobs.
    if selected {
        let a = p - vec2f(0.35, 2.75 + 0.14 * sin(time * 5.0));
        let tip = max(abs(a.x) * 0.9 - a.y * 0.75 - 0.1, a.y - 0.5);
        out = over(out, ink, fill(tip - 0.16, px));
        out = over(out, gold, fill(tip, px));
    }

    // Strength: ours always, others' once hurt.
    if !mine && !selected && health > 0.999 {
        return vec4f(out.color * out.alpha, out.alpha);
    }
    let bar = p - vec2f(0.0, -1.55);
    out = over(out, ink, fill(rect(bar, vec2f(1.25, 0.2), 0.05), px));
    out = over(out, card, fill(rect(bar, vec2f(1.15, 0.11), 0.02), px));
    let tone = mix(srgb(196.0, 42.0, 28.0), srgb(92.0, 150.0, 48.0), smoothstep(0.25, 0.75, health));
    out = over(out, tone, fill(rect(bar, vec2f(1.15, 0.11), 0.02), px) * fill(bar.x - (-1.15 + 2.3 * health), px));
    return vec4f(out.color * out.alpha, out.alpha);
}

@fragment
fn fragment(v: Varyings) -> @location(0) vec4f {
    // Premultiplied, so a faded piece is scaled as a whole.
    let faded = ((v.info >> 16u) & FADED) != 0u;
    let hushed = ((v.info >> 16u) & HUSH) != 0u;
    return piece(v) * select(1.0, 0.28, faded) * select(1.0, 0.66, hushed);
}

fn piece(v: Varyings) -> vec4f {
    let kind = v.info & 255u;
    let nation = (v.info >> 8u) & 255u;
    let flags = v.info >> 16u;
    let level = u32(v.state.x);
    let progress = v.state.y;
    let health = v.state.z;
    let p = v.p;
    let px = 1.0 / v.unit;
    let time = globals.eye.w;
    let selected = (flags & SELECTED) != 0u;
    let building = (flags & BUILDING) != 0u;

    let card = srgb(234.0, 222.0, 188.0);
    let ink = srgb(34.0, 26.0, 20.0);
    let brass = srgb(196.0, 156.0, 76.0);
    let gold = srgb(255.0, 214.0, 96.0);
    var team = globals.palette[nation].rgb;
    if nation == 0u { team = srgb(168.0, 150.0, 116.0); }
    let theirs = (flags & THEIRS) != 0u;
    if theirs { team = mix(team, vec3f(luma(team)) * vec3f(0.95, 0.9, 0.8), 0.24) * 0.86; }
    let pale = luma(team) > 0.27;

    // Paper grain and wear, fixed to each piece.
    let seed = v.state.w * 7.31;
    let grain = noise_level(p * 0.21 + vec2f(seed, seed * 1.7)).r;
    let speck = noise_level(p * 0.83 + vec2f(seed * 2.3, seed)).g;

    if (flags & UNIT) != 0u {
        return model(p, kind, nation, flags, v.state.x, health, v.unit);
    }

    var out = Paint(vec3f(0.0), 0.0);

    if (flags & DOT) != 0u {
        // Crowded out: a small token keeps its place.
        let d = length(p);
        out = over(out, vec3f(0.0), fill(ellipse(p - vec2f(0.28, -0.24), vec2f(1.05, 0.85)), 0.5) * 0.4);
        out = over(out, ink, fill(d - 0.95, px));
        out = over(out, card, fill(d - 0.76, px));
        out = over(out, team * (0.92 + grain * 0.16), fill(d - 0.54, px));
        return vec4f(out.color * out.alpha, out.alpha);
    }

    let counter = (flags & COUNTER) != 0u;
    let sq = 0.40 + 0.18 * globals.up.w;

    if counter {
        let c = p - vec2f(0.0, 0.42);
        let size = vec2f(1.12, 0.86);
        out = over(out, vec3f(0.0), (1.0 - smoothstep(-0.1, 0.45, rect(c - vec2f(0.36, -0.42), size, 0.2))) * 0.42);
        out = over(out, ink, fill(rect(c + vec2f(0.0, 0.22), size + 0.08, 0.2), px));
        out = over(out, team * 0.42, fill(rect(c + vec2f(0.0, 0.2), size, 0.16), px));
        let d = rect(c, size, 0.16);
        out = over(out, ink, fill(d - 0.09, px));
        out = over(out, card * (0.9 + grain * 0.2), fill(d, px));
        let tint = team * (0.9 + grain * 0.2);
        out = over(out, tint, fill(d + 0.17, px));
        if pale {
            out = over(out, mix(tint, card, 0.6), fill(d + 0.3, px));
        }
        let stamp = icon(kind, c / vec2f(0.74), log2(max(128.0 / (v.unit * 1.5), 1.0)));
        let cover = smoothstep(0.5 - px * 2.5, 0.5 + px * 2.5, stamp);
        out = over(out, select(card, ink, pale), cover * (0.86 + 0.14 * step(speck, 0.66)));
        if selected {
            out = over(out, gold, fill(abs(d - 0.2) - 0.09, px));
        }
        return vec4f(out.color * out.alpha, out.alpha);
    }

    // The soft shadow the lamp throws.
    let shade = ellipse(p - vec2f(0.55, -0.16), vec2f(1.3, 1.3 * sq));
    out = over(out, vec3f(0.0), (1.0 - smoothstep(-0.45, 0.22, shade)) * 0.5);

    if selected {
        let beat = 0.07 * sin(time * 5.0);
        let ring = abs(ellipse(p + vec2f(0.0, 0.1), vec2f(1.85, 1.85 * sq) + beat));
        let wide = max(0.2, 2.4 * px);
        out = over(out, ink, fill(ring - wide - 1.4 * px, px));
        out = over(out, gold, fill(ring - wide, px));
        out = over(out, srgb(255.0, 255.0, 250.0), fill(ring - wide * 0.45, px));
    }

    // Base: a turned wooden foot with a painted brass top.
    let r = vec2f(0.95, 0.95 * sq);
    let lower = min(ellipse(p + vec2f(0.0, 0.26), r), max(abs(p.x) - r.x, abs(p.y + 0.13) - 0.13));
    out = over(out, ink, fill(lower - 0.08, px));
    out = over(out, srgb(96.0, 62.0, 36.0) * (0.8 + 0.5 * smoothstep(0.8, -0.8, p.x)), fill(lower, px));
    let top = ellipse(p, r);
    out = over(out, brass * (0.85 + 0.35 * smoothstep(0.7, -0.7, p.x)), fill(top, px));
    out = over(out, team * 0.9, fill(ellipse(p, r * 0.72), px));
    out = over(out, ink, fill(ellipse(p, r * 0.2), px) * 0.8);

    // Pole.
    let pole = rect(p - vec2f(0.0, 0.92), vec2f(0.1, 0.92), 0.05);
    out = over(out, ink, fill(pole - 0.07, px));
    out = over(out, brass * (1.3 - 0.6 * smoothstep(-0.1, 0.1, p.x)), fill(pole, px));

    // The sign, pinned a little askew.
    let lean = (fract(seed) - 0.5) * 0.11;
    let s = sin(lean);
    let c = cos(lean);
    let q = mat2x2f(c, s, -s, c) * (p - vec2f(0.0, 2.38));
    let worn = (speck - 0.5) * 0.07;
    let d = sign_shape(kind, q) + worn * 0.6;
    out = over(out, vec3f(0.0), fill(sign_shape(kind, q - vec2f(0.2, -0.2)), px * 3.0) * 0.3);
    // The player's signs carry a gilt rim.
    let mine = (flags & MINE) != 0u;
    if mine && !selected {
        out = over(out, ink, fill(d - 0.3, px));
        out = over(out, gold, fill(d - 0.21, px));
    }
    out = over(out, select(ink, gold, selected), fill(d - select(0.11, 0.2, selected), px));
    out = over(out, card * (0.86 + grain * 0.28), fill(d, px));
    var field = team * (0.84 + grain * 0.34);
    var stamp_ink = select(card, ink, pale);
    // A dark stamp needs light paper under it: pale inks are washed out
    // towards the card and keep their full strength as a frame.
    let frame = team * (0.84 + grain * 0.34);
    if pale { field = mix(field, card, 0.6); }
    if building && level == 0u {
        // Still pencilled in on kraft paper.
        let hatch = step(0.5, fract((q.x + q.y) * 2.6));
        field = mix(srgb(186.0, 160.0, 116.0), srgb(160.0, 136.0, 98.0), hatch);
        stamp_ink = srgb(72.0, 60.0, 48.0);
    }
    // Far off the paper margin thins to give the stamp room.
    let margin = mix(0.17, 0.08, globals.up.w);
    out = over(out, field, fill(d + margin, px));
    if pale && !building {
        out = over(out, frame, fill(d + margin, px) * fill(-(d + margin + 0.15), px));
    }
    // Ink catches unevenly where the stamp was rocked.
    out = over(out, ink, fill(abs(d + margin) - 0.035, px) * 0.45);
    let lod = log2(max(128.0 / (v.unit * 1.6), 1.0));
    let at = (q - vec2f(0.0, select(0.0, 0.1, kind == 5u || kind == 7u || kind == 8u)))
        / mix(0.8, 0.94, globals.up.w);
    let stamp = icon(kind, at, lod);
    let cover = smoothstep(0.5 - px * 2.2, 0.5 + px * 2.2, stamp);
    let inked = 0.8 + 0.2 * smoothstep(0.7, 0.55, speck) + (grain - 0.5) * 0.2;
    out = over(out, stamp_ink, cover * inked * fill(d + 0.1, px));
    // Scuffed corners.
    let scuff = smoothstep(0.62, 0.8, grain) * smoothstep(-0.35, -0.05, d);
    out = over(out, card * 0.92, scuff * fill(d, px) * 0.55);

    // Level studs along the foot of the sign: gold ones count fives.
    if level > 0u && kind == 7u {
        // An outpost's level is read at a glance: fat pips on a dark plate.
        let wide = f32(min(level, 3u)) * 0.4 + 0.1;
        let plate = rect(p - vec2f(0.0, 1.22), vec2f(wide, 0.42), 0.16);
        out = over(out, ink, fill(plate, px));
        for (var i = 0u; i < min(level, 3u); i++) {
            let x = (f32(i) - f32(min(level, 3u) - 1u) * 0.5) * 0.8;
            out = over(out, gold, fill(length(p - vec2f(x, 1.22)) - 0.29, px));
        }
    } else if level > 0u {
        let fives = min(level / 5u, 4u);
        let ones = min(level - fives * 5u, 5u - fives);
        let count = fives + ones;
        for (var i = 0u; i < count; i++) {
            let x = (f32(i) - f32(count - 1u) * 0.5) * 0.5;
            let stud = length(p - vec2f(x, 1.3));
            let five = i < fives;
            out = over(out, ink, fill(stud - 0.27, px));
            out = over(out, select(brass * 1.25, srgb(232.0, 74.0, 40.0), five), fill(stud - 0.18, px));
            out = over(out, card, fill(length(p - vec2f(x - 0.05, 1.35)) - 0.05, px) * 0.8);
        }
    }

    // How many of its sort are folded into this sign.
    let count = (flags >> COUNT_SHIFT) & 15u;
    if count > 1u {
        let at = p - vec2f(1.15, 3.05);
        out = over(out, card, fill(length(at) - 0.82, px));
        out = over(out, ink, fill(length(at) - 0.7, px));
        out = over(out, card, fill(digit(count, at), px));
    }

    // Ledger strip: construction progress or damage.
    if building || health < 0.999 {
        let value = select(health, progress, building);
        let bar = p - vec2f(0.0, 3.68);
        out = over(out, ink, fill(rect(bar, vec2f(1.2, 0.2), 0.03), px));
        out = over(out, card, fill(rect(bar, vec2f(1.1, 0.11), 0.01), px));
        var tone = gold;
        if !building { tone = mix(srgb(190.0, 44.0, 30.0), srgb(98.0, 140.0, 54.0), health); }
        let to = -1.1 + 2.2 * value;
        out = over(out, tone, fill(rect(bar, vec2f(1.1, 0.11), 0.01), px) * fill(bar.x - to, px));
    }

    if out.alpha <= 0.003 { discard; }
    return vec4f(out.color * out.alpha, out.alpha);
}
