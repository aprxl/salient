mod animation;
mod body;
mod import;

use animation::Transform;
pub use animation::{Clip, Playback, Pose, Sample};
pub use body::{BodyPose, CarryPose, GesturePose};
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelRef {
    pub file: String,
    #[serde(default)]
    pub clip: usize,
    #[serde(default)]
    pub first_person: bool,
    #[serde(skip)]
    pub asset: Option<Arc<Model>>,
}

impl PartialEq for ModelRef {
    fn eq(&self, other: &Self) -> bool {
        self.file == other.file
            && self.clip == other.clip
            && self.first_person == other.first_person
    }
}
impl ModelRef {
    pub fn is_body(&self) -> bool {
        self.first_person
            && self
                .asset
                .as_ref()
                .is_some_and(|model| model.body.is_some())
    }

    pub fn validate(&self) -> Result<(), String> {
        let name = self
            .file
            .strip_prefix("models/")
            .ok_or("Expected models/name.glb")?;
        if name.is_empty()
            || name.len() > 200
            || name.contains(['/', ':', '\\'])
            || !name.to_ascii_lowercase().ends_with(".glb")
        {
            return Err("Expected a single .glb filename inside models/".into());
        }
        if let Some(asset) = &self.asset
            && self.clip >= asset.clips.len().max(1)
        {
            return Err(format!("{} has no clip {}", self.file, self.clip));
        }
        Ok(())
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub joints: [u32; 4],
    pub weights: [f32; 4],
    pub color: [f32; 4],
}

#[derive(Debug)]
pub struct Batch {
    pub hide_from_owner: bool,
    pub indices: std::ops::Range<u32>,
    pub image: Option<usize>,
}

#[derive(Debug)]
struct Binding {
    node: usize,
    inverse: Mat4,
}

#[derive(Debug)]
pub struct Model {
    body: Option<body::BodyRig>,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub batches: Vec<Batch>,
    pub images: Vec<image::RgbaImage>,
    pub clips: Vec<Clip>,
    pub joint_count: usize,
    pub center: Vec3,
    pub size: Vec3,
    order: Vec<(usize, Option<usize>)>,
    rest: Vec<Transform>,
    bindings: Vec<Binding>,
}

impl Model {
    pub fn clip(&self, name: &str) -> Option<usize> {
        self.clips
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(name))
    }
    pub fn palette_len(&self) -> usize {
        self.bindings.len()
    }
    pub fn info(&self) -> serde_json::Value {
        serde_json::json!({"vertices":self.vertices.len(),"triangles":self.indices.len()/3,
            "joints":self.joint_count,"textures":self.images.len(),"size":self.size.to_array(),
            "clips":self.clips.iter().map(|c|serde_json::json!({"name":c.name,"seconds":c.duration})).collect::<Vec<_>>()})
    }
    pub fn placement(&self, object: &crate::scene::Object) -> Mat4 {
        let [x, y, z] = object.rotation.map(f32::to_radians);
        let rotation = Quat::from_euler(glam::EulerRot::ZYX, z, y, x);
        let mut scale = Vec3::from_array(object.size);
        let mut origin = Vec3::ZERO;
        if !object.first_person() {
            scale /= self.size;
            origin = -self.center;
        }
        Mat4::from_scale_rotation_translation(scale, rotation, object.position.into())
            * Mat4::from_translation(origin)
    }
}
