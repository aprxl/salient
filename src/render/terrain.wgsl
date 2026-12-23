// The map surface: a chunked height mesh whose vertices are generated from
// their index, shaded per pixel from the baked map textures.

struct Chunk {
    // Cell position of the chunk's north-west corner.
    @location(0) origin: vec2f,
    // Cells between vertices: own, then north, south, west, east neighbours.
    @location(1) step: f32,
    @location(2) sides: vec4f,
    @location(3) quads: u32,
}

struct Varyings {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) cell: vec2f,
}

// Height on an edge shared with a coarser chunk must follow that chunk's
// straight segment, or the two meshes crack apart.
fn stitched(p: vec2f, along: vec2f, coarse: f32) -> f32 {
    let t = dot(p, along);
    let low = floor(t / coarse) * coarse;
    let a = min(p + along * (low - t), globals.map.xy);
    let b = min(p + along * (low + coarse - t), globals.map.xy);
    let span = distance(a, b);
    let k = select(0.0, distance(a, p) / span, span > 0.0);
    return mix(terrain_height(a), terrain_height(b), k);
}

@vertex
fn vertex(@builtin(vertex_index) index: u32, chunk: Chunk) -> Varyings {
    let row = chunk.quads + 1u;
    let grid = vec2u(index % row, index / row);
    let p = min(chunk.origin + vec2f(grid) * chunk.step, globals.map.xy);
    var h = terrain_height(p);
    if grid.y == 0u && chunk.sides.x > chunk.step {
        h = stitched(p, vec2f(1.0, 0.0), chunk.sides.x);
    } else if grid.y == chunk.quads && chunk.sides.y > chunk.step {
        h = stitched(p, vec2f(1.0, 0.0), chunk.sides.y);
    } else if grid.x == 0u && chunk.sides.z > chunk.step {
        h = stitched(p, vec2f(0.0, 1.0), chunk.sides.z);
    } else if grid.x == chunk.quads && chunk.sides.w > chunk.step {
        h = stitched(p, vec2f(0.0, 1.0), chunk.sides.w);
    }
    let half = globals.map.xy * 0.5;
    let world = vec3f(p.x - half.x, h, p.y - half.y);
    return Varyings(project(world), world, p);
}

const SETTLED = 4u;
// Cells per pixel beyond which fills need no smoothing.
const VOTE_FOOTPRINT = 0.4;

// Zoom level from which the view is too far out for fine detail.
const FAR_PLAIN = 0.85;

struct Claim {
    first: u32,
    second: u32,
    // How much more of the neighbourhood the first holds than the second.
    margin: f32,
    waste: f32,
    nuclear: f32,
}

// Quadratic B-spline vote of the 3x3 cells around `cell`. The border tracer
// evaluates the same function, so fills and lines agree.
fn claim(cell: vec2f, footprint: f32) -> Claim {
    let base = floor(cell);
    let top = vec2i(globals.map.xy) - 1;
    // Deep inside one nation there is nothing to vote on, and far out the
    // border line covers every edge the vote would smooth.
    let centre = textureLoad(owner_map, clamp(vec2i(base), vec2i(0), top), 0).rg;
    let kind = centre.g & 3u;
    let plain = f32(kind == 1u);
    let burnt = f32(kind == 2u);
    if centre.r == WATER_OWNER {
        if (centre.g & SETTLED) != 0u {
            return Claim(0u, 0u, 1.0, 0.0, 0.0);
        }
    } else if (centre.g & SETTLED) != 0u || footprint > VOTE_FOOTPRINT {
        return Claim(centre.r, 0u, 1.0, plain, burnt);
    }
    let f = cell - base - 0.5;
    let wx = vec3f(0.5 * (0.5 - f.x) * (0.5 - f.x), 0.75 - f.x * f.x, 0.5 * (0.5 + f.x) * (0.5 + f.x));
    let wy = vec3f(0.5 * (0.5 - f.y) * (0.5 - f.y), 0.75 - f.y * f.y, 0.5 * (0.5 + f.y) * (0.5 + f.y));
    // Weight held by each nation present. More than four meeting within three
    // cells is all but impossible; the fifth would go uncounted.
    var ids = vec4u(WATER_OWNER);
    var totals = vec4f(0.0);
    var waste = 0.0;
    var nuclear = 0.0;
    var land = 0.0;
    for (var i = 0; i < 9; i++) {
        let offset = vec2i(i % 3, i / 3);
        let texel = textureLoad(owner_map, clamp(vec2i(base) + offset - 1, vec2i(0), top), 0).rg;
        if texel.r == WATER_OWNER { continue; }
        let weight = wx[offset.x] * wy[offset.y];
        land += weight;
        if (texel.g & 3u) == 1u { waste += weight; }
        if (texel.g & 3u) == 2u { nuclear += weight; }
        let same = ids == vec4u(texel.r);
        if any(same) {
            totals += select(vec4f(0.0), vec4f(weight), same);
        } else if ids.x == WATER_OWNER {
            ids.x = texel.r;
            totals.x = weight;
        } else if ids.y == WATER_OWNER {
            ids.y = texel.r;
            totals.y = weight;
        } else if ids.z == WATER_OWNER {
            ids.z = texel.r;
            totals.z = weight;
        } else if ids.w == WATER_OWNER {
            ids.w = texel.r;
            totals.w = weight;
        }
    }
    var out = Claim(0u, 0u, 1.0, 0.0, 0.0);
    if land <= 0.0 {
        return out;
    }
    var best = -1.0;
    for (var i = 0; i < 4; i++) {
        // Ties go to the higher id, as in the tracer.
        if ids[i] != WATER_OWNER && (totals[i] > best || (totals[i] == best && ids[i] > out.first)) {
            best = totals[i];
            out.first = ids[i];
        }
    }
    var next = 0.0;
    for (var i = 0; i < 4; i++) {
        if ids[i] != WATER_OWNER && ids[i] != out.first && totals[i] > next {
            next = totals[i];
            out.second = ids[i];
        }
    }
    out.margin = (best - next) / land;
    out.waste = waste / land;
    out.nuclear = nuclear / land;
    return out;
}

// Glow left by recent fighting, 0 to 1.
fn heat(cell: vec2f) -> f32 {
    let p = cell - 0.5;
    let base = vec2i(floor(p));
    let f = p - floor(p);
    let top = vec2i(globals.map.xy) - 1;
    var sum = 0.0;
    for (var i = 0; i < 4; i++) {
        let offset = vec2i(i & 1, i >> 1u);
        let stamp = textureLoad(heat_map, clamp(base + offset, vec2i(0), top), 0).r;
        let w = select(1.0 - f, f, offset == vec2i(1));
        sum += w.x * w.y * clamp(1.0 - (globals.eye.w - stamp) / HEAT_SECONDS, 0.0, 1.0);
    }
    return sum;
}

fn height_normal(cell: vec2f) -> vec3f {
    let size = globals.map.xy;
    let l = textureSample(geo_map, clamped, (cell - vec2f(1.0, 0.0)) / size).r;
    let r = textureSample(geo_map, clamped, (cell + vec2f(1.0, 0.0)) / size).r;
    let u = textureSample(geo_map, clamped, (cell - vec2f(0.0, 1.0)) / size).r;
    let d = textureSample(geo_map, clamped, (cell + vec2f(0.0, 1.0)) / size).r;
    return normalize(vec3f(l - r, 2.0, u - d));
}

struct Sea {
    shallow: vec3f,
    deep: vec3f,
    paper: vec3f,
}

fn sea_colors() -> Sea {
    switch u32(globals.viewport.w) {
        case 1u: {
            // Desert: warm turquoise over sand.
            return Sea(srgb(92.0, 176.0, 164.0), srgb(30.0, 92.0, 120.0), srgb(136.0, 178.0, 172.0));
        }
        case 2u: {
            // Tundra: cold steel.
            return Sea(srgb(112.0, 144.0, 160.0), srgb(44.0, 68.0, 94.0), srgb(150.0, 172.0, 184.0));
        }
        default: {
            // Taiga: slate blue-green.
            return Sea(srgb(80.0, 134.0, 146.0), srgb(30.0, 62.0, 92.0), srgb(128.0, 160.0, 170.0));
        }
    }
}

@fragment
fn fragment(v: Varyings) -> @location(0) vec4f {
    let cell = v.cell;
    let size = globals.map.xy;
    let time = globals.eye.w;
    let far = globals.up.w;
    let setting = u32(globals.viewport.w);
    // Cells covered by one pixel; detail fades as this grows.
    let footprint = max(length(fwidth(cell)) * 0.7, 1e-4);
    // Fine detail has faded out by the whole-map view. The branch is on the
    // zoom alone, so it can skip the texture reads without seams.
    let detailed = far < FAR_PLAIN;
    let fade = 1.0 - smoothstep(0.55, FAR_PLAIN, far);
    let close = (1.0 - smoothstep(0.07, 0.3, footprint)) * fade;
    let medium = (1.0 - smoothstep(0.25, 1.1, footprint)) * fade;

    let broad = noise(cell / 171.0);
    let mid = noise(cell / 29.0);
    let fine = noise(cell / 6.3);
    var grain = vec4f(0.5);
    if detailed { grain = noise(cell / 1.9); }

    // Wander the lookups so terrain classes never meet along cell edges.
    let warp = (mid.rg - 0.5) * 2.6 + (fine.ba - 0.5) * 1.3;
    let wuv = (cell + warp) / size;
    var base = textureSample(albedo_map, clamped, wuv).rgb;
    let material = textureSample(material_map, clamped, wuv);
    let geo = textureSample(geo_map, clamped, cell / size);
    var normal = height_normal(cell);
    let high = geo.r / max(globals.map.z, 1.0);

    // Ground variation at three scales.
    let calm = select(1.0, 0.45, setting == 2u);
    let soil = (1.0 - material.g * 0.75) * calm;
    base *= 1.0 + (broad.r - 0.5) * 0.30 * calm + (mid.b - 0.5) * 0.22 * soil
        + (fine.g - 0.5) * 0.26 * medium * soil + (grain.a - 0.5) * 0.30 * close * soil;
    if setting == 0u {
        base = mix(base, srgb(166.0, 156.0, 96.0), smoothstep(0.52, 0.72, broad.g) * 0.45 * (1.0 - material.g));
    } else if setting == 2u {
        base = mix(base, srgb(140.0, 112.0, 96.0), smoothstep(0.50, 0.74, broad.a) * 0.22 * (1.0 - material.b) * (1.0 - material.g));
        // Thin rime in wide, soft sheets.
        let rime = smoothstep(0.40, 0.80, broad.b) * (1.0 - material.g);
        base = mix(base, srgb(178.0, 184.0, 170.0), rime * 0.25);
    }

    // Meadows of different greens, and tufts once close enough.
    if setting != 1u {
        let grassy = (1.0 - material.g) * (1.0 - material.r) * (1.0 - material.b) * (1.0 - material.a);
        let meadow = noise(cell / 57.0 + (fine.rg - 0.5) * 0.06).a;
        base = mix(base, base * vec3f(1.22, 1.12, 0.72), smoothstep(0.54, 0.60, meadow) * grassy * 0.7 * calm * calm);
        base = mix(base, base * vec3f(0.74, 0.90, 0.82), smoothstep(0.46, 0.40, meadow) * grassy * 0.7 * calm * calm);
        var tuft = 0.5;
        if detailed { tuft = noise(cell / 0.9).b; }
        base *= 1.0 + (smoothstep(0.55, 0.75, tuft) - smoothstep(0.45, 0.25, tuft) * 0.6) * grassy * close * 0.3 * calm;
    }

    // Sand: wind ripples across the dunes, lit on the windward side and
    // shaded under each crest.
    let sand = material.r;
    let across = dot(cell, vec2f(0.83, 0.55));
    let ripple_at = fract(across / 3.6 + mid.g * 0.9 + broad.a * 1.4);
    let crest = smoothstep(0.0, 0.62, ripple_at) - smoothstep(0.62, 0.86, ripple_at);
    let showing = sand * (1.0 - smoothstep(0.12, 0.6, footprint)) * smoothstep(0.3, 0.6, mid.a + 0.12);
    let lee = smoothstep(0.60, 0.70, ripple_at) * (1.0 - smoothstep(0.82, 0.96, ripple_at));
    base *= 1.0 + ((crest - 0.5) * 0.10 - lee * 0.09) * showing;
    normal = normalize(normal + vec3f(0.83, 0.0, 0.55) * (lee * 0.3 - crest * 0.1) * showing);

    // Rock: bedding that follows height. Detail on steep faces is read from
    // the side, so that it cannot smear down them.
    let rock = material.g;
    let steep = smoothstep(0.08, 0.35, 1.0 - normal.y);
    var side = vec4f(0.5);
    if detailed { side = noise(vec2f(cell.x / 23.0, geo.r / 5.0)); }
    let strata = sin(geo.r * 2.1 + (mid.r - 0.5) * 5.0 + (fine.g - 0.5) * 2.2);
    base *= 1.0 + (smoothstep(0.2, 0.7, strata) * 0.13 - smoothstep(-0.55, -0.85, strata) * 0.15)
        * rock * medium * (0.4 + 0.6 * steep);
    base *= 1.0 + (side.g - 0.5) * 0.18 * rock * smoothstep(0.3, 0.55, 1.0 - normal.y) * medium;
    var bump = vec2f(0.0);
    if detailed {
        let here = noise(cell / 11.0).r;
        bump = vec2f(
            noise((cell + vec2f(1.0, 0.0)) / 11.0).r - here,
            noise((cell + vec2f(0.0, 1.0)) / 11.0).r - here,
        );
    }
    normal = normalize(normal - vec3f(bump.x, 0.0, bump.y) * (rock * 0.55 + 0.15) * medium * calm);

    // Snow: patches in the flats, caps on northern peaks.
    // Break the patches up, but only where the map has snow.
    let drift = noise(cell / 13.0 + vec2f(0.53, 0.17));
    var ragged = ((fine.a - 0.5) * 0.55 + (mid.a - 0.5) * 0.45 + (grain.r - 0.5) * 0.5 * medium) * calm
        + (drift.b - 0.5) * 0.9 * calm;
    // Far off, the raggedness is only speckle.
    ragged *= 1.0 - 0.85 * far;
    var snow = smoothstep(0.28, 0.82, material.b + ragged * smoothstep(0.02, 0.3, material.b) - 0.04) * 0.93;
    if setting != 1u {
        let line = select(0.62, 0.5, setting == 2u);
        snow = max(snow, smoothstep(line, line + 0.07, high + (mid.g - 0.5) * 0.12 + (fine.b - 0.5) * 0.08)
            * smoothstep(0.3, 0.6, normal.y));
    }
    // From a distance the tundra's lowland snow is one quiet wash. Dimming the
    // cover itself also lets the frontier inks take it.
    if setting == 2u {
        snow *= 1.0 - 0.72 * far * (1.0 - smoothstep(0.62, 0.85, high));
    }
    // The tundra's lowland snow is a thin, quiet cover.
    let thin = select(1.0, mix(0.62, 1.0, smoothstep(0.2, 0.45, high)), setting == 2u);
    base = mix(base, srgb(232.0, 236.0, 240.0) * (0.96 + 0.08 * grain.r), snow * thin);

    // Height tint, as on a printed relief map.
    base = mix(base, base * 1.16 + vec3f(0.02), smoothstep(0.1, 0.8, high) * far);

    // Sun, sky and baked shadow.
    let sun = normalize(globals.sun.xyz);
    let lit = max(dot(normal, sun), 0.0) * mix(0.42, 1.0, geo.b);
    let flat_lit = sun.y;
    let relief = mix(1.0, 1.25, far);
    // Close up the slopes are large on screen; ease their contrast.
    let shade = max(1.0 + (lit - flat_lit) * mix(1.15, 0.9, close) * relief, 0.4);
    let sky = mix(vec3f(0.82, 0.9, 1.08), vec3f(1.08, 1.02, 0.92), clamp(shade - 0.35, 0.0, 1.0));
    let light = shade * sky * mix(1.0, geo.a, 0.6);

    // Territory.
    let owner = claim(cell, footprint);
    let player = u32(globals.map.w);
    let edge = textureSample(edge_map, clamped, cell / size).r * 8.0;
    var ground = base;
    let held_first = owner.first != 0u;
    let held_second = owner.second != 0u;
    var ink_first = globals.palette[owner.first].rgb;
    var ink_second = globals.palette[owner.second].rgb;
    if !held_first { ink_first = ink_second; }
    if !held_second { ink_second = ink_first; }
    let blend = clamp(0.5 + owner.margin / (footprint * 2.4), 0.0, 1.0);
    let held = mix(f32(held_second), f32(held_first), blend);
    let ink = mix(ink_second, ink_first, blend);
    let mine = player != 0u && owner.first == player;
    if held > 0.0 {
        let l = luma(ground);
        // Keep the terrain's shading inside the ink.
        let printed = ink * (0.45 + l * 2.3);
        // A painted band just inside every frontier, as on an atlas.
        let band = 1.0 - smoothstep(0.6, 4.4 + footprint * 3.0, edge);
        // Rock and snow keep their own colour; only the frontier band inks them.
        let bare = 1.0 - (1.0 - band) * clamp(material.g * 0.55 + snow * 0.45, 0.0, 0.6);
        if mine {
            // The player's land barely takes a wash, so the country keeps its
            // own colour; an inner glow and a gilt rim carry the ownership.
            ground = mix(ground, printed, mix(0.08, 0.18, far) * bare * held);
            let glow = 1.0 - smoothstep(0.4, 4.2 + footprint * 6.0, edge);
            ground = mix(ground, ink * 1.3 + vec3f(0.03), glow * glow * 0.7 * held);
            let rim = 1.0 - smoothstep(0.2, 1.6 + footprint * 2.2, edge);
            ground = mix(ground, srgb(255.0, 226.0, 140.0), rim * 0.7 * held);
        } else {
            let strength = (mix(0.18, 0.40, far) + band * mix(0.32, 0.28, far)) * bare;
            ground = mix(ground, printed, strength * held);
        }
    } else if player != 0u {
        ground = mix(ground, vec3f(luma(ground)) * vec3f(1.04, 1.0, 0.92), 0.16);
    }

    // Woods: drawn crowns over the ink, so forests stay forests. One to a
    // square of a jittered lattice, lit from the north-west; they give way to
    // real trees up close and to a flat wash far out.
    let lattice = (cell + (fine.rg - 0.5) * 1.4) / 2.1;
    let tree = floor(lattice);
    let jitter = fract(sin(vec2f(dot(tree, vec2f(127.1, 311.7)), dot(tree, vec2f(269.5, 183.3)))) * 43758.55) - 0.5;
    let from_top = fract(lattice) - 0.5 - jitter * 0.45;
    let crown = 1.0 - smoothstep(0.34, 0.46 + footprint * 0.4, length(from_top));
    let sunward = dot(from_top, vec2f(-0.7, -0.7));
    let shadow = 1.0 - smoothstep(0.28, 0.5, length(from_top - vec2f(0.22, 0.2)));
    let drawn = 1.0 - smoothstep(0.5, 1.0, footprint);
    // Woods thin out at their edges: fewer crowns, not a hard line.
    let density = smoothstep(0.04, 0.9, material.a + (mid.b - 0.5) * 0.35 + (fine.a - 0.5) * 0.25);
    let stands = step(fract(sin(dot(tree, vec2f(41.3, 289.1))) * 17231.7), density * 1.15);
    let wood = density * (1.0 - close * 0.8);
    var leaf = select(srgb(46.0, 82.0, 54.0), srgb(98.0, 110.0, 58.0), setting == 1u);
    if held > 0.0 { leaf = mix(leaf, ink * 0.4, 0.12); }
    ground = mix(ground, leaf * 0.62, wood * mix(0.45, 0.2 + 0.3 * shadow * stands, drawn));
    ground = mix(ground, leaf * (1.0 + clamp(sunward * 2.2, -0.35, 0.8)), crown * drawn * stands * (1.0 - close * 0.8) * 0.92);

    var color = ground * light;

    // Wasteland: ashen, cratered ground.
    let waste = smoothstep(0.35, 0.65, owner.waste + owner.nuclear * 0.5 + (fine.r - 0.5) * 0.5);
    let nuclear = smoothstep(0.35, 0.65, owner.nuclear + (fine.g - 0.5) * 0.5);
    let hatch_at = (cell.x + cell.y) / max(2.6, footprint * 6.0);
    let hatch = smoothstep(0.30, 0.42, abs(fract(hatch_at) - 0.5));
    let crack = 1.0 - smoothstep(0.012, 0.05, abs(noise(cell / 11.0).b - 0.5));
    let pit = smoothstep(0.62, 0.74, fine.b);
    let lip = smoothstep(0.54, 0.62, fine.b) * (1.0 - pit);
    if waste > 0.0 {
        var ash = vec3f(luma(color)) * vec3f(1.0, 0.86, 0.72) * 0.55 + srgb(44.0, 34.0, 28.0) * 0.5;
        ash *= 1.0 - pit * 0.55;
        ash += srgb(150.0, 126.0, 100.0) * lip * 0.25;
        ash *= 1.0 - crack * 0.5 * medium;
        ash = mix(ash, srgb(36.0, 24.0, 20.0), hatch * 0.42);
        color = mix(color, ash, waste * 0.92);
    }
    if nuclear > 0.0 {
        var char_ground = srgb(48.0, 46.0, 40.0) * (0.7 + fine.r * 0.7) * light;
        char_ground *= 1.0 - pit * 0.5;
        let pulse = 0.7 + 0.3 * sin(time * 1.7 + mid.r * 12.0);
        let vein = 1.0 - smoothstep(0.015, 0.075, abs(noise(cell / 19.0).a - 0.5));
        let toxic = srgb(178.0, 214.0, 48.0);
        char_ground = mix(char_ground, toxic * 0.7, vein * 0.6 * pulse);
        char_ground = mix(char_ground, toxic * 0.55, hatch * 0.5 * smoothstep(0.1, 0.9, far));
        color = mix(color, char_ground, nuclear * 0.95);
        // A scorched rim sets it apart from the terrain around.
        let ring = nuclear * (1.0 - nuclear) * 4.0;
        color = mix(color, srgb(20.0, 16.0, 12.0), ring * 0.7);
    }

    // Fighting: embers creeping through freshly taken ground.
    let fire = heat(cell + (fine.rg - 0.5) * 1.6);
    if fire > 0.001 {
        let crawl = noise(cell / 5.0 + vec2f(time * 0.11, -time * 0.07)).r;
        let spark = noise(cell / 2.3 + vec2f(-time * 0.29, time * 0.23)).g;
        let swarm = smoothstep(0.52, 0.72, crawl * 0.6 + spark * 0.4 + fire * 0.12);
        color = mix(color, srgb(56.0, 18.0, 10.0), fire * (1.0 - swarm) * 0.35);
        color += srgb(255.0, 156.0, 52.0) * swarm * fire * fire * 0.8;
        color += srgb(255.0, 232.0, 170.0) * smoothstep(0.75, 0.9, spark) * fire * fire * 0.4;
    }

    // Water and frozen rivers, with shorelines wandering below cell scale.
    let shore_warp = (fine.rg - 0.5) * 0.9 + (grain.ba - 0.5) * 0.35;
    let water = textureSample(water_map, clamped, (cell + shore_warp) / size);
    let soft = clamp(footprint * 0.75, 0.035, 0.45);
    let wet = smoothstep(0.5 - soft, 0.5 + soft, water.r);
    let frozen = smoothstep(0.5 - soft, 0.5 + soft, water.b) * (1.0 - wet);
    // Cells from the shore, positive out at sea.
    let offshore = (water.a - 0.5) * 24.0;
    let sea = sea_colors();

    if frozen > 0.0 {
        var ice = srgb(182.0, 208.0, 220.0) * (0.9 + fine.a * 0.2);
        let split = 1.0 - smoothstep(0.008, 0.035, abs(noise(cell / 8.0).g - 0.5));
        ice = mix(ice, srgb(236.0, 246.0, 250.0), split * medium);
        ice *= mix(1.0, light.g, 0.6);
        color = mix(color, ice, frozen * 0.95);
    }
    // Frost or mud along every bank.
    color *= 1.0 - smoothstep(0.12, 0.5, max(water.r, water.b)) * 0.14 * (1.0 - wet);

    if wet > 0.0 {
        let depth = clamp(-geo.g * 2.4 + max(offshore, 0.0) / 16.0, 0.0, 1.0);
        let body = max(smoothstep(0.0, 0.85, depth), water.g * 0.15);
        var liquid = mix(sea.shallow, sea.deep, body);
        // Printed flat blue from afar, living water up close.
        liquid = mix(liquid, mix(sea.paper, sea.deep, body * 0.55), far * 0.65);
        liquid *= 1.0 + (broad.b - 0.5) * 0.18 + (mid.r - 0.5) * 0.08 * (1.0 - far * 0.6);
        var w1 = vec2f(0.5);
        var w2 = vec2f(0.5);
        if detailed {
            w1 = noise(cell / 23.0 + vec2f(time * 0.009, time * 0.006)).rg;
            w2 = noise(cell / 11.0 - vec2f(time * 0.013, time * 0.011)).ba;
        }
        let wave = normalize(vec3f((w1.x + w2.x - 1.0) * 0.55, 1.0, (w1.y + w2.y - 1.0) * 0.55));
        let view = normalize(globals.eye.xyz - v.world);
        let half_way = normalize(view + sun);
        let glint = pow(max(dot(wave, half_way), 0.0), 90.0);
        liquid *= 1.0 + (dot(wave, sun) - sun.y) * 0.45 * medium;
        liquid += srgb(255.0, 240.0, 204.0) * glint * 0.09 * close * geo.b;
        // Surf.
        let surf = sin(offshore * 5.0 - time * 1.8 + fine.r * 7.0);
        let foam = smoothstep(1.5, 0.15, offshore) * smoothstep(0.1, 0.85, surf + grain.r - 0.3);
        liquid = mix(liquid, srgb(224.0, 236.0, 232.0), foam * medium * (0.3 + 0.4 * close) * (1.0 - water.g));
        // Cartographers' coast ripples when zoomed out.
        let px = 1.0 / footprint;
        var lines = 0.0;
        for (var k = 0; k < 3; k++) {
            let at = array<f32, 3>(1.6, 3.8, 7.0)[k];
            let d = abs(offshore + (mid.b - 0.5) * 0.8 - at) * px;
            lines += (1.0 - smoothstep(0.35, 1.15, d)) * (0.55 - f32(k) * 0.14);
        }
        liquid = mix(liquid, srgb(30.0, 62.0, 92.0), lines * smoothstep(0.25, 0.8, far) * (1.0 - water.g));
        color = mix(color, liquid, wet);
    }

    // The inked coastline, taking the colour of whoever holds the shore.
    let gradient = max(fwidth(water.r), 1e-4);
    let coast = 1.0 - smoothstep(0.6, 1.7, abs(water.r - 0.5) / gradient);
    if coast > 0.0 {
        var line = srgb(46.0, 40.0, 34.0);
        if owner.first != 0u {
            line = mix(globals.palette[owner.first].rgb, line, 0.3);
            // The player's shores are inked in gilt.
            if mine { line = mix(globals.palette[owner.first].rgb, srgb(255.0, 224.0, 130.0), 0.55); }
        }
        color = mix(color, line, coast * 0.85);
    }

    // Paper: grain and a survey graticule once the map reads as a map.
    let paper = noise(cell / 37.0 + vec2f(0.37)).a;
    color *= 1.0 + (paper - 0.5) * 0.14 * far + (broad.a - 0.5) * 0.08 * far;
    let grid_cell = cell / 80.0;
    let from_line = abs(fract(grid_cell - 0.5) - 0.5) / max(fwidth(grid_cell), vec2f(1e-6));
    let graticule = 1.0 - clamp(min(from_line.x, from_line.y) - 0.2, 0.0, 1.0);
    color = mix(color, srgb(70.0, 58.0, 44.0), graticule * 0.2 * smoothstep(0.2, 0.9, far));

    return vec4f(haze(color, v.world), 1.0);
}
