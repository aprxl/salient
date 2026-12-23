use crate::math::{AXES, Rotation, add, sub};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub type Vec3 = [f32; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
#[repr(u32)]
pub enum Material {
    Plaster,
    Concrete,
    Enamel,
    Glass,
    Snow,
    Asphalt,
    Tile,
    Steel,
    Wood,
    Brick,
    Pine,
    Orange,
    Grid,
    Stripe,
}
impl Material {
    pub const ALL: [Self; 14] = [
        Self::Plaster,
        Self::Concrete,
        Self::Enamel,
        Self::Glass,
        Self::Snow,
        Self::Asphalt,
        Self::Tile,
        Self::Steel,
        Self::Wood,
        Self::Brick,
        Self::Pine,
        Self::Orange,
        Self::Grid,
        Self::Stripe,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Box,
    Door,
    Spruce,
    #[value(skip)]
    Model,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Object {
    pub id: String,
    pub group: String,
    pub name: String,
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<crate::model::ModelRef>,
    pub position: Vec3,
    #[serde(default, skip_serializing_if = "unrotated")]
    pub rotation: Vec3,
    pub size: Vec3,
    pub material: Material,
    pub solid: bool,
    #[serde(default)]
    pub open: bool,
}
fn unrotated(r: &Vec3) -> bool {
    *r == [0.; 3]
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

impl Bounds {
    pub fn new(center: Vec3, size: Vec3) -> Self {
        Self {
            min: std::array::from_fn(|i| center[i] - size[i] / 2.),
            max: std::array::from_fn(|i| center[i] + size[i] / 2.),
        }
    }

    pub fn intersects(self, other: Self) -> bool {
        (0..3).all(|i| self.min[i] < other.max[i] - 0.0001 && self.max[i] > other.min[i] + 0.0001)
    }

    pub fn ray(self, origin: Vec3, direction: Vec3) -> Option<(f32, Vec3)> {
        let (mut near, mut far) = (f32::NEG_INFINITY, f32::INFINITY);
        let mut normal = [0.; 3];
        for i in 0..3 {
            if direction[i].abs() < 1e-7 {
                if origin[i] < self.min[i] || origin[i] > self.max[i] {
                    return None;
                }
                continue;
            }
            let a = (self.min[i] - origin[i]) / direction[i];
            let b = (self.max[i] - origin[i]) / direction[i];
            if a.min(b) > near {
                near = a.min(b);
                normal = [0.; 3];
                normal[i] = -direction[i].signum();
            }
            far = far.min(a.max(b));
            if far < near {
                return None;
            }
        }
        (near >= 0. && near.is_finite()).then_some((near, normal))
    }
}

impl Object {
    pub fn first_person(&self) -> bool {
        self.model.as_ref().is_some_and(|m| m.first_person)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.id.is_empty()
            || self.id.len() > 96
            || !self
                .id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        {
            return Err(format!("Invalid ID '{}'", self.id));
        }
        if self.name.trim().is_empty()
            || self.name.len() > 128
            || self.group.len() > 160
            || self.group.split('/').any(|s| s.trim().is_empty())
            || self
                .name
                .chars()
                .chain(self.group.chars())
                .any(char::is_control)
        {
            return Err(format!("{} needs a valid name and group", self.id));
        }
        if self
            .position
            .iter()
            .any(|v| !v.is_finite() || v.abs() > 10000.)
            || self.size.iter().any(|v| !(0.01..=1000.).contains(v))
            || self
                .rotation
                .iter()
                .any(|v| !v.is_finite() || v.abs() > 360000.)
        {
            return Err(format!(
                "{} needs a finite position and sizes from 0.01 to 1000 m",
                self.id
            ));
        }
        if self.open && self.kind != Kind::Door {
            return Err(format!("{} is not a door", self.id));
        }
        if self.model.is_some() != (self.kind == Kind::Model) {
            return Err(format!("{} needs a valid model reference", self.id));
        }
        if let Some(link) = &self.model {
            link.validate()?;
            if self.first_person() && self.solid {
                return Err("First-person objects cannot be solid".into());
            }
        }
        Ok(())
    }

    // The thin axis is the doorway normal. Pivot at the negative end of the long axis.
    pub fn pose(&self) -> (Vec3, Vec3) {
        let (mut p, mut s) = (self.position, self.size);
        if self.open {
            let (width, depth) = if s[0] > s[2] { (0, 2) } else { (2, 0) };
            let offset = (s[width] - s[depth]) * 0.5;
            p[width] -= offset;
            p[depth] += offset;
            p = add(
                self.position,
                self.orientation().apply(sub(p, self.position)),
            );
            s.swap(width, depth);
        }
        (p, s)
    }
    pub fn orientation(&self) -> Rotation {
        Rotation::from_degrees(self.rotation)
    }
    pub fn ray(&self, origin: Vec3, dir: Vec3) -> Option<(f32, Vec3)> {
        if self.first_person() {
            return None;
        }
        let (p, s) = self.pose();
        if self.rotation == [0.; 3] {
            return Bounds::new(p, s).ray(origin, dir);
        }
        let r = self.orientation();
        let (t, n) = Bounds::new([0.; 3], s).ray(r.inverse(sub(origin, p)), r.inverse(dir))?;
        Some((t, r.apply(n)))
    }
    pub fn bounds(&self) -> Bounds {
        let (p, s) = self.pose();
        let r = self.orientation();
        Bounds::new(p, AXES.map(|axis| r.extent(s, axis)))
    }
    pub fn collider(&self) -> Option<Bounds> {
        if !self.solid || self.first_person() {
            return None;
        }
        let (p, s) = self.solid_pose();
        Some(Bounds::new(
            p,
            AXES.map(|axis| self.orientation().extent(s, axis)),
        ))
    }
    pub fn solid_pose(&self) -> (Vec3, Vec3) {
        let (p, mut size) = self.pose();
        if self.kind == Kind::Spruce {
            size[0] *= 0.1;
            size[2] *= 0.1;
        }
        (p, size)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub camera: crate::camera::Camera,
    pub objects: Vec<Object>,
}

#[derive(Debug, Clone, Copy)]
pub struct Hit {
    pub index: usize,
    pub distance: f32,
    pub point: Vec3,
    pub normal: Vec3,
}

impl Scene {
    pub const MAX_OBJECTS: usize = 20000;
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err(format!("Unsupported scene version {}", self.version));
        }
        if self
            .camera
            .position
            .iter()
            .any(|v| !v.is_finite() || v.abs() > 10000.)
            || !self.camera.yaw.is_finite()
            || !self.camera.roll.is_finite()
            || !(-1.571..=1.571).contains(&self.camera.pitch)
        {
            return Err("Invalid scene camera".into());
        }
        if self.name.trim().is_empty()
            || self.name.len() > 128
            || self.name.chars().any(char::is_control)
        {
            return Err("Invalid scene name".into());
        }
        if self.objects.len() > Self::MAX_OBJECTS {
            return Err("Scene exceeds 20000 objects".into());
        }
        let mut ids = HashSet::new();
        if self.objects.iter().filter(|o| o.first_person()).count() > 1 {
            return Err("Only one first-person rig can be active".into());
        }
        for object in &self.objects {
            object.validate()?;
            if !ids.insert(&object.id) {
                return Err(format!("Duplicate ID {}", object.id));
            }
        }
        Ok(())
    }
    pub fn index(&self, id: &str) -> Result<usize, String> {
        self.objects
            .iter()
            .position(|o| o.id == id)
            .ok_or_else(|| format!("Unknown object '{id}'"))
    }
    pub fn cast(&self, origin: Vec3, direction: Vec3) -> Option<Hit> {
        self.cast_except(origin, direction, None)
    }

    pub fn cast_except(&self, origin: Vec3, direction: Vec3, ignore: Option<usize>) -> Option<Hit> {
        self.objects
            .iter()
            .enumerate()
            .filter(|(index, _)| Some(*index) != ignore)
            .filter_map(|(index, o)| {
                let (distance, normal) = o.ray(origin, direction)?;
                let point = std::array::from_fn(|i| origin[i] + direction[i] * distance);
                Some(Hit {
                    index,
                    distance,
                    point,
                    normal,
                })
            })
            .min_by(|a, b| a.distance.total_cmp(&b.distance))
    }
}
