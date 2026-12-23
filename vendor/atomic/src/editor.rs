use crate::gizmo::{Drag, Gizmo, Tool};
use crate::ui::{Action, Controls, Layout};
use atomic::{
    camera::Camera,
    controller::{ControllerSettings, Setting},
    document::Document,
    equipment::Item,
    scene::{Kind, Material, Object, Scene},
    simulation::{Play, PlayerInput},
};
use atomos::input::{Input, InputEvent};
use std::collections::HashSet;
use winit::{
    event::MouseButton,
    keyboard::{KeyCode, ModifiersState},
};

mod models;
#[cfg(test)]
mod tests;
pub mod viewer;
pub use models::AnimationPreview;

#[derive(Clone, Copy, PartialEq)]
pub enum Numeric {
    Transform(usize),
    Player(Setting),
}

pub struct Number {
    pub field: Numeric,
    pub text: String,
    pub fresh: bool,
}

pub struct Editor {
    pub viewer: Option<viewer::Viewer>,
    pub animation: AnimationPreview,
    pub doc: Document,
    pub camera: Camera,
    pub play: Option<Play>,
    pub selected: Option<usize>,
    pub expanded: HashSet<String>,
    pub scroll: usize,
    pub number: Option<Number>,
    pub message: String,
    pub captured: bool,
    pub closing: bool,
    pub exit: bool,
    pub cursor: (f32, f32),
    pub controls: Controls,
    pub layout: Layout,
    pub tool: Tool,
    pub drag: Option<Drag>,
    pub map_menu: bool,
    pub debug: bool,
    pub settings: ControllerSettings,
    pub player_tab: bool,
    pub play_panel: bool,
    pub slider: Option<(Setting, f32)>,
    preview_revision: u64,
}

impl Editor {
    pub fn new(doc: Document, size: [f32; 2]) -> Self {
        let mut editor = Self {
            viewer: None,
            animation: AnimationPreview::default(),
            camera: doc.scene().camera,
            doc,
            play: None,
            selected: None,
            expanded: HashSet::new(),
            scroll: 0,
            number: None,
            message: String::new(),
            captured: false,
            closing: false,
            exit: false,
            cursor: (-1., -1.),
            controls: Controls::default(),
            layout: Layout::new(size),
            tool: Tool::Move,
            drag: None,
            map_menu: false,
            debug: false,
            settings: ControllerSettings::default(),
            player_tab: false,
            play_panel: false,
            slider: None,
            preview_revision: 0,
        };
        if !editor.doc.scene().objects.is_empty() {
            for o in &editor.doc.scene().objects {
                if o.first_person() {
                    editor.expanded.insert(o.group.clone());
                    if let Some((group, _)) = o.group.split_once('/') {
                        editor.expanded.insert(group.to_owned());
                    }
                }
            }
            editor.select(Some(0));
        }
        editor
    }

    pub fn scene(&self) -> &Scene {
        if let Some(viewer) = &self.viewer {
            return &viewer.scene;
        }
        self.play
            .as_ref()
            .map_or_else(|| self.doc.scene(), |p| &p.scene)
    }
    pub fn revision(&self) -> (u64, u64, u64) {
        (
            self.doc.revision(),
            self.play.as_ref().map_or(0, |p| p.revision),
            self.preview_revision,
        )
    }
    pub fn preview(&self) -> Option<(usize, &Object)> {
        Some((self.selected?, &self.drag.as_ref()?.preview))
    }
    pub fn object(&self) -> Option<&Object> {
        self.preview()
            .map(|(_, object)| object)
            .or_else(|| self.doc.scene().objects.get(self.selected?))
    }
    pub fn handles(&self) -> Option<Gizmo> {
        if self.play.is_some() || self.captured || self.object().is_some_and(Object::first_person) {
            return None;
        }
        Gizmo::new(self.tool, self.object()?, self.camera, self.area())
    }
    pub fn cancel_drag(&mut self) {
        if let Some(viewer) = &mut self.viewer {
            viewer.cancel_drag();
        }
        self.animation.scrubbing = false;
        self.slider = None;
        if self.drag.take().is_some() {
            self.preview_revision += 1;
        }
    }
    pub fn view(&self) -> Camera {
        if let Some(viewer) = &self.viewer {
            return viewer.camera(self.area());
        }
        self.play
            .as_ref()
            .map_or(self.camera, |p| p.player.camera())
    }
    pub fn area(&self) -> [f32; 4] {
        if self.viewer.is_some() {
            return self.layout.studio();
        }
        if self.play.is_some() {
            [0., 0., self.layout.size[0], self.layout.size[1]]
        } else {
            self.layout.viewport()
        }
    }

    pub fn select(&mut self, selected: Option<usize>) {
        self.animation.restart();
        let selected = selected.filter(|i| *i < self.doc.scene().objects.len());
        self.selected = selected;
        self.number = None;
        if let Some(i) = selected {
            let mut group = self.doc.scene().objects[i].group.as_str();
            loop {
                self.expanded.insert(group.to_owned());
                let Some((parent, _)) = group.rsplit_once('/') else {
                    break;
                };
                group = parent;
            }
        }
        self.refresh_rows();
        if let Some(i) = selected {
            self.scroll = self.controls.reveal(self, i);
        }
    }

    fn refresh_rows(&mut self) {
        self.controls.rebuild(self.doc.scene(), &self.expanded);
        self.scroll = self.scroll.min(self.controls.max_scroll(self));
    }

    pub fn request_close(&mut self) {
        if self.viewer.is_some() {
            self.exit_viewer();
        }
        self.cancel_drag();
        self.map_menu = false;
        self.captured = false;
        self.play = None;
        self.play_panel = false;
        self.closing = self.doc.dirty();
        self.exit = !self.closing;
        self.number = None;
    }
    fn enter(&mut self, mut play: Play) {
        self.map_menu = false;
        play.player.settings = self.settings;
        self.play_panel = false;
        self.play = Some(play);
        self.captured = true;
        self.message.clear();
    }

    fn apply_settings(&mut self, settings: ControllerSettings) {
        self.settings = settings;
        if let Some(play) = &mut self.play {
            play.player.settings = settings;
        }
        self.message.clear();
    }

    fn tune(&mut self, key: Setting, value: f32) -> Result<(), String> {
        let mut settings = self.settings;
        settings.set(key, value)?;
        self.apply_settings(settings);
        Ok(())
    }

    fn slide(&mut self, key: Setting) -> Result<(), String> {
        let r = self.settings.range(key);
        let (left, width) = self.layout.slider();
        let t = ((self.cursor.0 - left) / width).clamp(0., 1.);
        let value = r.min + t * (r.max - r.min);
        let snapped = ((value / r.step).round() * r.step * 100.).round() / 100.;
        self.tune(key, snapped.clamp(r.min, r.max))
    }

    fn show_player(&mut self, open: bool) {
        self.slider = None;
        self.number = None;
        self.message.clear();
        if self.play.is_some() {
            self.play_panel = open;
            self.captured = !open;
        } else {
            self.player_tab = open;
        }
    }
    fn click_world(&mut self, mods: ModifiersState) -> Result<(), String> {
        let [x, y, w, h] = self.area();
        let uv = [(self.cursor.0 - x) / w, (self.cursor.1 - y) / h];
        if !(0. ..=1.).contains(&uv[0]) || !(0. ..=1.).contains(&uv[1]) {
            return Ok(());
        }
        let ray = self.camera.ray(uv, w / h);
        if mods.control_key() {
            let index = self.selected.ok_or("Select an object to place")?;
            if self.doc.scene().objects[index].first_person() {
                return Err("Use camera offsets for first-person arms".into());
            }
            let hit = self
                .scene()
                .cast_except(self.camera.position, ray, self.selected)
                .ok_or("Click a surface to place the selection")?;
            return self.doc.edit(index, |object| {
                let (p, s) = object.pose();
                let offset = object.orientation().extent(s, hit.normal) * 0.5;
                for (axis, coordinate) in p.into_iter().enumerate() {
                    object.position[axis] +=
                        hit.point[axis] + hit.normal[axis] * offset - coordinate;
                }
            });
        }
        let hit = self.scene().cast(self.camera.position, ray);
        if mods.shift_key() {
            let hit = hit
                .filter(|h| h.normal[1] > 0.)
                .ok_or("Shift-click a clear floor or path")?;
            self.enter(Play::at(self.scene(), hit.point, self.camera.yaw)?);
        } else {
            self.select(hit.map(|h| h.index));
        }
        Ok(())
    }

    fn set_number(&mut self, field: usize, value: f32) -> Result<(), String> {
        let i = self.selected.ok_or("Select an object")?;
        self.doc.edit(i, |o| match field / 3 {
            0 => o.position[field] = value,
            1 => o.size[field % 3] = value,
            _ => o.rotation[field % 3] = value,
        })
    }
    fn commit(&mut self) -> Result<(), String> {
        if let Some(edit) = &self.number {
            if !edit.fresh {
                let v = edit
                    .text
                    .parse::<f32>()
                    .map_err(|_| "Enter a valid number")?;
                match edit.field {
                    Numeric::Transform(i) => self.set_number(i, v)?,
                    Numeric::Player(key) => self.tune(key, v)?,
                }
            }
            self.number = None;
        }
        Ok(())
    }
    pub fn value(&self, field: usize) -> f32 {
        let o = self.object().expect("selected object");
        [o.position, o.size, o.rotation][field / 3][field % 3]
    }
    fn insert(&mut self, duplicate: bool) -> Result<(), String> {
        let mut object = if duplicate {
            let mut o = self.doc.scene().objects[self.selected.ok_or("Select an object")?].clone();
            o.position[0] += o.size[0] + 0.1;
            o
        } else {
            let ray = self.camera.basis().1;
            let position = std::array::from_fn(|i| self.camera.position[i] + ray[i] * 4.);
            Object {
                model: None,
                id: String::new(),
                group: "Objects".into(),
                name: "Box".into(),
                kind: Kind::Box,
                position,
                rotation: [0.; 3],
                size: [1.; 3],
                material: Material::Concrete,
                solid: true,
                open: false,
            }
        };
        let mut suffix = self.scene().objects.len() + 1;
        loop {
            object.id = format!("object.{suffix:05}");
            if self.scene().index(&object.id).is_err() {
                break;
            }
            suffix += 1;
        }
        let index = self.doc.insert(object)?;
        self.select(Some(index));
        Ok(())
    }

    pub fn action(&mut self, action: Action) -> Result<(), String> {
        use Action::*;
        self.message.clear();
        if action != Maps {
            self.map_menu = false;
        }
        match action {
            Viewer => {
                self.commit()?;
                let mut viewer = viewer::Viewer::new(self.doc.scene(), self.selected)?;
                viewer.reveal(&self.layout);
                self.cancel_drag();
                self.captured = false;
                self.viewer = Some(viewer);
                self.preview_revision += 1;
            }
            Browse(_) => return Err("Open the viewer first".into()),
            ImportModel => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Binary glTF", &["glb"])
                    .pick_file()
                {
                    self.import_glb(&path)?;
                }
            }
            Role => self.switch_role()?,
            Clip(step) => self.change_clip(step)?,
            Restart => self.animation.restart(),
            Scrub => {
                self.animation.scrubbing = true;
                self.scrub();
            }
            Pause => self.animation.paused = !self.animation.paused,
            ShowPlayer(open) => self.show_player(open),
            Tune(key) => {
                self.number = Some(Number {
                    field: Numeric::Player(key),
                    text: self.settings[key].to_string(),
                    fresh: true,
                });
            }
            Slide(key) => {
                self.slider = Some((key, self.settings[key]));
                self.slide(key)?;
            }
            Defaults => self.apply_settings(ControllerSettings::default()),
            Mode(tool) => self.tool = tool,
            Maps => self.map_menu = !self.map_menu,
            Load(index) => {
                if self.doc.dirty() {
                    return Err("Save your edits or undo them before switching maps".into());
                }
                let doc = Document::load(&crate::map_path(index))?;
                let revision = self.preview_revision + 1;
                *self = Self {
                    settings: self.settings,
                    player_tab: self.player_tab,
                    preview_revision: revision,
                    ..Self::new(doc, self.layout.size)
                };
            }
            Cancel => {
                self.closing = false;
                self.number = None;
            }
            Discard => self.exit = true,
            Save => {
                self.commit()?;
                self.doc.save()?;
                self.exit = self.closing;
            }
            Start => self.enter(Play::below(self.scene(), self.camera)?),
            Select(index) => self.select(Some(index)),
            Expand(path) => {
                if !self.expanded.remove(&path) {
                    self.expanded.insert(path);
                }
                self.refresh_rows();
            }
            Undo | Redo => {
                let selected = self.doc.history(matches!(action, Redo))?;
                self.select(selected);
            }
            Add | Duplicate => self.insert(matches!(action, Duplicate))?,
            _ => {
                let index = self.selected.ok_or("Select an object")?;
                let o = &self.doc.scene().objects[index];
                match action {
                    Delete => {
                        self.doc.remove(index)?;
                        self.select(None);
                    }
                    ToggleDoor if o.kind == Kind::Door => {
                        self.doc.edit(index, |o| o.open = !o.open)?
                    }
                    ToggleDoor => return Err("Select a door to open it".into()),
                    Collision => self.doc.edit(index, |o| o.solid = !o.solid)?,
                    Surface => self.doc.edit(index, |o| {
                        o.material = Material::ALL[(o.material as usize + 1) % Material::ALL.len()]
                    })?,
                    Focus if o.model.as_ref().is_some_and(|m| m.is_body()) => self.focus_body(),
                    Focus if o.first_person() => self.animation.restart(),
                    Focus => {
                        let (p, s) = o.pose();
                        let distance = s[0].max(s[1]).max(s[2]) * 1.15 + 1.;
                        let yaw = if s[0] < s[2] {
                            -std::f32::consts::FRAC_PI_2
                        } else {
                            0.
                        };
                        self.camera = Camera {
                            roll: 0.,
                            position: [
                                p[0] - yaw.sin() * distance,
                                p[1] + 0.25 * distance,
                                p[2] + yaw.cos() * distance,
                            ],
                            yaw,
                            pitch: -0.245,
                        };
                    }
                    Field(field) => {
                        self.number = Some(Number {
                            field: Numeric::Transform(field),
                            text: self.value(field).to_string(),
                            fresh: true,
                        })
                    }
                    _ => unreachable!(),
                }
            }
        }
        Ok(())
    }

    fn key(&mut self, key: KeyCode, mods: ModifiersState) -> Result<(), String> {
        use Action::*;
        use KeyCode::*;
        if self.drag.is_some() {
            if key == Escape {
                self.cancel_drag();
            }
            return Ok(());
        }
        if self.animation.scrubbing {
            if key == Escape {
                self.animation.scrubbing = false;
            }
            return Ok(());
        }
        if self.map_menu {
            self.map_menu = false;
            return Ok(());
        }
        if self.closing {
            return match key {
                Escape => self.action(Cancel),
                Enter => self.action(Save),
                _ => Ok(()),
            };
        }
        if key == Escape
            && let Some((setting, previous)) = self.slider.take()
        {
            self.tune(setting, previous)?;
            return Ok(());
        }
        if key == F4 {
            self.commit()?;
            let open = if self.play.is_some() {
                self.play_panel
            } else {
                self.player_tab
            };
            self.show_player(!open);
            return Ok(());
        }
        if let Some(edit) = &mut self.number {
            match key {
                Escape => {
                    self.number = None;
                    self.message.clear();
                }
                Enter | NumpadEnter => {
                    self.commit()?;
                    self.message.clear();
                }
                Backspace => {
                    if edit.fresh {
                        edit.text.clear();
                        edit.fresh = false;
                    } else {
                        edit.text.pop();
                    }
                }
                KeyA if mods.control_key() => edit.fresh = true,
                KeyS if mods.control_key() && self.play.is_none() => self.action(Save)?,
                _ => {}
            }
            return Ok(());
        }
        if let Some(play) = &mut self.play {
            if key == Escape {
                self.play = None;
                self.play_panel = false;
                self.captured = false;
                self.message.clear();
            } else if key == F3 {
                self.debug = !self.debug;
            } else if key == KeyR && (self.captured || self.play_panel) {
                play.reset();
                self.message.clear();
            } else if key == KeyF && (self.captured || self.play_panel) {
                self.message.clear();
                play.interact()?;
            } else if self.captured && !self.play_panel {
                let item = match key {
                    Digit1 | Numpad1 => Some(Item::Crowbar),
                    Digit2 | Numpad2 => Some(Item::Pistol),
                    Digit0 | Numpad0 => None,
                    _ => return Ok(()),
                };
                play.equip(item)?;
                self.message.clear();
            }
            return Ok(());
        }
        if self.slider.is_some() {
            return Ok(());
        }
        if mods.control_key() {
            return match key {
                KeyS => self.action(Save),
                KeyD => self.action(Duplicate),
                KeyZ if !mods.shift_key() => self.action(Action::Undo),
                KeyY | KeyZ => self.action(Redo),
                _ => Ok(()),
            };
        }
        match key {
            Escape => {
                self.captured = false;
                self.message.clear();
            }
            F5 => self.action(Start)?,
            KeyV if !self.captured => self.action(Viewer)?,
            KeyF => self.action(Focus)?,
            Home => self.camera = self.doc.scene().camera,
            KeyW if !self.captured => self.action(Mode(Tool::Move))?,
            KeyE if !self.captured => self.action(Mode(Tool::Rotate))?,
            KeyR if !self.captured => self.action(Mode(Tool::Scale))?,
            KeyO if !self.captured => self.action(ToggleDoor)?,
            KeyCode::Delete => self.action(Action::Delete)?,
            _ => {}
        }
        Ok(())
    }

    fn exit_viewer(&mut self) {
        self.viewer = None;
        self.preview_revision += 1;
        self.message.clear();
    }

    fn event(&mut self, event: &InputEvent) -> Result<(), String> {
        if let Some(viewer) = &mut self.viewer {
            match event {
                InputEvent::MouseMoved { position, .. }
                | InputEvent::MouseButton { position, .. } => self.cursor = *position,
                _ => {}
            }
            let hit = match self.controls.hit(self.cursor) {
                Some(Action::Browse(cmd)) => Some(cmd),
                _ => None,
            };
            if matches!(event, InputEvent::MouseButton { state, .. } | InputEvent::Key { state, .. } if state.is_pressed())
            {
                self.message.clear();
            }
            if viewer.input(event, hit, self.cursor, &self.layout)? {
                self.exit_viewer();
            }
            return Ok(());
        }
        match event {
            InputEvent::Focus(false) => {
                self.captured = false;
                self.cancel_drag();
            }
            InputEvent::MouseMoved { position, .. } => {
                self.cursor = *position;
                if self.animation.scrubbing {
                    self.scrub();
                    return Ok(());
                }
                if let Some((key, _)) = self.slider {
                    return self.slide(key);
                }
                if let Some(drag) = &mut self.drag {
                    drag.update(*position);
                    self.preview_revision += 1;
                }
            }
            InputEvent::Key {
                code: Some(k),
                state,
                repeat,
                modifiers,
            } if state.is_pressed() && (!repeat || *k == KeyCode::Backspace) => {
                self.key(*k, *modifiers)?
            }
            InputEvent::Text(s) => {
                if let Some(edit) = &mut self.number {
                    for c in s
                        .chars()
                        .filter(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | ','))
                    {
                        if edit.fresh {
                            edit.fresh = false;
                            edit.text.clear();
                        }
                        if edit.text.len() < 12 {
                            edit.text.push(if c == ',' { '.' } else { c });
                        }
                    }
                }
            }
            InputEvent::MouseButton {
                button,
                state,
                position,
                modifiers,
            } => {
                self.cursor = *position;
                if self.animation.scrubbing {
                    if *button == MouseButton::Left && !state.is_pressed() {
                        self.scrub();
                        self.animation.scrubbing = false;
                    }
                    return Ok(());
                }
                if let Some((key, _)) = self.slider {
                    if *button == MouseButton::Left && !state.is_pressed() {
                        self.slider = None;
                        self.slide(key)?;
                    }
                    return Ok(());
                }
                if self.drag.is_some() {
                    if *button == MouseButton::Left && !state.is_pressed() {
                        let mut drag = self.drag.take().unwrap();
                        drag.update(*position);
                        self.preview_revision += 1;
                        self.doc
                            .edit(self.selected.unwrap(), |o| *o = drag.preview)?;
                    }
                    return Ok(());
                }
                if self.play_panel {
                    if *button == MouseButton::Left && state.is_pressed() {
                        self.commit()?;
                        if let Some(action) = self.controls.hit(*position) {
                            self.action(action)?;
                        } else if position.0 < self.layout.size[0] - crate::ui::PANEL_WIDTH {
                            self.show_player(false);
                        }
                    }
                } else if self.play.is_some() {
                    if *button == MouseButton::Left && state.is_pressed() {
                        if self.captured {
                            self.play.as_mut().unwrap().punch();
                        } else {
                            self.captured = true;
                        }
                    }
                } else if *button == MouseButton::Right {
                    self.captured =
                        state.is_pressed() && self.layout.inside(*position) && !self.closing;
                    if self.captured {
                        self.number = None;
                    }
                } else if *button == MouseButton::Left && state.is_pressed() && !self.captured {
                    self.commit()?;
                    self.message.clear();
                    if let Some(action) = self.controls.hit(*position) {
                        self.action(action)?;
                    } else if self.map_menu {
                        self.map_menu = false;
                    } else if !self.closing {
                        if !modifiers.shift_key()
                            && !modifiers.control_key()
                            && self.layout.inside(*position)
                            && let Some(handles) = self.handles()
                            && let Some(drag) = handles.grab(*position, self.object().unwrap())
                        {
                            self.drag = Some(drag);
                            return Ok(());
                        }
                        self.click_world(*modifiers)?;
                    }
                }
            }
            InputEvent::Scroll { delta }
                if delta.1 != 0.
                    && (self.play.is_none() || self.play_panel)
                    && !self.closing
                    && !self.captured
                    && self.drag.is_none()
                    && self.slider.is_none()
                    && !self.animation.scrubbing
                    && !self.map_menu =>
            {
                if let Some(Action::Tune(key) | Action::Slide(key)) = self.controls.hit(self.cursor)
                {
                    self.commit()?;
                    let r = self.settings.range(key);
                    let v =
                        ((self.settings[key] + delta.1.signum() * r.step) * 100.).round() / 100.;
                    self.tune(key, v.clamp(r.min, r.max))?;
                } else if self.play.is_some() {
                    return Ok(());
                } else if self.cursor.0 < self.area()[0] {
                    let n = (delta.1 * 3.).round() as isize;
                    self.scroll = self
                        .scroll
                        .saturating_add_signed(-n)
                        .min(self.controls.max_scroll(self));
                } else if let Some(Action::Field(i)) = self.controls.hit(self.cursor)
                    && self.selected.is_some()
                {
                    self.commit()?;
                    let step = if i >= 6 { 1. } else { 0.1 };
                    self.set_number(i, self.value(i) + step * delta.1.signum())?;
                } else if self.layout.inside(self.cursor) {
                    let (_, dir) = self.camera.basis();
                    for (p, d) in self.camera.position.iter_mut().zip(dir) {
                        *p += d * delta.1 * 0.8;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub fn update(&mut self, input: &Input, dt: f32, mouse: (f32, f32)) -> bool {
        use KeyCode::*;
        for event in input.events() {
            if let Err(e) = self.event(event) {
                self.message = e;
            }
        }
        if self.closing || !input.is_focused() {
            return false;
        }
        if let Some(viewer) = &mut self.viewer {
            return viewer.tick(dt);
        }
        self.animation.clock += dt;
        let preview = self.tick_preview(dt);
        if !self.captured && !self.play_panel {
            return preview;
        }
        if self.play_panel && self.number.is_some() {
            if let Some(play) = self.play.as_mut() {
                play.step(dt, PlayerInput::default());
            }
            return true;
        }
        let held = |key| (input.is_key_down(key) || input.is_key_pressed(key)) as i8;
        let axis = |a, b| f32::from(held(a) - held(b));
        let sensitivity = if self.play.is_some() {
            crate::LOOK_SENSITIVITY * self.settings[Setting::Sensitivity] / 100.
        } else {
            crate::LOOK_SENSITIVITY
        };
        let look = if self.captured {
            [
                mouse.0 * sensitivity + axis(ArrowRight, ArrowLeft) * dt * 1.8,
                -mouse.1 * sensitivity + axis(ArrowUp, ArrowDown) * dt * 1.8,
            ]
        } else {
            [0.; 2]
        };
        let (x, z) = (axis(KeyD, KeyA), axis(KeyW, KeyS));
        if let Some(play) = &mut self.play {
            play.step(
                dt,
                PlayerInput {
                    movement: [x, z],
                    look,
                    sprint: input.shift(),
                    crouch: input.ctrl()
                        || input.is_key_down(ControlLeft)
                        || input.is_key_down(ControlRight),
                    lean: axis(KeyE, KeyQ),
                    jump: input.is_key_pressed(Space),
                },
            );
            if x != 0. || z != 0. {
                self.message.clear();
            }
        } else {
            self.camera
                .step(dt, [x, axis(KeyE, KeyQ), z], input.shift(), look);
        }
        true
    }
}
