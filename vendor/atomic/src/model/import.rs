use super::{
    Batch, Binding, Clip, Model, Sample, Vertex,
    animation::{Track, Transform},
};
use glam::{Mat4, Quat, Vec3, Vec4};
use gltf::accessor::{DataType as Ty, Dimensions as Dim};
use gltf::{
    Gltf,
    animation::{Interpolation, util::ReadOutputs},
    mesh::Semantic,
};
use std::{
    io::{Cursor, Read},
    path::Path,
};

const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_VERTICES: usize = 500_000;
const MAX_INDICES: usize = 3_000_000;
const MAX_NODES: usize = 4096;

macro_rules! check {
    ($ok:expr,$message:literal) => {
        if !($ok) {
            return Err($message.into());
        }
    };
}

fn visit(
    node: gltf::Node<'_>,
    parent: Option<usize>,
    depth: usize,
    seen: &mut [bool],
    order: &mut Vec<(usize, Option<usize>)>,
) -> Result<(), String> {
    let id = node.index();
    check!(
        depth < 128 && !seen[id],
        "Repeated node or excessive hierarchy depth"
    );
    seen[id] = true;
    order.push((id, parent));
    for child in node.children() {
        visit(child, Some(id), depth + 1, seen, order)?;
    }
    Ok(())
}

fn textures(doc: &Gltf, bin: &[u8]) -> Result<Vec<image::RgbaImage>, String> {
    let mut pixels = 0_u64;
    let mut images = vec![];
    for img in doc.images() {
        let gltf::image::Source::View { view, mime_type } = img.source() else {
            return Err("Embed images in the GLB".into());
        };
        let format = match mime_type {
            "image/png" => image::ImageFormat::Png,
            "image/jpeg" => image::ImageFormat::Jpeg,
            _ => return Err("Expected PNG or JPEG base colour images".into()),
        };
        let data = &bin[view.offset()..view.offset() + view.length()];
        let (w, h) = image::ImageReader::with_format(Cursor::new(data), format)
            .into_dimensions()
            .map_err(|e| e.to_string())?;
        check!(
            w > 0 && h > 0 && w <= 4096 && h <= 4096,
            "Image dimensions must be 1–4096"
        );
        pixels += u64::from(w) * u64::from(h);
        check!(
            pixels <= 16_777_216,
            "GLB exceeds 16 megapixels of textures"
        );
        images.push(
            image::load_from_memory_with_format(data, format)
                .map_err(|e| e.to_string())?
                .into_rgba8(),
        );
    }
    Ok(images)
}

impl Model {
    pub fn read(path: &Path) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .map_err(|e| format!("{} • {e}", path.display()))?
            .take((MAX_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        check!(bytes.len() <= MAX_BYTES, "GLB exceeds 64 MiB");
        Ok(bytes)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        check!(
            bytes.len() <= MAX_BYTES && bytes.starts_with(b"glTF"),
            "Expected a binary glTF 2.0 file up to 64 MiB"
        );
        let doc = Gltf::from_slice(bytes).map_err(|e| format!("Invalid GLB • {e}"))?;
        let bin = doc.blob.as_deref().ok_or("Missing GLB binary chunk")?;
        check!(
            doc.buffers().len() == 1
                && doc
                    .buffers()
                    .all(|b| matches!(b.source(), gltf::buffer::Source::Bin)
                        && b.length() <= bin.len()),
            "Only embedded GLB buffers are supported"
        );
        check!(
            doc.extensions_required().next().is_none(),
            "Export a GLB without required extensions or compression"
        );
        check!(
            doc.nodes().len() <= MAX_NODES
                && doc.images().len() <= 128
                && doc.animations().len() <= 256,
            "GLB exceeds node, image or animation limits"
        );
        for view in doc.views() {
            check!(
                view.offset()
                    .checked_add(view.length())
                    .is_some_and(|end| end <= bin.len()),
                "Buffer view outside binary chunk"
            );
        }
        for a in doc.accessors() {
            let view = a.view().ok_or("Missing accessor view")?;
            check!(
                a.sparse().is_none() && a.count() > 0 && a.count() <= MAX_INDICES,
                "Unsupported sparse, empty or oversized accessor"
            );
            let stride = view.stride().unwrap_or(a.size());
            check!(
                stride >= a.size()
                    && stride <= 252
                    && a.offset()
                        .checked_add((a.count() - 1) * stride + a.size())
                        .is_some_and(|end| end <= view.length()),
                "Invalid accessor stride or range"
            );
        }
        let nodes: Vec<_> = doc.nodes().collect();
        let mut rest = Vec::with_capacity(nodes.len());
        for node in &nodes {
            let transform = match node.transform() {
                gltf::scene::Transform::Matrix { matrix } => Transform {
                    matrix: Some(Mat4::from_cols_array_2d(&matrix)),
                    translation: Vec3::ZERO,
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
                gltf::scene::Transform::Decomposed {
                    translation,
                    rotation,
                    scale,
                } => Transform {
                    matrix: None,
                    translation: translation.into(),
                    rotation: Quat::from_array(rotation).normalize(),
                    scale: scale.into(),
                },
            };
            check!(
                transform.translation.is_finite()
                    && transform.rotation.is_finite()
                    && transform.scale.is_finite()
                    && transform.matrix.is_none_or(|m| m.is_finite()),
                "Invalid node transform"
            );
            rest.push(transform);
        }
        let scene = doc
            .default_scene()
            .or_else(|| doc.scenes().next())
            .ok_or("GLB has no scene")?;
        let mut order = vec![];
        let mut seen = vec![false; nodes.len()];
        for root in scene.nodes() {
            visit(root, None, 0, &mut seen, &mut order)?;
        }
        let mut model = Self {
            body: super::body::BodyRig::from_nodes(&nodes, &order)?,
            vertices: vec![],
            indices: vec![],
            batches: vec![],
            images: textures(&doc, bin)?,
            joint_count: 0,
            clips: vec![],
            center: Vec3::ZERO,
            size: Vec3::ZERO,
            rest,
            order,
            bindings: vec![],
        };
        let mut joints = std::collections::HashSet::new();
        for n in 0..model.order.len() {
            let node = &nodes[model.order[n].0];
            let Some(mesh) = node.mesh() else { continue };
            let base = model.bindings.len();
            let skin = node.skin();
            if let Some(skin) = &skin {
                let reader = skin.reader(|_| Some(bin));
                let count = skin.joints().len();
                check!(count > 0 && base + count <= 8192, "Invalid joint count");
                let inverse: Vec<_> = if let Some(a) = skin.inverse_bind_matrices() {
                    check!(
                        a.data_type() == Ty::F32 && a.dimensions() == Dim::Mat4,
                        "Expected floating-point inverse bind matrices"
                    );
                    reader
                        .read_inverse_bind_matrices()
                        .ok_or("Invalid inverse binds")?
                        .take(count)
                        .map(|m| Mat4::from_cols_array_2d(&m))
                        .collect()
                } else {
                    vec![Mat4::IDENTITY; count]
                };
                check!(
                    inverse.len() == count && inverse.iter().all(|m| m.is_finite()),
                    "Missing or nonfinite inverse binds"
                );
                for (joint, inverse) in skin.joints().zip(inverse) {
                    check!(seen[joint.index()], "Joint outside the active scene");
                    joints.insert(joint.index());
                    model.bindings.push(Binding {
                        node: joint.index(),
                        inverse,
                    });
                }
            } else {
                check!(base < 8192, "Too many mesh bindings");
                model.bindings.push(Binding {
                    node: node.index(),
                    inverse: Mat4::IDENTITY,
                });
            }
            for prim in mesh.primitives() {
                model.primitive(prim, bin, base, skin.is_some())?;
            }
        }
        check!(
            !model.indices.is_empty(),
            "No triangle geometry in active scene"
        );
        model.joint_count = joints.len();
        // Compute dimensions from the rest pose, before any action is applied.
        let palette = model.palette(Sample::default(), None);
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = -min;
        for v in &model.vertices {
            let mut p = Vec3::ZERO;
            for k in 0..4 {
                p += palette[v.joints[k] as usize].transform_point3(v.position.into())
                    * v.weights[k];
            }
            check!(p.is_finite(), "Invalid bind-pose vertex");
            min = min.min(p);
            max = max.max(p);
        }
        model.center = (min + max) * 0.5;
        model.size = (max - min).max(Vec3::splat(0.01));
        model.animations(&doc, bin)?;
        Ok(model)
    }

    fn primitive(
        &mut self,
        prim: gltf::Primitive<'_>,
        bin: &[u8],
        base: usize,
        skinned: bool,
    ) -> Result<(), String> {
        check!(
            prim.mode() == gltf::mesh::Mode::Triangles && prim.morph_targets().next().is_none(),
            "Use triangles without morph targets"
        );
        check!(
            prim.get(&Semantic::Joints(1)).is_none() && prim.get(&Semantic::Weights(1)).is_none(),
            "Limit skinning to four weights per vertex"
        );
        for (semantic, a) in prim.attributes() {
            let ty = a.data_type();
            let dim = a.dimensions();
            let scalar = ty == Ty::F32 || (a.normalized() && matches!(ty, Ty::U8 | Ty::U16));
            let valid = match semantic {
                Semantic::Positions | Semantic::Normals => dim == Dim::Vec3 && ty == Ty::F32,
                Semantic::Joints(_) => {
                    dim == Dim::Vec4 && matches!(ty, Ty::U8 | Ty::U16) && !a.normalized()
                }
                Semantic::TexCoords(_) => dim == Dim::Vec2 && scalar,
                Semantic::Colors(_) => matches!(dim, Dim::Vec3 | Dim::Vec4) && scalar,
                Semantic::Weights(_) => dim == Dim::Vec4 && scalar,
                _ => true,
            };
            check!(valid, "Unsupported vertex attribute layout");
        }
        if let Some(a) = prim.indices() {
            check!(
                a.dimensions() == Dim::Scalar
                    && matches!(a.data_type(), Ty::U8 | Ty::U16 | Ty::U32),
                "Expected unsigned indices"
            );
        }
        let reader = prim.reader(|_| Some(bin));
        let positions = reader.read_positions().ok_or("Missing vertex positions")?;
        let start = self.vertices.len();
        let count = positions.len();
        let first = self.indices.len();
        check!(
            start + count <= MAX_VERTICES && self.batches.len() < 2048,
            "Too many vertices or primitives"
        );
        check!(
            prim.attributes().all(|(_, a)| a.count() == count),
            "Mismatched vertex attribute lengths"
        );
        let mat = prim.material();
        let pbr = mat.pbr_metallic_roughness();
        let tint = Vec4::from_array(pbr.base_color_factor());
        let tex = pbr.base_color_texture();
        let mut uv = reader
            .read_tex_coords(tex.as_ref().map_or(0, |t| t.tex_coord()))
            .map(|t| t.into_f32());
        check!(
            tex.is_none() || uv.is_some(),
            "Base colour texture needs UVs"
        );
        let mut normals = reader.read_normals();
        let flat = normals.is_none();
        let mut colors = reader.read_colors(0).map(|c| c.into_rgba_f32());
        let mut joints = reader.read_joints(0).map(|j| j.into_u16());
        let mut weights = reader.read_weights(0).map(|w| w.into_f32());
        check!(
            !skinned || (joints.is_some() && weights.is_some()),
            "Skin needs JOINTS_0 and WEIGHTS_0"
        );
        for position in positions {
            let normal = normals.as_mut().and_then(Iterator::next).unwrap_or([0.; 3]);
            let uv = uv.as_mut().and_then(Iterator::next).unwrap_or([0.; 2]);
            let color = tint
                * Vec4::from_array(colors.as_mut().and_then(Iterator::next).unwrap_or([1.; 4]));
            check!(
                color.is_finite()
                    && position
                        .iter()
                        .chain(&normal)
                        .chain(&uv)
                        .all(|v| v.is_finite()),
                "Nonfinite vertex attribute"
            );
            let mut v = Vertex {
                position,
                normal,
                uv,
                color: color.to_array(),
                joints: [base as u32; 4],
                weights: [1., 0., 0., 0.],
            };
            if skinned {
                let j = joints
                    .as_mut()
                    .and_then(Iterator::next)
                    .ok_or("Short joint data")?;
                let w = weights
                    .as_mut()
                    .and_then(Iterator::next)
                    .ok_or("Short weight data")?;
                let sum: f32 = w.iter().sum();
                check!(
                    sum > 0. && sum.is_finite() && w.iter().all(|n| *n >= 0.),
                    "Invalid skin weights"
                );
                for k in 0..4 {
                    let index = base + j[k] as usize;
                    check!(index < self.bindings.len(), "Skin joint out of bounds");
                    v.joints[k] = index as u32;
                    v.weights[k] = w[k] / sum;
                }
            }
            self.vertices.push(v);
        }
        let n = prim.indices().map_or(count, |a| a.count());
        check!(
            n.is_multiple_of(3) && first + n <= MAX_INDICES,
            "Invalid or oversized triangle list"
        );
        if let Some(indices) = reader.read_indices() {
            for i in indices.into_u32() {
                check!((i as usize) < count, "Triangle index out of bounds");
                self.indices.push(start as u32 + i);
            }
        } else {
            check!(prim.indices().is_none(), "Unreadable triangle indices");
            self.indices.extend(start as u32..(start + count) as u32);
        }
        if flat {
            for triangle in self.indices[first..].as_chunks::<3>().0 {
                let [a, b, c] =
                    triangle.map(|i| Vec3::from_array(self.vertices[i as usize].position));
                let normal = (b - a).cross(c - a);
                for i in triangle {
                    let v = &mut self.vertices[*i as usize];
                    v.normal = (Vec3::from_array(v.normal) + normal).to_array();
                }
            }
            for v in &mut self.vertices[start..] {
                v.normal = Vec3::from_array(v.normal).normalize_or_zero().to_array();
            }
        }
        self.batches.push(Batch {
            hide_from_owner: mat.name() == Some("AtomicHead"),
            indices: first as u32..self.indices.len() as u32,
            image: tex.map(|t| t.texture().source().index()),
        });
        Ok(())
    }

    fn animations(&mut self, doc: &Gltf, bin: &[u8]) -> Result<(), String> {
        let mut total = 0;
        for anim in doc.animations() {
            let mut clip = Clip {
                name: anim
                    .name()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("Clip {}", anim.index() + 1)),
                duration: 0.,
                tracks: vec![],
            };
            for channel in anim.channels() {
                let keys = channel.sampler().input();
                let values = channel.sampler().output();
                check!(
                    keys.dimensions() == Dim::Scalar && keys.data_type() == Ty::F32,
                    "Expected float animation times"
                );
                let valid = match channel.target().property() {
                    gltf::animation::Property::Rotation => {
                        values.dimensions() == Dim::Vec4
                            && (values.data_type() == Ty::F32
                                || values.normalized()
                                    && matches!(
                                        values.data_type(),
                                        Ty::I8 | Ty::I16 | Ty::U8 | Ty::U16
                                    ))
                    }
                    gltf::animation::Property::MorphTargetWeights => false,
                    _ => values.dimensions() == Dim::Vec3 && values.data_type() == Ty::F32,
                };
                check!(valid, "Unsupported animation track layout or morph targets");
                let reader = channel.reader(|_| Some(bin));
                let node = channel.target().node().index();
                check!(
                    self.rest[node].matrix.is_none(),
                    "Animated node must use TRS"
                );
                let interpolation = channel.sampler().interpolation();
                let times = reader.read_inputs().ok_or("Missing key times")?;
                total += times.len();
                check!(total <= 1_000_000, "Animation key limit exceeded");
                let times: Vec<_> = times.collect();
                check!(
                    !times.is_empty()
                        && times.iter().all(|t| *t >= 0. && t.is_finite())
                        && times.windows(2).all(|t| t[1] > t[0]),
                    "Invalid key times"
                );
                let count = times.len()
                    * if interpolation == Interpolation::CubicSpline {
                        3
                    } else {
                        1
                    };
                check!(
                    channel.sampler().output().count() == count,
                    "Mismatched animation key count"
                );
                let values: Vec<_> = match reader.read_outputs().ok_or("Missing key values")? {
                    ReadOutputs::Translations(v) | ReadOutputs::Scales(v) => {
                        v.map(|a| Vec3::from_array(a).extend(0.)).collect()
                    }
                    ReadOutputs::Rotations(v) => v.into_f32().map(Vec4::from_array).collect(),
                    ReadOutputs::MorphTargetWeights(_) => {
                        return Err("Morph animations are unsupported".into());
                    }
                };
                check!(
                    values.len() == count && values.iter().all(|v| v.is_finite()),
                    "Invalid key values"
                );
                let property = channel.target().property();
                if property == gltf::animation::Property::Rotation {
                    let cubic = interpolation == Interpolation::CubicSpline;
                    check!(
                        values
                            .iter()
                            .skip(usize::from(cubic))
                            .step_by(if cubic { 3 } else { 1 })
                            .all(|v| v.length_squared() > 1e-8),
                        "Zero rotation quaternion"
                    );
                }
                clip.duration = clip.duration.max(*times.last().unwrap());
                clip.tracks.push(Track {
                    node,
                    property,
                    interpolation,
                    times,
                    values,
                });
            }
            self.clips.push(clip);
        }
        Ok(())
    }
}
