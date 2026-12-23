use crate::ui::Layout;
use atomic::{
    camera::Camera,
    equipment::Item,
    model::{Model, ModelRef, Sample},
    scene::{Kind, Material, Object, Scene},
};
use atomos::input::InputEvent;
use glam::Vec3;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use winit::{event::MouseButton, keyboard::KeyCode};

pub const STUDIO_FOV: f32 = 36_f32.to_radians();

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Back,
    Open,
    Select(usize),
    Fit,
    Grid,
    Play,
    Clip(i32),
    Speed,
    Loop,
    Seek,
}

#[derive(Clone, Copy)]
enum Drag {
    Orbit,
    Pan,
    Seek,
}

pub struct Entry {
    pub name: String,
    pub file: String,
    pub asset: Arc<Model>,
    opened_from: Option<PathBuf>,
}

pub struct Viewer {
    pub scene: Scene,
    pub entries: Vec<Entry>,
    pub index: usize,
    pub scroll: usize,
    pub playing: bool,
    pub looping: bool,
    pub grid: bool,
    pub time: f32,
    pub clip: usize,
    pub speed_index: usize,
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pan: Vec3,
    drag: Option<Drag>,
}

impl Layout {
    pub fn studio(&self) -> [f32; 4] {
        let [w, h] = self.size;
        let left = if w < 1150. { 207. } else { 255. };
        [left, 52., (w - left).max(1.), (h - 188.).max(1.)]
    }
    pub fn timeline(&self) -> (f32, f32) {
        let [x, _, w, _] = self.studio();
        (x + 22., w - 44.)
    }
    pub fn list_rows(&self) -> usize {
        ((self.size[1] - 478.) / 37.).max(1.) as usize
    }
}

impl Viewer {
    pub fn new(source: &Scene, selection: Option<usize>) -> Result<Self, String> {
        let mut entries = vec![];
        for item in Item::ALL {
            entries.push(Entry {
                name: item.name().into(),
                file: item.file().into(),
                asset: item.asset()?,
                opened_from: None,
            });
        }
        let mut initial = 0;
        for (i, obj) in source.objects.iter().enumerate() {
            let Some(link) = &obj.model else { continue };
            let Some(asset) = &link.asset else { continue };
            let file = link.file.trim_start_matches("models/");
            let index = entries
                .iter()
                .position(|v| Arc::ptr_eq(&v.asset, asset))
                .unwrap_or_else(|| {
                    entries.push(Entry {
                        name: obj.name.clone(),
                        file: file.into(),
                        asset: asset.clone(),
                        opened_from: None,
                    });
                    entries.len() - 1
                });
            if selection == Some(i) {
                initial = index;
            }
        }
        for (name, file, bytes) in [
            (
                "Field operator",
                "field_body.glb",
                include_bytes!("../../scenes/models/field_body.glb").as_slice(),
            ),
            (
                "Field gloves",
                "field_arms.glb",
                include_bytes!("../../scenes/models/field_arms.glb").as_slice(),
            ),
        ] {
            if !entries.iter().any(|e| e.file == file) {
                entries.push(Entry {
                    name: name.into(),
                    file: file.into(),
                    asset: Arc::new(Model::parse(bytes)?),
                    opened_from: None,
                });
            }
        }
        let mut viewer = Self {
            scene: Scene {
                version: 1,
                name: "Model viewer".into(),
                camera: Camera::default(),
                objects: vec![],
            },
            entries,
            index: 0,
            scroll: 0,
            playing: false,
            looping: true,
            grid: true,
            time: 0.,
            clip: 0,
            speed_index: 2,
            yaw: 0.,
            pitch: 0.,
            zoom: 1.,
            pan: Vec3::ZERO,
            drag: None,
        };
        viewer.select(initial);
        Ok(viewer)
    }

    pub fn entry(&self) -> &Entry {
        &self.entries[self.index]
    }
    pub fn animated(&self) -> bool {
        !self.entry().asset.clips.is_empty()
    }
    pub fn duration(&self) -> f32 {
        self.entry()
            .asset
            .clips
            .get(self.clip)
            .map_or(6., |c| c.duration)
    }
    pub fn speed(&self) -> f32 {
        [0.25, 0.5, 1., 1.5, 2.][self.speed_index]
    }
    pub fn sample(&self) -> Sample {
        Sample {
            clip: self.clip,
            seconds: if self.animated() { self.time } else { 0. },
        }
    }
    pub fn select(&mut self, index: usize) {
        if index >= self.entries.len() {
            return;
        }
        self.index = index;
        self.drag = None;
        self.time = 0.;
        let entry = &self.entries[index];
        self.clip = entry.asset.clip("Idle").unwrap_or(0);
        self.playing = !entry.asset.clips.is_empty();
        let size = entry.asset.size * (1.9 / entry.asset.size.max_element());
        self.scene.objects = vec![Object {
            id: "preview".into(),
            group: "Preview".into(),
            name: entry.name.clone(),
            kind: Kind::Model,
            position: [0.; 3],
            size: size.into(),
            rotation: if entry.file == "crowbar.glb" {
                [49., 0., 0.]
            } else {
                [0.; 3]
            },
            material: Material::Concrete,
            solid: false,
            open: false,
            model: Some(ModelRef {
                file: format!("models/{}", entry.file),
                clip: 0,
                first_person: false,
                asset: Some(entry.asset.clone()),
            }),
        }];
        self.fit();
    }
    pub fn open(&mut self, path: &Path, layout: &Layout) -> Result<(), String> {
        let asset = Arc::new(Model::parse(&Model::read(path)?)?);
        let file = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        // Reopening an export from Blender refreshes its existing preview.
        // Parse first so a partial write never replaces a good mesh.
        let index = if let Some(i) = self
            .entries
            .iter()
            .position(|e| e.opened_from.as_deref() == Some(path))
        {
            self.entries[i].asset = asset;
            i
        } else {
            self.entries.push(Entry {
                name,
                file,
                asset,
                opened_from: Some(path.to_owned()),
            });
            self.entries.len() - 1
        };
        self.select(index);
        self.reveal(layout);
        Ok(())
    }
    pub fn reveal(&mut self, layout: &Layout) {
        self.scroll = self.scroll.clamp(
            (self.index + 1).saturating_sub(layout.list_rows()),
            self.index,
        );
    }
    fn fit(&mut self) {
        self.yaw = match self.entry().file.as_str() {
            "compact.glb" => 1.33,
            "crowbar.glb" => 1.4,
            _ => std::f32::consts::PI - 0.18,
        };
        self.pitch = -0.13;
        self.zoom = 1.;
        self.pan = Vec3::ZERO;
        if !self.animated() {
            self.time = 0.;
        }
    }
    pub fn camera(&self, [_, _, w, h]: [f32; 4]) -> Camera {
        let mut camera = Camera {
            position: [0.; 3],
            yaw: self.yaw,
            pitch: self.pitch,
            roll: 0.,
        };
        if !self.animated() {
            camera.yaw += std::f32::consts::TAU * self.time / self.duration();
        }
        // Fit the whole bounding sphere so even the near end of a long
        // object stays inside the frame as the turntable comes around.
        let radius = Vec3::from_array(self.scene.objects[0].size).length() * 0.5;
        let half_angle = ((STUDIO_FOV * 0.5).tan() * (w / h).min(1.)).atan();
        let distance = 1.05 * radius / half_angle.sin() / self.zoom;
        camera.position = (self.pan - Vec3::from_array(camera.basis().1) * distance).into();
        camera
    }
    pub fn cancel_drag(&mut self) {
        self.drag = None;
    }
    pub fn tick(&mut self, dt: f32) -> bool {
        if !self.playing {
            return false;
        }
        self.time += dt * self.speed();
        let d = self.duration();
        if self.time >= d {
            if self.looping && d > 0. {
                self.time %= d;
            } else {
                self.time = d;
                self.playing = false;
            }
        }
        self.playing
    }
    fn seek(&mut self, x: f32, layout: &Layout) {
        let (left, width) = layout.timeline();
        self.time = ((x - left) / width).clamp(0., 1.) * self.duration();
        self.playing = false;
    }
    fn step(&mut self, sign: f32) {
        self.playing = false;
        self.time = (self.time + sign / 30.).clamp(0., self.duration());
    }
    pub fn command(&mut self, cmd: Command, x: f32, layout: &Layout) -> Result<bool, String> {
        use Command::*;
        match cmd {
            Back => return Ok(true),
            Open => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Binary glTF", &["glb"])
                    .pick_file()
                {
                    self.open(&path, layout)?;
                }
            }
            Select(i) => self.select(i),
            Grid => self.grid = !self.grid,
            Fit => self.fit(),
            Play => {
                if !self.playing && self.time >= self.duration() {
                    self.time = 0.;
                }
                self.playing = !self.playing;
            }
            Clip(step) => {
                if self.animated() {
                    self.clip = (self.clip as i32 + step)
                        .rem_euclid(self.entry().asset.clips.len() as i32)
                        as usize;
                    self.time = 0.;
                } else {
                    self.step(step as f32);
                }
            }
            Speed => self.speed_index = (self.speed_index + 1) % 5,
            Loop => self.looping = !self.looping,
            Seek => {
                self.drag = Some(Drag::Seek);
                self.seek(x, layout);
            }
        }
        Ok(false)
    }

    pub fn input(
        &mut self,
        event: &InputEvent,
        hit: Option<Command>,
        cursor: (f32, f32),
        layout: &Layout,
    ) -> Result<bool, String> {
        use Command::*;
        use KeyCode::*;
        let [left, top, width, h] = layout.studio();
        let inside = (left..left + width).contains(&cursor.0) && (top..top + h).contains(&cursor.1);
        match event {
            InputEvent::Focus(false) => self.cancel_drag(),
            InputEvent::Key {
                code: Some(k),
                state,
                repeat,
                ..
            } if state.is_pressed() => {
                if *repeat && !matches!(k, ArrowLeft | ArrowRight) {
                    return Ok(false);
                }
                let cmd = match k {
                    Escape | KeyV => Back,
                    KeyF => Fit,
                    KeyG => Grid,
                    Space => Play,
                    ArrowLeft | ArrowRight => {
                        self.step(if *k == ArrowLeft { -1. } else { 1. });
                        return Ok(false);
                    }
                    ArrowUp => Clip(-1),
                    ArrowDown => Clip(1),
                    Home => {
                        self.time = 0.;
                        return Ok(false);
                    }
                    _ => return Ok(false),
                };
                return self.command(cmd, cursor.0, layout);
            }
            InputEvent::MouseButton { button, state, .. } => {
                if state.is_pressed() {
                    if *button == MouseButton::Left
                        && let Some(cmd) = hit
                    {
                        return self.command(cmd, cursor.0, layout);
                    }
                    if inside {
                        self.drag = match button {
                            MouseButton::Left => Some(Drag::Orbit),
                            MouseButton::Right | MouseButton::Middle => Some(Drag::Pan),
                            _ => None,
                        };
                    }
                } else {
                    if matches!(self.drag, Some(Drag::Seek)) {
                        self.seek(cursor.0, layout);
                    }
                    self.cancel_drag();
                }
            }
            InputEvent::MouseMoved {
                delta: (dx, dy), ..
            } => match self.drag {
                Some(Drag::Orbit) => {
                    self.yaw -= dx * 0.009;
                    self.pitch = (self.pitch + dy * 0.009).clamp(-1.54, 1.54);
                }
                Some(Drag::Pan) => {
                    let camera = self.camera(layout.studio());
                    let (right, forward) = camera.basis();
                    let right = Vec3::from_array(right);
                    let up = right.cross(forward.into());
                    let scale = (Vec3::from_array(camera.position) - self.pan).length()
                        * 2.
                        * (STUDIO_FOV / 2.).tan()
                        / h;
                    self.pan += (up * *dy - right * *dx) * scale;
                }
                Some(Drag::Seek) => self.seek(cursor.0, layout),
                None => {}
            },
            InputEvent::Scroll { delta: (_, dy) } if inside => {
                self.zoom = (self.zoom * (dy * 0.14).exp()).clamp(0.22, 6.)
            }
            InputEvent::Scroll { delta: (_, dy) } if cursor.0 < left => {
                self.scroll = self
                    .scroll
                    .saturating_add_signed((-dy * 2.).round() as isize)
                    .min(self.entries.len().saturating_sub(layout.list_rows()));
            }
            _ => {}
        }
        Ok(false)
    }
}
