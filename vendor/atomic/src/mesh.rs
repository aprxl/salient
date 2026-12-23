use atomic::{
    math::{add, sub},
    scene::{Kind, Material, Object, Scene},
};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    material: u32,
}

pub const BOX_VERTICES: u32 = 36;

fn cuboid(out: &mut Vec<Vertex>, center: [f32; 3], size: [f32; 3], material: u32) {
    // Each face names its outward, horizontal and vertical axes, with signs.
    for (axis, sign, u, du, v, dv) in [
        (2, 1., 0, 1., 1, -1.),
        (2, -1., 0, -1., 1, -1.),
        (0, 1., 2, -1., 1, -1.),
        (0, -1., 2, 1., 1, -1.),
        (1, 1., 0, 1., 2, 1.),
        (1, -1., 0, 1., 2, -1.),
    ] {
        let mut normal = [0.; 3];
        normal[axis] = sign;
        for [s, t] in [[0., 0.], [0., 1.], [1., 1.], [0., 0.], [1., 1.], [1., 0.]] {
            let mut position = center;
            position[axis] += sign * size[axis] * 0.5;
            position[u] += (s - 0.5) * size[u] * du;
            position[v] += (t - 0.5) * size[v] * dv;
            let uv = [s, t];
            out.push(Vertex {
                position,
                normal,
                uv,
                material,
            });
        }
    }
}

fn spruce(out: &mut Vec<Vertex>, object: &Object, id: u32) {
    let [x, y, z] = object.position;
    let [width, h, depth] = object.size;
    let foot = y - h * 0.5;
    cuboid(
        out,
        [x, foot + h * 0.35, z],
        [width * 0.1, h * 0.7, depth * 0.1],
        id | Material::Wood as u32,
    );
    for tier in 0..4 {
        let t = tier as f32;
        for i in 0..9 {
            let theta = std::f32::consts::TAU / 9.;
            let a = i as f32 * theta + t * 0.53;
            let (sin, cos) = (a + theta * 0.5).sin_cos();
            let normal = [cos * 0.89, 0.455, sin * 0.89];
            for snow in [false, true] {
                let radius = (0.5 - 0.084 * t) * if snow { 0.87 } else { 1. };
                let base = foot + (0.10 + t * 0.18 + if snow { 0.063 } else { 0. }) * h;
                let point = |angle: f32| {
                    [
                        x + width * radius * angle.cos(),
                        base,
                        z + depth * radius * angle.sin(),
                    ]
                };
                let top = [
                    x,
                    foot + (0.46 + t * 0.18 + if snow { 0.012 } else { 0. }) * h,
                    z,
                ];
                let mat = if snow {
                    Material::Snow
                } else {
                    object.material
                };
                for (position, uv) in [
                    (point(a), [0., 1.]),
                    (point(a + theta), [1., 1.]),
                    (top, [0.5, 0.]),
                ] {
                    out.push(Vertex {
                        position,
                        normal,
                        uv,
                        material: id | mat as u32,
                    });
                }
            }
        }
    }
}

pub fn append(target: &mut Vec<Vertex>, i: usize, o: &Object) {
    if o.model.is_some() {
        return;
    }
    let id = ((i + 1) as u32) << 8;
    let start = target.len();
    let (p, s) = o.pose();
    if o.kind == Kind::Spruce {
        spruce(target, o, id);
    } else {
        let door = if o.kind == Kind::Door { 128 } else { 0 };
        cuboid(target, p, s, id | door | o.material as u32);
    }
    if o.rotation != [0.; 3] {
        let rotation = o.orientation();
        for v in &mut target[start..] {
            v.position = add(p, rotation.apply(sub(v.position, p)));
            v.normal = rotation.apply(v.normal);
        }
    }
}

pub fn build(scene: &Scene) -> (Vec<Vertex>, u32, Vec<usize>) {
    let mut vertices = Vec::with_capacity((scene.objects.len() + 1) * BOX_VERTICES as usize);
    let mut offsets = vec![0; scene.objects.len()];
    let mut glazing = vec![];
    for (i, o) in scene.objects.iter().enumerate() {
        if o.material == Material::Glass && o.kind != Kind::Spruce {
            glazing.push((i, o));
        } else {
            offsets[i] = vertices.len();
            append(&mut vertices, i, o);
        }
    }
    let shadow_count = vertices.len() as u32;
    cuboid(&mut vertices, [0.; 3], [150.; 3], 127);
    for (i, o) in glazing {
        offsets[i] = vertices.len();
        append(&mut vertices, i, o);
    }
    (vertices, shadow_count, offsets)
}
