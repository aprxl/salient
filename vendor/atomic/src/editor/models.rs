use super::*;
use std::path::Path;

#[derive(Default)]
pub struct AnimationPreview {
    pub clock: f32,
    pub time: f32,
    pub paused: bool,
    pub scrubbing: bool,
}
impl AnimationPreview {
    pub fn restart(&mut self) {
        self.time = 0.;
        self.paused = false;
        self.scrubbing = false;
    }
}

impl Editor {
    pub fn preview_body(&self) -> ([f32; 3], f32) {
        let camera = self.doc.scene().camera;
        let (s, c) = camera.yaw.sin_cos();
        let [x, y, z] = camera.position;
        let above = [x + 5.5 * s, y, z - 5.5 * c];
        let p = self
            .doc
            .scene()
            .cast(above, [0., -1., 0.])
            .map_or([above[0], 0., above[2]], |h| h.point);
        (p, camera.yaw + std::f32::consts::PI)
    }

    pub(super) fn focus_body(&mut self) {
        let ([x, y, z], yaw) = self.preview_body();
        self.camera = Camera {
            position: [x + yaw.sin() * 2.2, y + 1.24, z - yaw.cos() * 2.2],
            yaw: yaw - std::f32::consts::PI,
            pitch: -0.15,
            roll: 0.,
        };
    }
    fn ahead(&self) -> [f32; 3] {
        let forward = self.camera.basis().1;
        std::array::from_fn(|i| self.camera.position[i] + forward[i] * 3.)
    }
    pub fn import_glb(&mut self, path: &Path) -> Result<(), String> {
        if let Some(viewer) = &mut self.viewer {
            self.message.clear();
            return viewer.open(path, &self.layout);
        }
        if self.closing || self.play.is_some() {
            return Err("Stop play before importing".into());
        }
        self.commit()?;
        self.cancel_drag();
        let mut suffix = self.scene().objects.len() + 1;
        while self.scene().index(&format!("model.{suffix}")).is_ok() {
            suffix += 1;
        }
        let index =
            self.doc
                .import_glb(path, format!("model.{suffix}"), self.ahead(), false, None)?;
        self.select(Some(index));
        self.player_tab = false;
        self.action(Action::Focus)?;
        self.message = "GLB imported. Save the scene to keep this instance.".into();
        Ok(())
    }

    pub(super) fn switch_role(&mut self) -> Result<(), String> {
        let i = self.selected.ok_or("Select a model")?;
        let link = self.scene().objects[i]
            .model
            .as_ref()
            .ok_or("Select a model")?;
        let size = link.asset.as_ref().ok_or("Missing asset")?.size.to_array();
        let first_person = !link.first_person;
        let ahead = self.ahead();
        self.doc.edit(i, |o| {
            o.model.as_mut().unwrap().first_person = first_person;
            o.position = if first_person { [0.; 3] } else { ahead };
            o.size = if first_person { [1.; 3] } else { size };
            o.rotation = [0.; 3];
            o.solid = false;
        })?;
        self.animation.restart();
        Ok(())
    }

    pub(super) fn change_clip(&mut self, step: i32) -> Result<(), String> {
        let i = self.selected.ok_or("Select a model")?;
        let m = self.scene().objects[i]
            .model
            .as_ref()
            .ok_or("Select a model")?;
        let count = m.asset.as_ref().ok_or("Missing asset")?.clips.len();
        if count == 0 {
            return Ok(());
        }
        self.doc.edit(i, |o| {
            let link = o.model.as_mut().unwrap();
            link.clip = (link.clip as i32 + step).rem_euclid(count as i32) as usize;
        })?;
        self.animation.restart();
        Ok(())
    }

    fn duration(&self) -> f32 {
        let Some(m) = self.object().and_then(|o| o.model.as_ref()) else {
            return 0.;
        };
        m.asset
            .as_ref()
            .and_then(|model| model.clips.get(m.clip))
            .map_or(0., |c| c.duration)
    }
    pub fn previewing_clip(&self) -> bool {
        self.play.is_none() && !self.animation.paused && self.duration() > 0.
    }
    pub(super) fn scrub(&mut self) {
        let start = self.layout.size[0] - 173.;
        self.animation.time = self.duration() * ((self.cursor.0 - start) / 150.).clamp(0., 1.);
        self.animation.paused = true;
    }
    pub(super) fn tick_preview(&mut self, dt: f32) -> bool {
        if self.play.is_some() {
            return false;
        }
        if self.previewing_clip() {
            self.animation.time = (self.animation.time + dt).rem_euclid(self.duration());
            return true;
        }
        self.scene().objects.iter().enumerate().any(|(i, o)| {
            Some(i) != self.selected
                && !o.first_person()
                && o.model
                    .as_ref()
                    .and_then(|m| m.asset.as_ref())
                    .is_some_and(|a| !a.clips.is_empty())
        })
    }
}
