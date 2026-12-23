//! The game camera over the map: pans across it, zooms towards the pointer and
//! eases from nearly top-down when far to a lower view when close.
//!
//! Screen positions are `uv`, `[0, 0]` at the top left and `[1, 1]` at the
//! bottom right, so nothing here depends on the display scale.

use crate::render::Heightfield;

/// Vertical field of view.
pub const FOV_Y: f32 = 35_f32.to_radians();
/// Downward pitch when fully zoomed in and out.
const PITCH_NEAR: f32 = 50_f32.to_radians();
const PITCH_FAR: f32 = 80_f32.to_radians();
/// Closest distance on a flat map.
const MIN_DISTANCE: f32 = 42.;
/// Room kept between the eye and the highest ground.
const CLEARANCE: f32 = 12.;
/// Distance multiplier for one wheel line.
const ZOOM_STEP: f32 = 0.86;
/// How fast the view closes on the wanted distance, per second.
const EASE: f32 = 14.;
const NEAR_PLANE: f32 = 1.;

/// The camera's frame of one moment.
#[derive(Clone, Copy, Debug)]
pub struct Eye {
    pub position: [f32; 3],
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub forward: [f32; 3],
    /// Column-major, reversed infinite depth: near is 1, far tends to 0.
    pub view_proj: [[f32; 4]; 4],
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[derive(Clone, Debug)]
pub struct GameCamera {
    /// Map size in cells, which are world units. The map is centred.
    map: [f32; 2],
    max_height: f32,
    viewport: [f32; 2],
    /// World `[x, z]` at sea level in the centre of the screen.
    focus: [f32; 2],
    distance: f32,
    target: f32,
    /// Screen point and the world point that must stay under it while zooming.
    anchor: Option<([f32; 2], [f32; 3])>,
}

impl GameCamera {
    /// A camera showing the whole map.
    pub fn new(map: [f32; 2], max_height: f32, viewport: [f32; 2]) -> Self {
        let mut camera = Self {
            map,
            max_height: max_height.max(0.),
            viewport: viewport.map(|n| n.max(1.)),
            focus: [0.; 2],
            distance: MIN_DISTANCE,
            target: MIN_DISTANCE,
            anchor: None,
        };
        camera.set_zoom(1.);
        camera
    }

    pub fn focus(&self) -> [f32; 2] {
        self.focus
    }

    pub fn distance(&self) -> f32 {
        self.distance
    }

    pub fn viewport(&self) -> [f32; 2] {
        self.viewport
    }

    pub fn set_viewport(&mut self, viewport: [f32; 2]) {
        let zoomed_out = self.zoom_level() > 0.999;
        self.viewport = viewport.map(|n| n.max(1.));
        if zoomed_out {
            self.set_zoom(1.);
        } else {
            self.distance = self
                .distance
                .clamp(self.min_distance(), self.max_distance());
            self.target = self.target.clamp(self.min_distance(), self.max_distance());
        }
        self.anchor = None;
        self.clamp_focus();
    }

    fn aspect(&self) -> f32 {
        self.viewport[0] / self.viewport[1]
    }

    pub fn min_distance(&self) -> f32 {
        MIN_DISTANCE.max((self.max_height + CLEARANCE) / PITCH_NEAR.sin())
    }

    /// The distance at which the map and its frame just fit the screen.
    pub fn max_distance(&self) -> f32 {
        let tan = (FOV_Y * 0.5).tan();
        let rim = self.map[0] * 0.022;
        let (sin, cos) = PITCH_FAR.sin_cos();
        let half = [self.map[0] * 0.5 + rim, self.map[1] * 0.5 + rim];
        // For each corner, the least distance that keeps it on screen. A
        // corner at depth `distance + z cos` projects to `x / depth`.
        let mut need: f32 = 0.;
        for x in [-half[0], half[0]] {
            for z in [-half[1], half[1]] {
                let along = -z * cos;
                let across = -z * sin;
                need = need
                    .max(x.abs() / (tan * self.aspect()) - along)
                    .max(across.abs() / tan - along);
            }
        }
        (need * 1.03).max(self.min_distance() * 1.5)
    }

    /// 0 fully zoomed in, 1 showing the whole map.
    pub fn zoom_level(&self) -> f32 {
        let (low, high) = (self.min_distance(), self.max_distance());
        ((self.distance / low).ln() / (high / low).ln()).clamp(0., 1.)
    }

    /// Jump to a zoom level, 0 near to 1 whole map.
    pub fn set_zoom(&mut self, level: f32) {
        if !level.is_finite() {
            return;
        }
        let (low, high) = (self.min_distance(), self.max_distance());
        self.distance = low * (high / low).powf(level.clamp(0., 1.));
        self.target = self.distance;
        self.anchor = None;
        self.clamp_focus();
    }

    /// Centre the view on a map-cell position, as far as the limits allow.
    pub fn look_at(&mut self, cell: [f32; 2]) {
        self.focus = [cell[0] - self.map[0] * 0.5, cell[1] - self.map[1] * 0.5];
        self.anchor = None;
        self.clamp_focus();
    }

    fn pitch(&self) -> f32 {
        let t = self.zoom_level();
        let ease = t * t * (3. - 2. * t);
        PITCH_NEAR + (PITCH_FAR - PITCH_NEAR) * ease
    }

    pub fn eye(&self) -> Eye {
        let (sin, cos) = self.pitch().sin_cos();
        let position = [
            self.focus[0],
            sin * self.distance,
            self.focus[1] + cos * self.distance,
        ];
        let right = [1., 0., 0.];
        let up = [0., cos, -sin];
        let forward = [0., -sin, -cos];
        let fy = 1. / (FOV_Y * 0.5).tan();
        let fx = fy / self.aspect();
        let row = |axis: [f32; 3], k: f32| {
            [
                axis[0] * k,
                axis[1] * k,
                axis[2] * k,
                -dot(axis, position) * k,
            ]
        };
        let rows = [
            row(right, fx),
            row(up, fy),
            [0., 0., 0., NEAR_PLANE],
            row(forward, 1.),
        ];
        let view_proj = std::array::from_fn(|c| std::array::from_fn(|r| rows[r][c]));
        Eye {
            position,
            right,
            up,
            forward,
            view_proj,
        }
    }

    /// Pixels covered by one world unit at unit distance.
    pub fn focal(&self) -> f32 {
        self.viewport[1] * 0.5 / (FOV_Y * 0.5).tan()
    }

    /// The world ray through a screen point, as origin and unit direction.
    pub fn ray(&self, uv: [f32; 2]) -> ([f32; 3], [f32; 3]) {
        let eye = self.eye();
        let tan = (FOV_Y * 0.5).tan();
        let x = (2. * uv[0] - 1.) * tan * self.aspect();
        let y = (1. - 2. * uv[1]) * tan;
        let dir: [f32; 3] =
            std::array::from_fn(|i| eye.forward[i] + eye.right[i] * x + eye.up[i] * y);
        let length = dot(dir, dir).sqrt();
        (eye.position, dir.map(|n| n / length))
    }

    /// Screen position in pixels of a world point, if in front of the camera.
    pub fn project(&self, point: [f32; 3]) -> Option<[f32; 2]> {
        let eye = self.eye();
        let offset = std::array::from_fn(|i| point[i] - eye.position[i]);
        let depth = dot(offset, eye.forward);
        if depth <= NEAR_PLANE {
            return None;
        }
        let k = self.focal() / depth;
        Some([
            self.viewport[0] * 0.5 + dot(offset, eye.right) * k,
            self.viewport[1] * 0.5 - dot(offset, eye.up) * k,
        ])
    }

    /// Where the ray through `uv` meets the level plane at height `y`.
    fn on_plane(&self, uv: [f32; 2], y: f32) -> Option<[f32; 3]> {
        let (origin, dir) = self.ray(uv);
        let t = (y - origin[1]) / dir[1];
        (t.is_finite() && t > 0.).then(|| std::array::from_fn(|i| origin[i] + dir[i] * t))
    }

    /// The first point of the terrain under a screen position.
    pub fn ground(&self, uv: [f32; 2], heights: &Heightfield) -> Option<[f32; 3]> {
        let (origin, dir) = self.ray(uv);
        if dir[1] >= -1e-4 {
            return None;
        }
        let at = |t: f32| -> [f32; 3] { std::array::from_fn(|i| origin[i] + dir[i] * t) };
        let above = |p: [f32; 3]| p[1] > heights.at_world(p[0], p[2]);
        let mut t = ((heights.max() + 1. - origin[1]) / dir[1]).max(0.);
        let end = -origin[1] / dir[1];
        let mut last = t;
        while t < end && above(at(t)) {
            last = t;
            t += 0.6;
        }
        t = t.min(end);
        for _ in 0..16 {
            let middle = (last + t) * 0.5;
            if above(at(middle)) {
                last = middle;
            } else {
                t = middle;
            }
        }
        Some(at(t))
    }

    /// The map cell under a screen position.
    pub fn pick(&self, uv: [f32; 2], heights: &Heightfield) -> Option<[u32; 2]> {
        let p = self.ground(uv, heights)?;
        let cell = [p[0] + self.map[0] * 0.5, p[2] + self.map[1] * 0.5];
        (cell[0] >= 0. && cell[1] >= 0. && cell[0] < self.map[0] && cell[1] < self.map[1])
            .then(|| [cell[0] as u32, cell[1] as u32])
    }

    fn clamp_focus(&mut self) {
        // Fully zoomed out the map is centred; closer in it can be panned to
        // its edges.
        let free = 1. - self.zoom_level().powi(4);
        for axis in 0..2 {
            let limit = self.map[axis] * 0.5 * free;
            self.focus[axis] = self.focus[axis].clamp(-limit, limit);
        }
    }

    /// Shift the focus so the world point `held` is under `uv`.
    fn hold(&mut self, uv: [f32; 2], held: [f32; 3]) {
        let Some(now) = self.on_plane(uv, held[1]) else {
            return;
        };
        let moved = [
            self.focus[0] + held[0] - now[0],
            self.focus[1] + held[2] - now[2],
        ];
        if moved.iter().all(|n| n.is_finite()) {
            self.focus = moved;
            self.clamp_focus();
        }
    }

    /// Pan so the ground grabbed at `from` ends up under `to`.
    pub fn drag(&mut self, from: [f32; 2], to: [f32; 2], heights: &Heightfield) {
        if from == to {
            return;
        }
        self.anchor = None;
        self.target = self.distance;
        if let Some(held) = self.ground(from, heights) {
            self.hold(to, held);
        }
    }

    /// Zoom by wheel lines towards the pointer; positive moves closer. The
    /// view eases there over the following [`update`](Self::update)s.
    pub fn zoom(&mut self, lines: f32, pointer: [f32; 2], heights: &Heightfield) {
        if !lines.is_finite() || lines == 0. {
            return;
        }
        self.target =
            (self.target * ZOOM_STEP.powf(lines)).clamp(self.min_distance(), self.max_distance());
        self.anchor = self.ground(pointer, heights).map(|p| (pointer, p));
    }

    /// Advance easing. Returns true while the view is still moving.
    pub fn update(&mut self, dt: f32) -> bool {
        if (self.distance / self.target - 1.).abs() < 0.0005 {
            self.distance = self.target;
            self.anchor = None;
            return false;
        }
        let k = 1. - (-dt.max(0.) * EASE).exp();
        self.distance *= (self.target / self.distance).powf(k);
        if let Some((uv, held)) = self.anchor {
            self.hold(uv, held);
        }
        self.clamp_focus();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: [f32; 2] = [1360., 800.];
    const MAP: [f32; 2] = [1280., 800.];

    fn pixel(uv: [f32; 2]) -> [f32; 2] {
        [uv[0] * VIEW[0], uv[1] * VIEW[1]]
    }

    fn camera(zoom: f32) -> GameCamera {
        let mut camera = GameCamera::new(MAP, 30., VIEW);
        camera.set_zoom(zoom);
        camera
    }

    fn flat() -> Heightfield {
        Heightfield::flat(1280, 800)
    }

    fn assert_under(camera: &GameCamera, point: [f32; 3], uv: [f32; 2]) {
        let seen = camera.project(point).unwrap();
        for (seen, expected) in seen.into_iter().zip(pixel(uv)) {
            assert!((seen - expected).abs() < 0.1, "{seen} != {expected}");
        }
    }

    #[test]
    fn dragged_ground_stays_under_the_cursor() {
        let mut camera = camera(0.4);
        let (from, to) = ([0.3, 0.35], [0.55, 0.6]);
        let held = camera.ground(from, &flat()).unwrap();
        camera.drag(from, to, &flat());
        assert_under(&camera, held, to);
    }

    #[test]
    fn zooming_keeps_the_ground_under_the_pointer_and_is_smooth() {
        let mut camera = camera(0.6);
        let pointer = [0.7, 0.3];
        let held = camera.ground(pointer, &flat()).unwrap();
        let start = camera.distance();
        camera.zoom(3., pointer, &flat());
        assert_eq!(camera.distance(), start, "no jump on the wheel event");
        let mut frames = 0;
        while camera.update(1. / 60.) {
            assert_under(&camera, held, pointer);
            frames += 1;
        }
        assert!(frames > 5 && camera.distance() < start * 0.7);
    }

    #[test]
    fn whole_map_fits_when_fully_zoomed_out() {
        for view in [VIEW, [800., 1000.], [2560., 1080.]] {
            let camera = GameCamera::new(MAP, 30., view);
            let [w, h] = MAP.map(|n| n * 0.5);
            for [x, z] in [[-w, -h], [w, -h], [-w, h], [w, h]] {
                let [px, py] = camera.project([x, 0., z]).unwrap();
                assert!((0. ..=view[0]).contains(&px), "corner x {px}");
                assert!((0. ..=view[1]).contains(&py), "corner y {py}");
            }
        }
    }

    #[test]
    fn tilt_eases_from_top_down_to_low_and_stays_above_terrain() {
        let mut camera = camera(1.);
        assert!((camera.pitch() - PITCH_FAR).abs() < 1e-4);
        camera.zoom(1000., [0.5; 2], &flat());
        while camera.update(0.1) {}
        assert!((camera.pitch() - PITCH_NEAR).abs() < 1e-3);
        assert!(camera.eye().position[1] >= 30. + CLEARANCE - 0.01);
        let before = camera.distance();
        camera.zoom(f32::NAN, [0.5; 2], &flat());
        camera.update(0.1);
        assert_eq!(camera.distance(), before);
    }

    #[test]
    fn focus_stops_at_the_map_edges() {
        let mut camera = camera(0.);
        for _ in 0..1000 {
            camera.drag([0., 0.3], [1., 1.], &flat());
        }
        assert_eq!(camera.focus(), [-640., -400.]);
    }

    #[test]
    fn picking_and_projection_agree_on_rough_ground() {
        let map = salient_sim::map::Map::generate(&salient_sim::map::MapConfig {
            width: 320,
            height: 200,
            seed: 7,
            setting: salient_sim::map::Setting::Taiga,
            nations: 4,
        });
        let heights = crate::render::bake(&map).heights;
        let mut camera = GameCamera::new([320., 200.], heights.max(), VIEW);
        camera.set_zoom(0.2);
        for uv in [[0.5, 0.5], [0.3, 0.6], [0.7, 0.4]] {
            let point = camera.ground(uv, &heights).unwrap();
            assert_under(&camera, point, uv);
            let [x, y] = camera.pick(uv, &heights).unwrap();
            assert!((x as f32 + 0.5 - 160. - point[0]).abs() <= 0.5);
            assert!((y as f32 + 0.5 - 100. - point[2]).abs() <= 0.5);
        }
    }
}
