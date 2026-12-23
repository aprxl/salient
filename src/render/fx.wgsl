// Fighting and strikes, as instanced sprites.

const DASH = 0u;
const EMBER = 1u;
const SWARM = 2u;
const FLASH = 3u;
const SHOCK = 4u;
const SMOKE = 5u;
const FIRE = 6u;
const DEBRIS = 7u;
const RETICLE = 8u;
const HEAD = 9u;
const BLOB = 10u;
const HATCH = 11u;
const SCORCH = 12u;
const ARROW = 13u;
const GLOW = 14u;
const CHEVRON = 15u;
const MUSHROOM = 17u;

struct Varyings {
    @builtin(position) clip: vec4f,
    @location(0) p: vec2f,
    @location(1) @interpolate(flat) kind: u32,
    // age, seed, nation, world radius
    @location(2) @interpolate(flat) state: vec4f,
}

fn lifetime(kind: u32) -> f32 {
    switch kind {
        case 0u: { return 1.5; }
        case 1u: { return 1.7; }
        case 2u: { return 1.8; }
        case 3u: { return 0.5; }
        case 4u: { return 1.4; }
        case 5u: { return 6.0; }
        case 6u: { return 1.7; }
        case 7u: { return 1.5; }
        case 12u: { return 9.0; }
        case 17u: { return 5.2; }
        default: { return 1.0e6; }
    }
}

@vertex
fn vertex(
    @builtin(vertex_index) index: u32,
    @location(0) position: vec3f,
    @location(1) birth: f32,
    @location(2) direction: vec2f,
    @location(3) size: f32,
    @location(4) kind: u32,
    @location(5) nation: u32,
    @location(6) seed: f32,
) -> Varyings {
    let age = globals.eye.w - birth;
    let life = lifetime(kind);
    var out = Varyings(vec4f(0.0, 0.0, -1.0, 1.0), vec2f(0.0), kind, vec4f(age, seed, f32(nation), size));
    if age < 0.0 || age > life || size <= 0.0 { return out; }
    let k = age / life;
    let draped = kind == SHOCK || kind == RETICLE || kind == HATCH || kind == SCORCH
        || kind == GLOW || kind == CHEVRON;
    let n = select(1u, 12u, draped);
    let cell = index / 6u;
    let corner = array<vec2f, 6>(
        vec2f(0.0, 0.0), vec2f(1.0, 0.0), vec2f(1.0, 1.0),
        vec2f(0.0, 0.0), vec2f(1.0, 1.0), vec2f(0.0, 1.0),
    )[index % 6u];
    let p = (vec2f(f32(cell % n), f32(cell / n)) + corner) / f32(n) * 2.0 - 1.0;
    out.p = p;

    let reach = distance(position, globals.eye.xyz);
    let pixel = reach / globals.viewport.z;
    let scale = globals.right.w;
    var centre = position;
    var world = position;

    let ground = draped || kind == DASH || kind == SWARM || kind == BLOB || kind == ARROW;
    if ground {
        var half_size = vec2f(size);
        var along = vec2f(1.0, 0.0);
        if kind == DASH {
            along = direction;
            let long = max(size, pixel * 6.0 * scale);
            half_size = vec2f(long, long * 0.55);
            centre += vec3f(direction.x, 0.0, direction.y) * (age * 2.6 - 1.4);
        } else if kind == SWARM {
            let wander = vec2f(sin(age * 7.0 + seed * 40.0), cos(age * 9.0 + seed * 23.0)) * 0.45;
            let go = direction * (age * 2.2 - 1.2) + wander;
            centre += vec3f(go.x, 0.0, go.y);
            half_size = vec2f(max(size, pixel * 2.6 * scale));
        } else if kind == CHEVRON {
            // Constant on screen, marching the way the attack goes.
            along = direction;
            let long = pixel * 8.0 * scale * (0.65 + 0.35 * min(size, 1.0));
            half_size = vec2f(long, long * 0.95);
            let step = fract(globals.eye.w * 0.9 + seed);
            centre += vec3f(direction.x, 0.0, direction.y) * long * (step * 1.8 - 1.0);
            out.state = vec4f(step, seed, f32(nation), size);
        } else if kind == GLOW {
            half_size = vec2f(max(size, pixel * 15.0 * scale));
        } else if kind == ARROW {
            along = direction;
            half_size = vec2f(max(size, pixel * 7.0 * scale));
        } else if kind == SHOCK {
            half_size = vec2f(size * (0.15 + 0.85 * (1.0 - (1.0 - k) * (1.0 - k))));
        } else if kind == RETICLE {
            half_size = vec2f(max(size, pixel * 11.0 * scale));
        }
        let side = vec2f(-along.y, along.x);
        let off = along * p.x * half_size.x + side * p.y * half_size.y;
        let at = centre.xz + off + globals.map.xy * 0.5;
        world = to_world(at, 0.35);
        // Keep flat art above the coarse mesh.
        world += (globals.eye.xyz - world) * 0.012;
        if kind != CHEVRON { out.state.w = half_size.x; }
    } else {
        var half_size = size;
        if kind == EMBER {
            centre += vec3f(sin(age * 5.0 + seed * 30.0) * 0.4, age * 1.8, direction.y * age);
            half_size = max(size * (1.0 - k), pixel * 2.0 * scale);
        } else if kind == SMOKE {
            let drift = direction * (1.0 - exp(-age * 1.3));
            centre += vec3f(drift.x + age * 0.5, age * size * 0.22 + (1.0 - exp(-age * 2.0)) * size, drift.y);
            half_size = size * (0.55 + 1.1 * sqrt(k));
        } else if kind == FIRE {
            let drift = direction * (1.0 - exp(-age * 3.0));
            centre += vec3f(drift.x, (1.0 - exp(-age * 2.0)) * size * 1.1, drift.y);
            half_size = size * (0.45 + 0.75 * sqrt(k));
        } else if kind == DEBRIS {
            let speed = length(direction);
            centre += vec3f(direction.x * age, speed * 1.5 * age - speed * 1.4 * age * age, direction.y * age);
            half_size = max(size, pixel * 1.8 * scale);
        } else if kind == FLASH {
            half_size = max(size * (0.45 + 0.55 * sqrt(k)), pixel * 14.0 * scale);
        } else if kind == HEAD {
            half_size = max(size, pixel * 4.6 * sqrt(size) * scale);
        } else if kind == MUSHROOM {
            // Stands on its foot: the quad's lower edge is at ground zero.
            half_size = max(size, pixel * 16.0 * scale);
            centre += globals.up.xyz * half_size;
        }
        var right = globals.right.xyz;
        var up = globals.up.xyz;
        if kind == HEAD {
            // Turned to its course across the screen.
            let r = right * direction.x + up * direction.y;
            up = up * direction.x - right * direction.y;
            right = r;
        }
        world = centre + (right * p.x + up * p.y) * half_size;
        // Pull billows forward so the ground does not slice them.
        world += normalize(globals.eye.xyz - world) * half_size * 0.9;
        out.state.w = half_size;
    }
    out.clip = project(world);
    return out;
}

// Signed distance to a cauliflower outline filling most of the sprite.
fn puff(p: vec2f, seed: f32) -> f32 {
    let a = atan2(p.y, p.x);
    let lumps = abs(sin(a * 3.5 + seed * 6.3)) * 0.13 + abs(sin(a * 2.0 - seed * 11.0)) * 0.07;
    return length(p) - (0.74 + lumps);
}

// A lobe of the mushroom cloud.
fn lobe(p: vec2f, at: vec2f, r: f32) -> f32 {
    return length(p - at) - r;
}

fn over(under: vec4f, color: vec3f, alpha: f32) -> vec4f {
    return vec4f(color, 1.0) * clamp(alpha, 0.0, 1.0) + under * (1.0 - clamp(alpha, 0.0, 1.0));
}

// Premultiplied output: alpha below the colour's share makes it glow.
@fragment
fn fragment(v: Varyings) -> @location(0) vec4f {
    let age = v.state.x;
    let seed = v.state.y;
    let nation = u32(v.state.z);
    let p = v.p;
    let r = length(p);
    let k = age / lifetime(v.kind);
    let churn = noise(p * 0.22 + vec2f(seed * 3.1, seed * 1.3 - age * 0.05)).r;
    let px = max(fwidth(p.x) + fwidth(p.y), 1e-4) * 0.7;
    let ink = srgb(30.0, 20.0, 14.0);
    var team = srgb(255.0, 180.0, 80.0);
    if nation != 0u { team = globals.palette[nation].rgb; }
    var out = vec4f(0.0);

    switch v.kind {
        case 0u: {
            // A chevron pushing forward, like a pencilled arrowhead.
            // Solid enough to read at a glance.
            let d = abs(p.x - 0.3 + abs(p.y) * 0.9) - 0.32;
            let inside = max(d, abs(p.y) - 0.72);
            let fade = smoothstep(0.0, 0.18, k) * (1.0 - smoothstep(0.6, 1.0, k));
            out = over(out, srgb(255.0, 236.0, 200.0), clamp((0.15 - inside) / px, 0.0, 1.0) * fade * 0.9);
            out = over(out, team * 1.2 + srgb(255.0, 170.0, 90.0) * max(0.0, p.x) * 0.35, clamp((0.0 - inside) / px, 0.0, 1.0) * fade);
        }
        case 1u: {
            let glow = exp(-r * r * 4.0) * (1.0 - k);
            out = vec4f(srgb(255.0, 170.0, 70.0) * glow * 1.5, glow * 0.35);
        }
        case 2u: {
            let fade = smoothstep(0.0, 0.15, k) * (1.0 - smoothstep(0.65, 1.0, k));
            out = over(out, ink, clamp((0.95 - r) / px, 0.0, 1.0) * fade);
            out = over(out, team * 1.2, clamp((0.6 - r) / px, 0.0, 1.0) * fade);
        }
        case 3u: {
            // A starburst, as a cartoonist draws a detonation.
            let angle = atan2(p.y, p.x) + seed * 6.3;
            let spike = abs(fract(angle * 1.75) - 0.5) * 2.0;
            let long = abs(fract(angle * 0.62 + 0.3) - 0.5) * 2.0;
            let grow = 0.45 + 0.55 * sqrt(k);
            let d = r - grow * (0.38 + 0.42 * spike * spike + 0.2 * long * spike);
            let fade = 1.0 - smoothstep(0.55, 1.0, k);
            out = over(out, srgb(188.0, 44.0, 20.0), clamp((0.06 - d) / px, 0.0, 1.0) * fade);
            out = over(out, srgb(255.0, 190.0, 52.0), clamp(-d / px, 0.0, 1.0) * fade);
            out = over(out, srgb(255.0, 248.0, 220.0), clamp((-0.16 - d) / px, 0.0, 1.0) * fade);
            let glow = exp(-r * r * 3.0) * fade * (1.0 - k) * step(r, 1.0);
            out += vec4f(srgb(255.0, 220.0, 150.0) * glow * 0.9, glow * 0.3);
        }
        case 4u: {
            // Two inked rings running out over the ground.
            let fade = 1.0 - smoothstep(0.45, 1.0, k);
            let wobble = (churn - 0.5) * 0.04;
            let thin = max(fwidth(r), 1e-4);
            for (var i = 0; i < 2; i++) {
                let at = select(0.93, 0.74, i == 1) + wobble;
                let wide = select(0.028, 0.012, i == 1) * (1.0 - k * 0.6);
                let d = abs(r - at) - wide;
                out = over(out, ink, clamp((max(thin, 0.008) * 1.4 - d) / thin, 0.0, 1.0) * fade);
                out = over(out, srgb(255.0, 240.0, 204.0), clamp(-d / thin, 0.0, 1.0) * fade);
            }
            let dust = smoothstep(0.55, 0.9, r) * (1.0 - smoothstep(0.9, 0.93, r));
            out = over(out, srgb(214.0, 186.0, 140.0), dust * fade * 0.3);
        }
        case 5u: {
            // A drawn smoke puff: scalloped, inked, lit from the upper left.
            let d = puff(p, seed);
            let fade = smoothstep(0.0, 0.06, k) * (1.0 - smoothstep(0.62, 1.0, k));
            var smoke = srgb(112.0, 100.0, 92.0);
            let lit = clamp((0.04 - puff((p - vec2f(-0.2, 0.22)) * 1.45, seed + 0.4)) / px, 0.0, 1.0);
            smoke = mix(smoke, srgb(186.0, 170.0, 148.0), lit);
            let shade = smoothstep(0.1, 0.35, dot(p, vec2f(0.6, -0.8)));
            let hatch = step(0.62, fract((p.x + p.y) * 4.5));
            smoke = mix(smoke, ink, shade * hatch * 0.45);
            smoke = mix(smoke, srgb(236.0, 112.0, 30.0), max(0.0, 0.7 - age * 0.45) * smoothstep(0.2, -0.6, p.y));
            out = over(out, ink, clamp((min(0.07, px * 2.2) - d) / px, 0.0, 1.0) * fade);
            out = over(out, smoke, clamp(-d / px, 0.0, 1.0) * fade);
        }
        case 6u: {
            // The same puff in flame tones, cooling to smoke.
            let d = puff(p, seed);
            let fade = 1.0 - smoothstep(0.6, 1.0, k);
            let cool = smoothstep(0.25, 0.85, k);
            let mid = clamp((0.02 - puff((p - vec2f(-0.14, 0.18)) * 1.4, seed + 0.3)) / px, 0.0, 1.0);
            let core = clamp((0.02 - puff((p - vec2f(-0.22, 0.28)) * 2.6, seed + 0.7)) / px, 0.0, 1.0);
            var flame = mix(srgb(198.0, 58.0, 22.0), srgb(70.0, 54.0, 48.0), cool);
            flame = mix(flame, mix(srgb(250.0, 148.0, 34.0), srgb(122.0, 98.0, 84.0), cool), mid);
            flame = mix(flame, mix(srgb(255.0, 236.0, 164.0), srgb(186.0, 160.0, 134.0), cool), core);
            out = over(out, ink, clamp((min(0.07, px * 2.2) - d) / px, 0.0, 1.0) * fade);
            out = over(out, flame, clamp(-d / px, 0.0, 1.0) * fade);
        }
        case 17u: {
            // One drawn mushroom cloud: a single outline round cap, stem and
            // skirt, so that it reads as one thing and not a heap of puffs.
            let rise = 1.0 - exp(-age * 2.4);
            let cap = vec2f(0.0, mix(-0.62, 0.44, rise));
            let s = 0.35 + 0.65 * sqrt(rise) + 0.05 * k;
            let wobble = (noise(p * 0.55 + vec2f(seed * 7.0, -age * 0.12)).g - 0.5) * 0.07;
            let q = (p - cap) / s;
            // The cap: a broad dome of lobes, flat underneath.
            var head = (length(q / vec2f(1.0, 0.56)) - 0.6) * 0.6;
            head = min(head, lobe(q, vec2f(-0.46, 0.02), 0.27));
            head = min(head, lobe(q, vec2f(0.47, 0.0), 0.26));
            head = min(head, lobe(q, vec2f(-0.2, 0.22), 0.28));
            head = min(head, lobe(q, vec2f(0.2, 0.24), 0.26));
            head = max(head, -q.y - 0.25 + 0.05 * sin(q.x * 13.0 + seed * 9.0)) * s;
            // The stem, spreading into a skirt at the foot.
            let up = clamp((p.y + 0.95) / max(cap.y + 0.95, 0.05), 0.0, 1.0);
            let width = 0.085 + 0.05 * up * up + 0.2 * exp(-(p.y + 0.95) * 9.0);
            let stem = max(abs(p.x + 0.025 * sin(p.y * 9.0 - age * 3.0)) - width, max(-0.95 - p.y, p.y - cap.y));
            // A collar of condensation round the neck.
            let collar = (length((p - vec2f(0.0, mix(-0.95, cap.y, 0.55))) / vec2f(3.6, 1.0)) - 0.07) * 1.0;
            let ring = max(collar, 0.25 - rise * 0.5);
            let d = min(min(head, stem), ring) + wobble;

            let fire = 1.0 - smoothstep(0.5, 2.1, age);
            var body = mix(srgb(150.0, 112.0, 92.0), srgb(214.0, 74.0, 26.0), fire);
            // Lit from the upper left, shaded and hatched beneath.
            let lit = smoothstep(0.02, -0.02, min(lobe(q, vec2f(-0.22, 0.2), 0.3), lobe(q, vec2f(0.22, 0.27), 0.17)) + wobble);
            body = mix(body, mix(srgb(226.0, 198.0, 166.0), srgb(255.0, 206.0, 96.0), fire), lit * step(head, stem));
            let under = smoothstep(0.02, -0.16, q.y) * step(head, 0.0);
            body = mix(body, mix(srgb(92.0, 68.0, 60.0), srgb(255.0, 170.0, 50.0), fire), under);
            let hatch = step(0.6, fract((p.x + p.y) * 13.0));
            body = mix(body, ink, hatch * 0.3 * max(under, smoothstep(0.02, 0.09, p.x) * step(stem, head)));
            // Curls where the cap rolls over on itself.
            let curl = min(abs(lobe(q, vec2f(-0.4, -0.05), 0.15)), abs(lobe(q, vec2f(0.4, -0.06), 0.15)));
            body = mix(body, ink, (1.0 - smoothstep(0.012, 0.012 + px, curl)) * step(q.y, -0.02) * step(head, -0.03) * 0.8);

            // It thins early, so the crater can be seen through it.
            let thin = 1.0 - 0.45 * smoothstep(1.7, 2.9, age);
            let fade = smoothstep(0.0, 0.05, k) * (1.0 - smoothstep(0.62, 1.0, k)) * thin;
            out = over(out, ink, clamp((min(0.028, px * 2.0) - d) / px, 0.0, 1.0) * fade);
            out = over(out, body, clamp(-d / px, 0.0, 1.0) * fade);
        }
        case 7u: {
            let fade = 1.0 - smoothstep(0.6, 1.0, k);
            out = over(out, ink, clamp((1.0 - r) / px, 0.0, 1.0) * fade);
            out = over(out, srgb(255.0, 150.0, 50.0), clamp((0.55 - r) / px, 0.0, 1.0) * fade * (1.0 - k));
        }
        case 8u: {
            // A red grease-pencil aiming mark; `seed` 1 is a light one.
            let pulse = 0.75 + 0.25 * sin(globals.eye.w * 6.0);
            let ring = 1.0 - smoothstep(0.035, 0.035 + px, abs(r - 0.82));
            let ticks = (1.0 - smoothstep(0.035, 0.035 + px, min(abs(p.x), abs(p.y))))
                * step(0.55, r) * step(r, 1.0);
            let alpha = max(ring, ticks) * pulse * select(1.0, 0.55, seed > 0.5);
            out = over(out, srgb(196.0, 30.0, 20.0), alpha);
        }
        case 9u: {
            // A dart with fins, nose along +x.
            let body = max(abs(p.y) - 0.22 * (1.0 - smoothstep(0.3, 0.95, p.x)), max(-0.6 - p.x, p.x - 0.95));
            let fins = max(abs(p.y) - (-0.15 - p.x) * 0.9, max(-0.75 - p.x, p.x + 0.2));
            let d = min(body, fins);
            let flame = exp(-length(vec2f((p.x + 0.78) * 2.2, p.y * 4.0)) * 2.4);
            out = vec4f(srgb(255.0, 170.0, 60.0) * flame * 1.6, flame * 0.4);
            out = over(out, ink, clamp((0.11 - d) / px, 0.0, 1.0));
            out = over(out, srgb(236.0, 226.0, 200.0), clamp(-d / px, 0.0, 1.0));
            out = over(out, srgb(178.0, 34.0, 24.0), clamp(-d / px, 0.0, 1.0) * step(0.45, p.x));
        }
        case 10u: {
            out = over(out, ink, (1.0 - smoothstep(0.2, 1.0, r)) * 0.55);
        }
        case 11u: {
            // The doomed area, hatched in red pencil.
            let grow = smoothstep(0.0, 1.2, age);
            let inside = 1.0 - smoothstep(0.97, 1.0, r);
            let stripes = smoothstep(0.30, 0.38, abs(fract((p.x + p.y) * 7.0 + churn * 0.4) - 0.5));
            let ring = 1.0 - smoothstep(0.012, 0.012 + px, abs(r - 0.975));
            let pulse = 0.8 + 0.2 * sin(globals.eye.w * 5.0 - r * 9.0);
            let turn = step(0.45, fract(atan2(p.y, p.x) * 7.0 + globals.eye.w * 0.5));
            out = over(out, srgb(190.0, 24.0, 16.0), (inside * stripes * 0.34 + ring * turn) * pulse * grow);
        }
        case 12u: {
            // A blot with pencilled rays thrown out of it.
            let angle = atan2(p.y, p.x) * 3.8 + seed * 9.0;
            let ray = step(0.72, abs(fract(angle) - 0.5) * 2.0) * smoothstep(0.35, 0.6, r)
                * (1.0 - smoothstep(0.7, 0.98, r + (churn - 0.5) * 0.4));
            out = over(out, ink, ray * 0.4 * (1.0 - smoothstep(0.6, 1.0, k)) * step(seed, 1.5));
            let edge = 1.0 - smoothstep(0.4, 0.75, r + (churn - 0.5) * 0.7);
            let fade = smoothstep(0.0, 0.2, age) * (1.0 - smoothstep(0.6, 1.0, k));
            out = over(out, srgb(22.0, 14.0, 10.0), edge * fade * 0.62);
            let ember = smoothstep(0.62, 0.8, noise(p * 0.7 + seed).g) * edge * max(0.0, 1.0 - age * 0.22);
            out += vec4f(srgb(255.0, 120.0, 30.0) * ember, ember * 0.3);
        }
        case 13u: {
            let d = max(abs(p.y) - (0.85 - p.x) * 0.6, max(-0.55 - p.x, p.x - 0.85));
            out = over(out, ink, clamp((0.16 - d) / px, 0.0, 1.0));
            out = over(out, mix(team, srgb(255.0, 244.0, 214.0), 0.15), clamp(-d / px, 0.0, 1.0));
        }
        case 14u: {
            let pulse = 0.8 + 0.2 * sin(globals.eye.w * 5.0 + seed * 6.3);
            let body = 1.0 - smoothstep(0.15, 1.0, r);
            let glow = body * body * pulse;
            // `state.w` holds the radius; the glow builds as the view recedes.
            let strength = smoothstep(0.3, 0.8, globals.up.w);
            out = vec4f(srgb(255.0, 122.0, 24.0) * glow * 0.55, glow * 0.4) * strength;
        }
        case 15u: {
            // `state` is the march, then the strength.
            let d = abs(p.x - 0.15 + abs(p.y) * 0.8) - 0.3;
            let inside = max(d, abs(p.y) - 0.68);
            let march = v.state.x;
            let fade = smoothstep(0.0, 0.1, march) * (1.0 - smoothstep(0.86, 1.0, march))
                * smoothstep(0.0, 0.5, v.state.w);
            out = over(out, ink, clamp((0.30 - inside) / px, 0.0, 1.0) * fade);
            out = over(out, srgb(255.0, 240.0, 206.0), clamp((0.17 - inside) / px, 0.0, 1.0) * fade);
            out = over(out, team * 1.15, clamp(-inside / px, 0.0, 1.0) * fade);
        }
        default: {}
    }
    // Single sparks turn to noise far off; the clusters stand in for them.
    if v.kind == DASH || v.kind == SWARM || v.kind == EMBER {
        out *= 1.0 - smoothstep(0.45, 0.72, globals.up.w);
    }
    if out.a <= 0.002 && out.r + out.g + out.b <= 0.002 { discard; }
    return out;
}
