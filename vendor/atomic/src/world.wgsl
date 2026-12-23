@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var surfaces: texture_2d_array<f32>;
@group(0) @binding(2) var tile: sampler;
@group(0) @binding(3) var shadow: texture_depth_2d;
@group(0) @binding(4) var compare: sampler_comparison;


const SKY = 127u;
const CONCRETE = 1u;
const GLASS = 3u;

@vertex
fn sun_vertex(@location(0) position: vec3f) -> @builtin(position) vec4f {
    return vec4f(sun_space(position), 1.);
}

struct Pixel {
    @builtin(position) clip: vec4f,
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) @interpolate(flat) material: u32,
}

@vertex
fn vertex(@location(0) p: vec3f, @location(1) normal: vec3f,
          @location(2) uv: vec2f, @location(3) material: u32) -> Pixel {
    let relative = select(p - camera.eye, p, material == SKY);
    let up = cross(camera.right, camera.forward);
    let xy = vec2f(dot(relative, camera.right) / camera.aspect, dot(relative, up));
    let depth = dot(relative, camera.forward);
    let near = 0.035;
    let far = 200.;
    let z = select((depth - near) * far / (far - near), depth * 0.999999, material == SKY);
    let clip = vec4f(xy / camera.tangent, z, depth);
    return Pixel(clip, p, normal, uv, material);
}

fn hash(p: vec2f) -> f32 {
    var v = fract(vec3f(p.xyx) * 0.1031);
    v += dot(v, v.yzx + 33.33);
    return fract((v.x + v.y) * v.z);
}

fn noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = smoothstep(vec2f(0.), vec2f(1.), fract(p));
    return mix(mix(hash(i), hash(i + vec2f(1, 0)), f.x),
               mix(hash(i + vec2f(0, 1)), hash(i + 1.), f.x), f.y);
}

fn sky(ray: vec3f) -> vec3f {
    let horizon = vec3f(0.99, 0.71, 0.51);
    let high = vec3f(0.165, 0.34, 0.59);
    var color = mix(horizon, high, smoothstep(-0.12, 0.55, ray.y));
    let p = ray.xz * 2.5 / max(0.12, ray.y);
    let vapor = noise(p) * 0.57 + noise(p * 2.8) * 0.28 + noise(p * 6.) * 0.15;
    let clouds = smoothstep(0.48, 0.74, vapor) * smoothstep(0., 0.25, ray.y);
    color = mix(color, vec3f(1., 0.93, 0.81), clouds * 0.76);
    let sun = max(dot(ray, SUN), 0.);
    return color + vec3f(1., 0.83, 0.52) * (pow(sun, 16.) * 0.33 + pow(sun, 900.));
}

fn sunlight(p: vec3f, normal: vec3f) -> f32 {
    let light = sun_space(p + normal * 0.041);
    if max(abs(light.x), abs(light.y)) > 1. { return 1.; }
    let uv = light.xy * vec2f(0.5, -0.5) + 0.5;
    var lit = 0.;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let at = uv + vec2f(f32(x), f32(y)) / 1536.;
            lit += textureSampleCompareLevel(shadow, compare, at, light.z);
        }
    }
    return lit / 9.;
}


fn studio_background(ray:vec3f)->vec3f {
    let up=cross(camera.right,camera.forward);
    let v=dot(up,ray)/max(0.001,dot(ray,camera.forward));
    var color=mix(vec3f(0.087,0.102,0.128),vec3f(0.023,0.030,0.044),smoothstep(-0.74,0.6,v));
    let t=(camera.studio.z-camera.eye.y)/min(-0.001,ray.y);
    let p=camera.eye+t*ray;
    let uv=p.xz*4.;
    let grid=abs(fract(uv+0.5)-0.5)/max(fwidth(uv),vec2f(0.001));
    if t>0. && ray.y<0. && camera.studio.y>0. {
        let fade=exp(-0.14*dot(p.xz,p.xz));
        color+=0.036*fade*(1.-smoothstep(0.1,1.1,min(grid.x,grid.y)));
        color*=1.-0.42*exp(-2.2*dot(p.xz,p.xz));
    }
    return color;
}

@fragment
fn fragment(in: Pixel) -> @location(0) vec4f {
    if camera.studio.x>0. {return vec4f(studio_background(normalize(in.position)),1.);}
    if in.material == SKY { return vec4f(sky(normalize(in.position)), 1.); }
    let p = in.position;
    let n = in.normal;
    let ray = p - camera.eye;
    let mat = in.material & 127u;
    let door = (in.material & 128u) != 0u;
    let uv = in.uv;
    let face = select(select(p.xy, p.zy, abs(n.x)>0.6), p.xz, abs(n.y)>0.9);
    var base = textureSample(surfaces, tile, face * 0.5, i32(mat)).rgb;
    let edges = min(uv, 1.-uv);
    let border = min(edges.x,edges.y);
    let width = max(fwidth(uv),vec2f(0.00001));
    let outline = min(edges.x/width.x,edges.y/width.y);
    let noise_value=noise(face*0.67)*0.12 + noise(face*4.6)*0.06;
    base *= 0.91 + noise_value;
    if mat==12u {
        let line = abs(fract(face+0.5)-0.5);
        let coverage = smoothstep(vec2f(0.005),vec2f(0.012)+fwidth(face),line);
        base *= 0.66 + 0.34*min(coverage.x,coverage.y);
    }
    if mat==0u || mat==CONCRETE {
        let panel = abs(fract((face.x+1.5)/3.)-0.5);
        let band = fract(p.y/3.);
        let joint = (min(panel, min(band,1.-band)) < 0.0045);
        base *= select(1.,0.62,joint);
        base *= 0.81 + 0.19*smoothstep(0.,0.11,band);
    }
    if mat==0u && abs(n.y)<0.1 && fract(p.y/3.)<0.44 {
        base = mix(base,vec3f(0.055,0.18,0.15),0.87);
    }
    if mat==4u {
        base *= 0.81 + 0.10*noise(p.xz*1.6);
    }
    if mat==5u {
        let ice = noise(p.xz*1.1) + noise(p.xz*4.5)*0.33;
        base = mix(base,vec3f(0.68,0.72,0.78),smoothstep(0.73,1.15,ice+0.4*exp(-border*74.)));
    }
    if door {
        let frame = border<0.042;
        base *= select(1.,0.43,frame);
        if mat==2u && uv.y<0.34 && uv.y>0.12 && edges.x>0.16 { base=vec3f(0.07,0.1,0.11); }
        if abs(uv.x-0.83)<0.07 && abs(uv.y-0.54)<0.016 {base=vec3f(0.84,0.6,0.32);}
    }
    if n.y < -0.99 && (mat==6u || mat==8u) {
        base=vec3f(0.65,0.61,0.52)*(0.91+noise_value);
    }
    let diffuse = max(dot(n,SUN),0.);
    let visibility = sunlight(p,n);
    let ambient = vec3f(0.43,0.51,0.65)*(0.80+0.20*n.y);
    let light = vec3f(2.12,1.42,0.84)*diffuse*visibility;
    let wall_shade=select(1.,0.68+0.32*smoothstep(0.,0.33,fract(p.y/3.)*3.),abs(n.y)<0.1);
    var rgb=base*(ambient*wall_shade+light);
    var opacity=1.;
    if mat==GLASS {
        if dot(n,ray)>0. {discard;}
        let frame = edges.x<0.05 || edges.y<0.06 || abs(uv.x-0.66)<0.018 || abs(uv.y-0.24)<0.024;
        let reflection=sky(reflect(normalize(ray),n));
        let variation=hash(floor(vec2f(p.x+p.z,p.y)/3.));
        rgb=select(base*(0.6+variation)+reflection*(0.04+0.10*variation),vec3f(0.79,0.74,0.63)*(ambient+light),frame);
        opacity=select(0.36,1.,frame);
    }
    let haze=1.-exp(-0.000104*dot(ray,ray));
    rgb=mix(rgb,vec3f(0.70,0.74,0.83),haze);
    if (in.material>>8u)==u32(camera.selected) {
        rgb=mix(rgb,vec3f(1.,0.51,0.12),select(0.09,1.,outline<2.));
    }
    return vec4f(rgb,opacity);
}
