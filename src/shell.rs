//! The game as a whole, without a window: screens, the match, the map and what
//! input does to them. The window and the headless captures both drive this.

use crate::game::ground;
use crate::render::Patch;
use crate::{
    camera::GameCamera,
    game::{PLAYER, Session, adapter, adapter::Selection, replay::Playback},
    render::{MarkerKind, Options, Overlay, Relations, TerritoryView, WorldRenderer},
    sound::{self, Director, Moment, Touch},
    ui::{
        self, Action, Aim, Confirm, Replaying, SIZES, Screen, State, View,
        canvas::{Cache, Canvas, Hit, Op, PANES, Rect},
        hand::{self, Hand, Pointer, Sight, Target},
        input::{Gesture, Router, Surface},
        notes::{self, Facts, Note},
    },
};
use atomos::renderer::Pixels;
use salient_sim::{
    BuildingKind, Command, Phase, StrikeKind,
    balance::TICKS_PER_SECOND,
    check,
    map::{Map, MapConfig},
};
use std::{
    sync::mpsc::{Receiver, TryRecvError},
    time::{SystemTime, UNIX_EPOCH},
};
use winit::keyboard::KeyCode;

/// Seconds between printings of the minimap.
const CHART_EVERY: f32 = 0.5;
/// Replay frames that may pass in one screen frame and still count as play.
const REPLAY_STRIDE: usize = 12;
/// Seconds a replay of a whole match takes at normal pace.
const REPLAY_SECONDS: f32 = 40.;
/// Seconds between looks over the ground for the ambience, which glides.
const LISTEN_EVERY: f32 = 0.1;

/// The map as drawn: the renderer and the camera over it.
struct Table {
    world: WorldRenderer,
    camera: GameCamera,
}

pub struct Shell {
    pub state: State,
    pub session: Option<Session>,
    table: Option<Table>,
    loading: Option<Receiver<Map>>,
    /// The map the start screen's settings stand for, and its sketch.
    sketch: Option<(MapConfig, Map, Pixels)>,
    surveying: Option<Receiver<(MapConfig, Map)>>,
    router: Router,
    pub cache: Cache,
    hits: Vec<Hit>,
    blockers: Vec<Rect>,
    /// Physical pixels.
    size: [u32; 2],
    /// The display's own scale.
    dpi: f32,
    options: Options,
    pointer: Option<[f32; 2]>,
    chart: Option<(f32, Pixels)>,
    /// The next digit typed replaces the map number.
    seed_fresh: bool,
    /// The clock speed to return to when the menu closes.
    speed_before_menu: u32,
    pub quit: bool,
    /// The table still shows a replayed moment.
    relay: bool,
    /// A shore cell on each of the map's islands.
    islands: Vec<u32>,
    island: bool,
    island_checked: f32,
    /// The painted ground for the building in hand, and what it was made for.
    placement: Option<((BuildingKind, u64, usize), Vec<Patch>)>,
    /// Changes whenever the world's texture is replaced.
    pub background: u64,
    /// What should be heard; the window passes it to the sound card.
    pub sound: Director,
    /// The ground last looked over, and when.
    scene: Option<(f32, sound::mix::Scene)>,
}

fn same(a: &MapConfig, b: &MapConfig) -> bool {
    (a.width, a.height, a.seed, a.setting, a.nations)
        == (b.width, b.height, b.seed, b.setting, b.nations)
}

fn sketched(config: MapConfig, map: Map) -> (MapConfig, Map, Pixels) {
    let nobody = vec![0; map.terrain.len()];
    let sketch = ui::minimap::render(&map, &nobody, |_| 0);
    (config, map, sketch)
}

fn lots() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        >> 44
}

impl Shell {
    pub fn new(size: [u32; 2], dpi: f32, options: Options) -> Self {
        let mut state = State::default();
        state.setup.seed = lots().to_string();
        Self {
            state,
            session: None,
            table: None,
            loading: None,
            sketch: None,
            surveying: None,
            router: Router::default(),
            cache: Cache::default(),
            hits: Vec::new(),
            blockers: Vec::new(),
            size: size.map(|n| n.max(1)),
            dpi,
            options,
            pointer: None,
            chart: None,
            seed_fresh: false,
            speed_before_menu: 1,
            quit: false,
            relay: false,
            islands: Vec::new(),
            island: false,
            island_checked: 0.,
            placement: None,
            background: 0,
            sound: Director::default(),
            scene: None,
        }
    }

    /// Physical pixels per interface unit.
    pub fn scale(&self) -> f32 {
        let logical = self.size.map(|n| n as f32 / self.dpi);
        self.dpi * ui::zoom_for(logical)
    }

    /// Physical pixels per unit of the interface as laid out, which the
    /// player may make smaller or larger than the automatic size.
    pub(crate) fn ui_scale(&self) -> f32 {
        self.scale() * self.interface_factor()
    }

    fn interface_factor(&self) -> f32 {
        let logical = self.size.map(|n| n as f32 / self.dpi);
        self.state.interface.factor(logical)
    }

    /// The screen in interface units.
    pub fn ui_size(&self) -> [f32; 2] {
        let s = self.ui_scale();
        self.size.map(|n| n as f32 / s)
    }

    pub fn resize(&mut self, device: &wgpu::Device, size: [u32; 2], dpi: f32) {
        self.size = size.map(|n| n.max(1));
        self.dpi = dpi;
        self.router.cancel();
        if let Some(table) = &mut self.table {
            if table.world.resize(device, self.size) {
                self.background += 1;
            }
            table.camera.set_viewport(self.size.map(|n| n as f32));
        }
    }

    pub fn world_view(&self) -> Option<&wgpu::TextureView> {
        self.table.as_ref().map(|t| t.world.view())
    }

    pub fn camera_mut(&mut self) -> Option<&mut GameCamera> {
        self.table.as_mut().map(|t| &mut t.camera)
    }

    /// Screen position of a map position, in interface units.
    pub fn screen_of(&self, cell: [f32; 2]) -> Option<[f32; 2]> {
        let table = self.table.as_ref()?;
        let map = self.session.as_ref()?.world.map();
        let x = cell[0] - map.width as f32 * 0.5;
        let z = cell[1] - map.height as f32 * 0.5;
        let y = table.world.heights().at_world(x, z);
        let [px, py] = table.camera.project([x, y, z])?;
        let s = self.ui_scale();
        Some([px / s, py / s])
    }

    /// Where a tank or warship's model stands, in map cells.
    pub fn unit_spot(&self, id: u32) -> Option<[f32; 2]> {
        let drawn = self
            .table
            .as_ref()
            .and_then(|t| t.world.unit_spots().iter().find(|s| s.0 == id));
        drawn
            .map(|s| s.1)
            .or_else(|| Some(self.session.as_ref()?.world.unit(id)?.position))
    }

    /// Put a finished session on the table.
    pub fn lay_out(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, mut session: Session) {
        let mut world =
            WorldRenderer::new(device, queue, session.world.map(), self.size, self.options);
        world.set_player(PLAYER);
        world.update_territory(queue, session.territory(), self.state.time);
        session.seen();
        let camera = world.camera();
        self.islands = notes::islands(session.world.map());
        self.session = Some(session);
        self.table = Some(Table { world, camera });
        self.background += 1;
        self.chart = None;
        self.state.selection = Selection::None;
        self.state.hand = Hand::default();
        self.state.aim = None;
        self.state.confirm = None;
        self.state.replay = None;
        self.state.menu = false;
        self.state.watching = false;
        self.state.toast = None;
        self.state.notes.current = None;
        self.sound.reset();
        self.scene = None;
        self.warm_up();
        self.state.screen = Screen::Ground;
    }

    /// Draw the match's furniture once while the map is still loading, so
    /// that its textures are not made in the first frame of play.
    fn warm_up(&mut self) {
        self.print_chart();
        for screen in [Screen::Match, Screen::Ground] {
            self.state.screen = screen;
            self.interface();
        }
    }

    /// Lay the map afresh at the next update, as after staging a scene.
    pub(crate) fn lay_afresh(&mut self) {
        self.relay = true;
    }

    fn config(&self) -> MapConfig {
        let setup = &self.state.setup;
        MapConfig {
            width: SIZES[setup.size].1[0],
            height: SIZES[setup.size].1[1],
            seed: setup.seed_number(),
            setting: setup.setting,
            nations: setup.nations,
        }
    }

    /// Keep the start screen's sketch in step with its settings.
    fn survey(&mut self) {
        if let Some(receive) = &self.surveying {
            match receive.try_recv() {
                Ok((config, map)) => self.sketch = Some(sketched(config, map)),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {}
            }
            self.surveying = None;
        }
        let config = self.config();
        if self.sketch.as_ref().is_some_and(|s| same(&s.0, &config)) {
            return;
        }
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let map = Map::generate(&config);
            let _ = send.send((config, map));
        });
        self.surveying = Some(receive);
    }

    /// Survey at once, for captures.
    pub fn survey_now(&mut self) {
        let config = self.config();
        let map = Map::generate(&config);
        self.sketch = Some(sketched(config, map));
    }

    fn draw_map(&mut self) {
        let config = self.config();
        let (send, receive) = std::sync::mpsc::channel();
        match self.sketch.take() {
            // Already surveyed for the sketch: no need to draw it twice.
            Some((made, map, _)) if same(&made, &config) => {
                let _ = send.send(map);
            }
            _ => {
                std::thread::spawn(move || {
                    // A closed channel only means the player went back.
                    let _ = send.send(Map::generate(&config));
                });
            }
        }
        self.loading = Some(receive);
        self.table = None;
        self.session = None;
        self.background += 1;
        self.state.screen = Screen::Loading;
    }

    /// Advance everything by `dt` seconds.
    pub fn update(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, dt: f32) {
        self.state.time += dt;
        if let Some(receive) = &self.loading {
            match receive.try_recv() {
                Ok(map) => {
                    self.loading = None;
                    let session = Session::from_map(map, self.state.setup.difficulty);
                    self.lay_out(device, queue, session);
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.loading = None;
                    self.state.screen = Screen::Start;
                }
            }
        }
        if self.state.screen == Screen::Start {
            self.survey();
        }
        let time = self.state.time;
        let (Some(session), Some(table)) = (&mut self.session, &mut self.table) else {
            self.listen(dt);
            return;
        };
        table.camera.update(dt);
        if matches!(self.state.screen, Screen::Match | Screen::Ground) {
            session.advance(dt);
            session.danger.stamp(time);
        }
        if self.state.screen != Screen::Replay && std::mem::take(&mut self.relay) {
            table.world.reload_territory(queue, session.territory());
            session.seen();
        }
        if self.state.screen == Screen::Replay {
            if let (Some(replay), Some(recorder)) = (&mut self.state.replay, &session.recorder) {
                let frames = recorder.frames() as f32;
                if replay.playing {
                    let pace = (frames / REPLAY_SECONDS).max(1.);
                    replay.at += dt * pace * if replay.fast { 4. } else { 1. };
                    if replay.at >= frames {
                        replay.at = frames;
                        replay.playing = false;
                    }
                }
                let from = replay.playback.at;
                replay.playback.seek(recorder, replay.at as usize);
                // Scrubbing, rewinding and the first frame are jumps, not
                // fighting, and must not glow like it.
                let jumped = replay.redraw
                    || replay.playback.at < from
                    || replay.playback.at > from + REPLAY_STRIDE;
                if jumped {
                    replay.redraw = false;
                    let view = TerritoryView {
                        owner: &replay.playback.owner,
                        waste: &replay.playback.waste,
                        changed: &[],
                        contested: &[],
                    };
                    table.world.reload_territory(queue, view);
                    replay.playback.changed.clear();
                } else if !replay.playback.changed.is_empty() {
                    let view = TerritoryView {
                        owner: &replay.playback.owner,
                        waste: &replay.playback.waste,
                        changed: &replay.playback.changed,
                        contested: &[],
                    };
                    table.world.update_territory(queue, view, time);
                    replay.playback.changed.clear();
                }
            }
        } else if !session.territory().changed.is_empty() {
            session.find_contested();
            table
                .world
                .update_territory(queue, session.territory(), time);
            session.seen();
        }
        if session.relations_stale && self.state.screen != Screen::Replay {
            table
                .world
                .set_relations(&adapter::relations(&session.world));
            session.relations_stale = false;
        }
        self.tidy_selection();
        self.advise();
        self.print_chart();
        self.listen(dt);
    }

    /// Tell the sound how things stand and what has happened.
    fn listen(&mut self, dt: f32) {
        let volumes = self.state.volumes;
        let screen = self.state.screen;
        let events = self
            .session
            .as_mut()
            .map_or_else(Vec::new, Session::take_heard);
        let (Some(session), Some(table), Screen::Match | Screen::Ground) =
            (&self.session, &self.table, screen)
        else {
            return self.sound.update(Moment::still(dt, volumes));
        };
        let world = &session.world;
        let time = self.state.time;
        if self.scene.is_none_or(|(at, _)| time - at >= LISTEN_EVERY) {
            self.scene = Some((time, sound::view::observe(&table.camera, world)));
        }
        let speed = match screen {
            _ if self.state.menu => 0,
            Screen::Ground => 1,
            _ => session.clock.speed,
        };
        let invaders = session.invaders();
        self.sound.update(Moment {
            dt,
            speed,
            scene: self.scene.map(|s| s.1),
            listener: sound::view::listener(&table.camera, world.map()),
            events: &events,
            invaders: &invaders,
            places: Some(world),
            mirv_in_flight: world.strikes().iter().any(|s| s.kind == StrikeKind::Mirv),
            volumes,
        });
    }

    /// Drop selections and aims whose object is gone.
    fn tidy_selection(&mut self) {
        let Some(session) = &self.session else { return };
        let world = &session.world;
        let gone = match self.state.selection {
            Selection::Building(id) => world.building(id).is_none(),
            Selection::Boat(id) => world.boat(id).is_none(),
            Selection::Unit(id) => world.unit(id).is_none(),
            _ => false,
        };
        if gone {
            self.state.selection = Selection::None;
        }
        if let Some(Aim::March(id)) = self.state.aim
            && world.unit(id).is_none()
        {
            self.state.aim = None;
        }
        self.state.hand.muster(world);
        self.state.hand.tidy(world, self.state.selection);
    }

    fn advise(&mut self) {
        let Some(session) = &self.session else { return };
        if self.state.screen != Screen::Match || self.state.menu {
            return;
        }
        let world = &session.world;
        // Sailing routes are searched for, so this is looked into seldom.
        if self.state.time - self.island_checked >= 2. {
            self.island_checked = self.state.time;
            self.island = !self.state.notes.read(Note::Island)
                && notes::island_in_reach(session, &self.islands);
        }
        let gold = world.nation(PLAYER).map_or(0., |n| n.gold);
        self.state.notes.consider(Facts {
            seconds: world.tick() as f32 / TICKS_PER_SECOND as f32,
            affordable: gold >= world.build_cost(PLAYER, BuildingKind::Factory),
            has_work: world.buildings().iter().any(|b| b.owner == PLAYER),
            frontier: world
                .nations()
                .iter()
                .any(|n| n.alive && n.id != PLAYER && world.border_length(PLAYER, n.id) > 0),
            invaded: !session.invaders().is_empty(),
            island: self.island,
        });
    }

    fn print_chart(&mut self) {
        let Some(session) = &self.session else { return };
        let due = self
            .chart
            .as_ref()
            .is_none_or(|(at, _)| self.state.time - at >= CHART_EVERY);
        if !due {
            return;
        }
        let map = session.world.map();
        let pixels = match &self.state.replay {
            Some(r) if self.state.screen == Screen::Replay => {
                ui::minimap::render(map, &r.playback.owner, |i| r.playback.waste[i])
            }
            _ => ui::minimap::render(map, session.world.owner(), |i| {
                session.world.waste()[i] as u8
            }),
        };
        self.chart = Some((self.state.time, pixels));
    }

    /// Lay out the interface for this frame.
    pub fn interface(&mut self) -> [Vec<Op>; PANES] {
        let size = self.ui_size();
        let scale = self.ui_scale();
        let factor = self.interface_factor();
        if let Some(session) = &self.session {
            self.state.hand.muster(&session.world);
        }
        let view = View {
            state: &self.state,
            session: self.session.as_ref(),
            map: self.table.as_ref().map(|t| (&t.camera, t.world.heights())),
            chart: self.chart.as_ref().map(|c| &c.1),
            spots: self.table.as_ref().map_or(&[], |t| t.world.unit_spots()),
            sketch: self
                .sketch
                .as_ref()
                .filter(|s| same(&s.0, &self.config()))
                .map(|s| &s.2),
        };
        let mut canvas = Canvas::new(size, scale, self.pointer, &mut self.cache);
        ui::build(&view, &mut canvas);
        self.hits = std::mem::take(&mut canvas.hits);
        self.blockers = std::mem::take(&mut canvas.blockers);
        let mut panes = std::mem::take(&mut canvas.panes);
        // The window draws at the automatic size; the player's choice is here.
        if factor != 1. {
            panes.iter_mut().flatten().for_each(|op| op.enlarge(factor));
        }
        panes
    }

    /// What the Flak Towers watch between them, to be shown while one of ours
    /// is in hand, with its own circle at the pointer, or any tower is picked
    /// out.
    fn flak_cover(&mut self) -> Option<Vec<Patch>> {
        let session = self.session.as_ref()?;
        let world = &session.world;
        let (owner, extra) = match (self.state.aim, self.state.selection) {
            (Some(Aim::Build(BuildingKind::FlakTower)), _) => {
                let cell = self.pointer.and_then(|p| {
                    let table = self.table.as_ref()?;
                    let [x, y] = table.camera.pick(self.uv(p), table.world.heights())?;
                    let cell = y * world.map().width + x;
                    // Short of gold the circle is still worth seeing.
                    ui::site(world, BuildingKind::FlakTower, cell)
                        .ok()
                        .or_else(|| {
                            let kind = BuildingKind::FlakTower;
                            world.check_site(PLAYER, kind, cell).ok().map(|()| cell)
                        })
                });
                (PLAYER, cell)
            }
            (None, Selection::Building(id)) => {
                let b = world.building(id)?;
                if b.kind != BuildingKind::FlakTower {
                    return None;
                }
                (b.owner, Some(b.cell))
            }
            _ => return None,
        };
        let mut circles: Vec<([f32; 2], f32)> = world
            .flak_area(owner)
            .iter()
            .map(|a| (a.center, a.radius))
            .collect();
        circles.extend(extra.map(|cell| {
            let at = adapter::cell_position(world, cell);
            (at, salient_sim::balance::FLAK_RADIUS as f32)
        }));
        Some(ground::cover(&circles))
    }

    /// While a strike is being aimed, all that stands in the nation under the
    /// pointer comes forward.
    fn judge_strike(&mut self, overlay: &mut Overlay) {
        let (Some(Aim::Strike(_)), Some(session), Some(table), Some(p)) =
            (self.state.aim, &self.session, &self.table, self.pointer)
        else {
            return;
        };
        let Some([x, y]) = table.camera.pick(self.uv(p), table.world.heights()) else {
            return;
        };
        let cell = y * session.world.map().width + x;
        let aimed = session.territory().owner[cell as usize];
        for marker in &mut overlay.markers {
            if aimed != 0 && marker.nation == aimed {
                marker.quiet = false;
            }
        }
    }

    /// While a building is in hand everything of another kind stands back,
    /// and the ground says where it would count.
    fn judge_site(&mut self, overlay: &mut Overlay) {
        if let Some(cover) = self.flak_cover() {
            overlay.patches = cover;
        }
        let (Some(Aim::Build(kind)), Some(session)) = (self.state.aim, &self.session) else {
            self.placement = None;
            return;
        };
        if ui::cluster_words(kind).is_none() {
            return;
        }
        let world = &session.world;
        let key = (kind, world.tick() / 5, world.buildings().len());
        if self.placement.as_ref().is_none_or(|p| p.0 != key) {
            self.placement = Some((key, ground::placement(world, kind)));
        }
        if let Some((_, patches)) = &self.placement {
            overlay.patches.clone_from(patches);
        }
        for marker in &mut overlay.markers {
            marker.faded = marker.kind != adapter::marker_kind(kind);
        }
    }

    fn overlay(&self) -> Overlay {
        match (&self.session, self.state.screen) {
            (Some(session), Screen::Match | Screen::Ground | Screen::Report) => {
                let mut overlay = adapter::overlay(session, self.state.selection, self.state.time);
                let picked = self.picked();
                for marker in &mut overlay.markers {
                    marker.selected |=
                        matches!(marker.kind, MarkerKind::Tank | MarkerKind::Warship)
                            && picked.contains(&marker.unit);
                }
                overlay.patches = self.cluster_ground(session);
                overlay
            }
            _ => Overlay::default(),
        }
    }

    /// Painted ground under the clusters being looked at, and no others.
    fn cluster_ground(&self, session: &Session) -> Vec<Patch> {
        let world = &session.world;
        let at = |cell| adapter::cell_position(world, cell);
        let picked = match self.state.selection {
            Selection::Building(id) => world.building(id).map(|b| (b.kind, at(b.cell))),
            _ => None,
        };
        let pointed = self
            .pointer
            .filter(|&p| self.open_map(p))
            .and_then(|p| self.sight()?.cell(p))
            .map(at);
        ground::clusters(world, |g| g.looked_at(picked, pointed))
    }

    /// Record the map's frame, if there is a map.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        let mut overlay = self.overlay();
        self.judge_site(&mut overlay);
        self.judge_strike(&mut overlay);
        let scale = self.scale();
        let time = self.state.time;
        if let Some(table) = &mut self.table {
            table.world.render(
                device,
                queue,
                encoder,
                &table.camera,
                &overlay,
                time,
                scale,
                None,
            );
        }
    }

    /// Whether everything in view has been built, for captures.
    pub fn settled(&self) -> bool {
        self.table
            .as_ref()
            .is_none_or(|t| t.world.settled(&t.camera))
    }

    fn surface_takes_map(&self) -> bool {
        matches!(
            self.state.screen,
            Screen::Ground | Screen::Match | Screen::Replay
        )
    }

    // ---- Input, all in interface units. ----

    pub fn pointer_moved(&mut self, at: [f32; 2]) {
        // From the window's units to the interface's.
        let factor = self.interface_factor();
        let at = at.map(|v| v / factor);
        self.pointer = Some(at);
        if let Some(gesture) = self.router.motion(at) {
            self.gesture(gesture, false);
        }
    }

    pub fn pointer_left(&mut self) {
        self.pointer = None;
    }

    pub fn press(&mut self) {
        let Some(at) = self.pointer else { return };
        self.state.setup.typing_seed = false;
        // A unit of ours under a name plate is still ours to take hold of.
        let unit = self.grabbable(at);
        let bare: Vec<Hit>;
        let hits = if unit.is_some() {
            bare = self
                .hits
                .iter()
                .filter(|h| !hand::is_plate(h))
                .cloned()
                .collect();
            &bare
        } else {
            &self.hits
        };
        let surface = Surface {
            hits,
            blockers: &self.blockers,
            map: self.surface_takes_map(),
        };
        if let Some(gesture) = self.router.press(at, &surface) {
            self.gesture(gesture, false);
        }
        if let Some(unit) = unit {
            self.router.grab(unit);
        }
    }

    pub fn release(&mut self, shift: bool) {
        let Some(at) = self.pointer else {
            self.router.cancel();
            return;
        };
        let surface = Surface {
            hits: &self.hits,
            blockers: &self.blockers,
            map: self.surface_takes_map(),
        };
        if let Some(gesture) = self.router.release(at, &surface) {
            self.gesture(gesture, shift);
        }
    }

    pub fn focus_lost(&mut self) {
        self.put_down();
    }

    /// Let go of any press, and of a unit being dragged.
    fn put_down(&mut self) {
        self.router.cancel();
        self.state.hand.drag = None;
    }

    /// Whether the map, not a panel, lies at `at`.
    fn open_map(&self, at: [f32; 2]) -> bool {
        self.surface_takes_map() && hand::open_map(&self.hits, &self.blockers, at)
    }

    fn sight(&self) -> Option<Sight<'_>> {
        let table = self.table.as_ref()?;
        Some(Sight {
            session: self.session.as_ref()?,
            camera: &table.camera,
            heights: table.world.heights(),
            spots: table.world.unit_spots(),
            scale: self.ui_scale(),
            size: self.ui_size(),
        })
    }

    /// The units in hand.
    fn picked(&self) -> Vec<u32> {
        self.session.as_ref().map_or_else(Vec::new, |s| {
            self.state.hand.picked(&s.world, self.state.selection)
        })
    }

    /// Our unit that a press at `at` would take hold of: one in hand if any
    /// is there.
    fn grabbable(&self, at: [f32; 2]) -> Option<u32> {
        if self.state.screen != Screen::Match
            || self.state.menu
            || self.state.confirm.is_some()
            || self.state.aim.is_some()
            || !self.open_map(at)
        {
            return None;
        }
        let under = self.sight()?.own_units(at);
        let picked = self.picked();
        under
            .iter()
            .find(|u| picked.contains(&u.1))
            .or_else(|| under.first())
            .map(|u| u.1)
    }

    /// Send what is in hand to whatever lies at `at`.
    fn send_to(&mut self, at: [f32; 2]) {
        let picked = self.picked();
        let Some(&leader) = picked.first() else {
            return;
        };
        if let Some(target) = self.sight().and_then(|s| s.target(at, leader)) {
            self.send(&picked, target);
        }
    }

    /// Send these units to `target`, asking once if it means war.
    fn send(&mut self, ids: &[u32], target: Target) {
        let Some(session) = &self.session else { return };
        let world = &session.world;
        let mut commands = match hand::orders(world, ids, target) {
            Ok(commands) => commands,
            Err(why) => return self.toast(why),
        };
        let asks = commands.iter().position(|command| {
            hand::war_with(world, command, target.cell).is_some()
                || world.would_betray(PLAYER, command).is_some()
        });
        self.sound.touch(Touch::Key);
        if let Some(i) = asks {
            let asked = commands.remove(i);
            self.act(Action::Order(asked));
            if self.state.confirm.is_some() {
                self.state.hand.held = commands;
                return;
            }
        }
        for command in commands {
            self.give(command);
        }
    }

    /// The right button: it sends what is in hand, puts down an aim or a
    /// drag, or with nothing of ours picked up closes the open file.
    pub fn right_click(&mut self) {
        if self.state.hand.drag.is_some() {
            return self.put_down();
        }
        if self.state.aim.is_some() {
            self.state.aim = None;
            return;
        }
        if self.state.screen != Screen::Match || self.state.menu || self.state.confirm.is_some() {
            return;
        }
        let Some(at) = self.pointer else { return };
        if self.picked().is_empty() {
            self.state.selection = Selection::None;
        } else if self.open_map(at) {
            self.send_to(at);
        }
    }

    /// What the mouse pointer should look like where it is.
    pub fn cursor(&self) -> Pointer {
        let state = &self.state;
        let carrying = state.hand.drag.is_some();
        let marching = matches!(state.aim, Some(Aim::March(_)));
        if state.screen != Screen::Match
            || state.menu
            || state.confirm.is_some()
            || (state.aim.is_some() && !marching)
        {
            return Pointer::Arrow;
        }
        let (Some(at), Some(sight)) = (self.pointer, self.sight()) else {
            return Pointer::Arrow;
        };
        if !self.open_map(at) {
            return if carrying {
                Pointer::Barred
            } else {
                Pointer::Arrow
            };
        }
        let picked = self.picked();
        if !carrying && !marching {
            let ours = !sight.own_units(at).is_empty()
                || picked.is_empty()
                    && matches!(
                        sight.piece(at, Selection::None),
                        Some(Selection::Building(_) | Selection::Boat(_))
                    );
            if ours {
                return Pointer::Select;
            }
        }
        let Some(&leader) = picked.first() else {
            return Pointer::Arrow;
        };
        match sight.target(at, leader) {
            Some(t) if hand::orders(&sight.session.world, &picked, t).is_ok() => {
                if carrying {
                    Pointer::Carry
                } else {
                    Pointer::Send
                }
            }
            _ => Pointer::Barred,
        }
    }

    /// Add one of our units to those in hand, or take it out.
    fn toggle_unit(&mut self, id: u32) {
        let mut picked = self.picked();
        match picked.iter().position(|&p| p == id) {
            Some(i) => {
                picked.remove(i);
            }
            None => picked.push(id),
        }
        self.state.selection = self.state.hand.take(&picked);
        self.state.aim = None;
        self.sound.touch(Touch::Paper);
    }

    fn toast(&mut self, message: impl Into<String>) {
        self.state.toast = Some((message.into(), self.state.time));
    }

    fn uv(&self, at: [f32; 2]) -> [f32; 2] {
        let size = self.ui_size();
        [at[0] / size[0], at[1] / size[1]]
    }

    fn gesture(&mut self, gesture: Gesture, shift: bool) {
        match gesture {
            Gesture::Click(Action::GotoUnit(id)) if shift => self.toggle_unit(id),
            Gesture::Click(action) => self.act(action),
            Gesture::Refused(why) => self.toast(why),
            Gesture::MapClick(at) => self.map_click(at, shift),
            Gesture::MapDrag { from, to } => {
                let (from, to) = (self.uv(from), self.uv(to));
                if let Some(t) = &mut self.table {
                    t.camera.drag(from, to, t.world.heights());
                }
            }
            Gesture::Slide { action, track, at } => self.slide(action, track, at),
            Gesture::Carry(id) => {
                if !self.picked().contains(&id) {
                    self.state.selection = self.state.hand.take(&[id]);
                    self.sound.touch(Touch::Paper);
                }
                self.state.hand.drag = Some(id);
            }
            Gesture::Drop(id, at) => {
                if self.state.hand.drag.take().is_none() {
                    return;
                }
                let back = self.sight().is_some_and(|s| s.on_unit(at, id));
                if !back && self.open_map(at) {
                    self.send_to(at);
                }
            }
        }
    }

    fn slide(&mut self, action: Action, track: Rect, at: [f32; 2]) {
        match action {
            Action::Lever => self.commit(ui::lever_value(track, at[1])),
            Action::Chart => {
                if let (Some(session), Some(table)) = (&self.session, &mut self.table) {
                    let map = session.world.map();
                    table
                        .camera
                        .look_at(ui::minimap::cell_at(track, at, [map.width, map.height]));
                }
            }
            Action::Scrub => {
                if let (Some(replay), Some(recorder)) = (
                    &mut self.state.replay,
                    self.session.as_ref().and_then(|s| s.recorder.as_ref()),
                ) {
                    let share = ((at[0] - track.x) / track.w).clamp(0., 1.);
                    replay.at = share * recorder.frames() as f32;
                    replay.playing = false;
                }
            }
            _ => {}
        }
    }

    fn commit(&mut self, percent: u8) {
        self.state.notes.dismiss(Note::Lever);
        if let Some(session) = &mut self.session
            && session.commitment() != percent
        {
            match session.order(Command::SetCommitment(percent.clamp(1, 100))) {
                Ok(()) => self.sound.touch(Touch::Lever),
                Err(e) => self.toast(e.to_string()),
            }
        }
    }

    fn nudge_commitment(&mut self, by: i32) {
        if let Some(session) = &self.session {
            let next = (i32::from(session.commitment()) + by).clamp(1, 100);
            self.commit(next as u8);
        }
    }

    /// The wheel: the lever when over it, the map's zoom when over the map.
    pub fn wheel(&mut self, lines: f32) {
        let Some(at) = self.pointer else { return };
        if self.state.screen == Screen::Match && self.session.is_some() {
            let layout = ui::layout_for(self.ui_size(), self.session.as_ref());
            if layout.is_some_and(|l| l.contains(at)) {
                if lines != 0. {
                    self.nudge_commitment(if lines > 0. { 5 } else { -5 });
                }
                return;
            }
        }
        let surface = Surface {
            hits: &self.hits,
            blockers: &self.blockers,
            map: self.surface_takes_map(),
        };
        if surface.covered(at) {
            return;
        }
        let uv = self.uv(at);
        if let Some(t) = &mut self.table {
            t.camera.zoom(lines, uv, t.world.heights());
        }
    }

    /// Scroll the map by a share of the screen, as with the arrow keys.
    pub fn pan(&mut self, by: [f32; 2]) {
        if by == [0.; 2] || self.state.menu || !self.surface_takes_map() {
            return;
        }
        if let Some(t) = &mut self.table {
            let to = [0.5 - by[0], 0.5 - by[1]];
            t.camera.drag([0.5, 0.5], to, t.world.heights());
        }
    }

    fn look_at_nation(&mut self, id: u8) {
        if let (Some(session), Some(table)) = (&self.session, &mut self.table)
            && let Some(n) = session.world.nation(id)
        {
            table.camera.look_at(n.centre);
        }
    }

    fn give(&mut self, command: Command) {
        let Some(session) = &mut self.session else {
            return;
        };
        match session.order(command) {
            Err(e) => self.toast(e.to_string()),
            Ok(()) => {
                if session.clock.speed == 0 && session.world.phase() == Phase::Running {
                    self.toast("Orders will go out when the clock runs.");
                }
            }
        }
    }

    pub fn act(&mut self, action: Action) {
        match action {
            Action::Select(_)
            | Action::Goto(_)
            | Action::GotoCell(_)
            | Action::NextDanger
            | Action::GotoUnit(_)
            | Action::AllTanks
            | Action::ClosePanel => {
                self.sound.touch(Touch::Paper);
            }
            Action::Menu => self.sound.touch(Touch::Switch),
            // The counter or the eventual event speaks for these.
            Action::Order(Command::Build { .. }) => {}
            Action::Lever | Action::Chart | Action::Scrub => {}
            _ => self.sound.touch(Touch::Key),
        }
        let setup = &mut self.state.setup;
        match action {
            Action::Theatre(setting) => setup.setting = setting,
            Action::Size(size) => {
                setup.size = size;
                setup.nations = SIZES[size].2;
            }
            Action::Nations(by) => {
                setup.nations =
                    (setup.nations as i32 + by).clamp(2, ui::MAX_NATIONS as i32) as usize;
            }
            Action::Level(level) => setup.difficulty = level,
            Action::SeedField => {
                setup.typing_seed = true;
                self.seed_fresh = true;
            }
            Action::SeedRandom => setup.seed = lots().to_string(),
            Action::Draw => self.draw_map(),
            Action::AnotherMap => {
                setup.seed = lots().to_string();
                self.draw_map();
            }
            Action::ToStart => {
                self.session = None;
                self.table = None;
                self.loading = None;
                self.background += 1;
                self.sound.reset();
                self.state.menu = false;
                self.state.confirm = None;
                self.state.replay = None;
                self.state.screen = Screen::Start;
            }
            Action::Begin => {
                self.give(Command::Begin);
                self.state.screen = Screen::Match;
                if let Some(t) = &mut self.table {
                    t.camera.set_zoom(0.4);
                }
                self.look_at_nation(PLAYER);
            }
            Action::Speed(speed) => {
                if let Some(s) = &mut self.session {
                    s.clock.set_speed(speed);
                }
            }
            Action::Aim(aim) => {
                self.state.aim = (self.state.aim != Some(aim)).then_some(aim);
            }
            Action::CancelAim => self.state.aim = None,
            Action::Order(command) => {
                let ally = self
                    .session
                    .as_ref()
                    .filter(|s| check(&s.world, PLAYER, &command).is_ok())
                    .and_then(|s| s.world.would_betray(PLAYER, &command));
                // A tank sent into a neighbour's land takes us to war.
                let war = self.session.as_ref().and_then(|s| match command {
                    Command::MoveUnit { .. } => hand::war_with(&s.world, &command, 0),
                    Command::ChaseUnit { target, .. } => {
                        let prey = s.world.unit(target)?.position;
                        let cell = prey[1] as u32 * s.world.map().width + prey[0] as u32;
                        hand::war_with(&s.world, &command, cell)
                    }
                    // Seizing is an act of war too.
                    Command::Seize { cell } if check(&s.world, PLAYER, &command).is_ok() => {
                        let them = s.world.owner()[cell as usize];
                        (!s.world.at_war(PLAYER, them) && !s.world.allied(PLAYER, them))
                            .then_some(them)
                    }
                    _ => None,
                });
                match (ally, war) {
                    (Some(ally), _) => self.state.confirm = Some(Confirm::Betray(command, ally)),
                    (None, Some(them)) => self.state.confirm = Some(Confirm::War(command, them)),
                    (None, None) => self.give(command),
                }
            }
            Action::AskMirv(cell) => {
                let command = Command::Strike {
                    kind: StrikeKind::Mirv,
                    cell,
                };
                if let Some(s) = &self.session {
                    match check(&s.world, PLAYER, &command) {
                        Ok(()) => self.state.confirm = Some(Confirm::Mirv(cell)),
                        Err(e) => self.toast(e.to_string()),
                    }
                }
            }
            Action::Answer(yes) => {
                let asked = self.state.confirm.take();
                let held = std::mem::take(&mut self.state.hand.held);
                if yes {
                    match asked {
                        Some(Confirm::Betray(command, _) | Confirm::War(command, _)) => {
                            self.give(command);
                            for command in held {
                                self.give(command);
                            }
                        }
                        Some(Confirm::Mirv(cell)) => self.give(Command::Strike {
                            kind: StrikeKind::Mirv,
                            cell,
                        }),
                        None => {}
                    }
                }
            }
            Action::Select(selection) => self.state.selection = selection,
            Action::Goto(id) => {
                if let Some(n) = self.session.as_ref().and_then(|s| s.world.nation(id)) {
                    let map = self.session.as_ref().map(|s| s.world.map().width);
                    let cell = n.centre[1] as u32 * map.unwrap_or(1) + n.centre[0] as u32;
                    self.state.selection = Selection::Nation(id, cell);
                    self.look_at_nation(id);
                }
            }
            Action::GotoCell(cell) => {
                if let Some(session) = &self.session {
                    let at = adapter::cell_position(&session.world, cell);
                    if let Some(table) = &mut self.table {
                        table.camera.look_at(at);
                    }
                }
            }
            Action::NextDanger => {
                let spots: Vec<[f32; 2]> = self.session.as_ref().map_or(Vec::new(), |s| {
                    s.danger.invasions.iter().map(|i| i.anchor).collect()
                });
                if let (false, Some(table)) = (spots.is_empty(), &mut self.table) {
                    table
                        .camera
                        .look_at(spots[self.state.danger_next % spots.len()]);
                    self.state.danger_next += 1;
                }
            }
            Action::Explain => {}
            Action::ClosePanel => self.state.selection = Selection::None,
            Action::GotoUnit(id) => {
                let at = self
                    .session
                    .as_ref()
                    .and_then(|s| s.world.unit(id))
                    .map(|u| u.position);
                if let (Some(at), Some(table)) = (at, &mut self.table) {
                    table.camera.look_at(at);
                    self.state.selection = self.state.hand.take(&[id]);
                    self.state.aim = None;
                }
            }
            Action::AllTanks => {
                let tanks = self.state.hand.tanks();
                if !tanks.is_empty() {
                    self.state.selection = self.state.hand.take(&tanks);
                    self.state.aim = None;
                }
            }
            Action::Menu => {
                if let Some(s) = &mut self.session {
                    self.speed_before_menu = s.clock.speed;
                    s.clock.set_speed(0);
                    self.state.menu = true;
                    self.put_down();
                }
            }
            Action::Resume => {
                self.state.menu = false;
                if let Some(s) = &mut self.session {
                    s.clock.set_speed(self.speed_before_menu);
                }
            }
            Action::Quit => self.quit = true,
            Action::KeepWatching => self.state.watching = true,
            Action::Report => {
                self.leave_replay();
                self.state.menu = false;
                self.state.aim = None;
                self.state.screen = Screen::Report;
            }
            Action::Replay => self.start_replay(),
            Action::ReplayPlay => {
                let frames = self
                    .session
                    .as_ref()
                    .and_then(|s| s.recorder.as_ref())
                    .map_or(0, |r| r.frames());
                if let Some(r) = &mut self.state.replay {
                    if !r.playing && r.at >= frames as f32 {
                        r.at = 0.;
                    }
                    r.playing = !r.playing;
                }
            }
            Action::ReplayFast => {
                if let Some(r) = &mut self.state.replay {
                    r.fast = !r.fast;
                }
            }
            Action::NoteDone(note) => self.state.notes.dismiss(note),
            Action::NoteOpen(note) => self.state.notes.unfolded = Some(note),
            Action::ToggleNotes => {
                self.state.notes.off = !self.state.notes.off;
                self.state.notes.current = None;
            }
            Action::Volume(channel, by) => self.state.volumes.nudge(channel, by),
            Action::InterfaceSize(size) => self.state.interface = size,
            Action::Mute => self.state.volumes.muted = !self.state.volumes.muted,
            Action::Lever | Action::Chart | Action::Scrub => {}
        }
    }

    fn start_replay(&mut self) {
        let Some(session) = &mut self.session else {
            return;
        };
        if let Some(recorder) = &mut session.recorder {
            recorder.close(session.world.owner(), session.world.waste());
            let playback = Playback::new(recorder);
            self.state.replay = Some(Replaying {
                playback,
                // The map on the table still shows the end.
                redraw: true,
                at: 0.,
                playing: true,
                fast: false,
            });
            if let Some(t) = &mut self.table {
                t.world.set_relations(&Relations::default());
                t.camera.set_zoom(1.);
            }
            self.state.selection = Selection::None;
            self.state.screen = Screen::Replay;
            self.chart = None;
        }
    }

    /// Put the present borders back on the table after a replay.
    fn leave_replay(&mut self) {
        if self.state.replay.take().is_none() {
            return;
        }
        if let Some(session) = &mut self.session {
            session.relations_stale = true;
        }
        self.relay = true;
        self.chart = None;
    }

    /// Press the control on screen that matches, as its shortcut does.
    fn trigger(&mut self, wanted: impl Fn(Action) -> bool) {
        let found = self
            .hits
            .iter()
            .rev()
            .find(|h| wanted(h.action))
            .map(|h| (h.action, h.refused.clone()));
        match found {
            Some((_, Some(why))) => self.toast(why),
            Some((action, None)) => self.act(action),
            None => {}
        }
    }

    pub fn typed(&mut self, text: &str) {
        if !self.state.setup.typing_seed {
            return;
        }
        for c in text.chars().filter(char::is_ascii_digit) {
            if std::mem::take(&mut self.seed_fresh) {
                self.state.setup.seed.clear();
            }
            if self.state.setup.seed.len() < 18 {
                self.state.setup.seed.push(c);
            }
        }
    }

    pub fn key(&mut self, key: KeyCode) {
        use KeyCode as K;
        if key == K::Escape {
            return self.escape();
        }
        match self.state.screen {
            Screen::Start => match key {
                K::Backspace if self.state.setup.typing_seed => {
                    self.seed_fresh = false;
                    self.state.setup.seed.pop();
                }
                K::Enter | K::NumpadEnter => self.act(Action::Draw),
                _ => {}
            },
            Screen::Ground => match key {
                K::Enter | K::NumpadEnter => self.act(Action::Begin),
                K::KeyR => self.act(Action::AnotherMap),
                _ => {}
            },
            Screen::Replay => {
                if key == K::Space {
                    self.act(Action::ReplayPlay);
                }
            }
            Screen::Match if !self.state.menu && self.state.confirm.is_none() => {
                self.match_key(key);
            }
            _ => {}
        }
    }

    fn escape(&mut self) {
        match self.state.screen {
            Screen::Match => {
                if self.state.hand.drag.is_some() {
                    self.put_down();
                } else if self.state.confirm.is_some() {
                    self.act(Action::Answer(false));
                } else if self.state.menu {
                    self.act(Action::Resume);
                } else if self.state.aim.is_some() {
                    self.state.aim = None;
                } else if self.state.selection != Selection::None {
                    self.state.selection = Selection::None;
                } else {
                    self.act(Action::Menu);
                }
            }
            Screen::Ground | Screen::Loading => self.act(Action::ToStart),
            Screen::Replay => self.act(Action::Report),
            Screen::Start => self.state.setup.typing_seed = false,
            Screen::Report => {}
        }
    }

    fn match_key(&mut self, key: KeyCode) {
        use Command as C;
        use KeyCode as K;
        let digit = [
            K::Digit1,
            K::Digit2,
            K::Digit3,
            K::Digit4,
            K::Digit5,
            K::Digit6,
            K::Digit7,
            K::Digit8,
            K::Digit9,
            K::Digit0,
        ]
        .iter()
        .position(|&d| d == key);
        if let Some(&kind) = digit.and_then(|i| BuildingKind::ALL.get(i)) {
            return self.trigger(|a| a == Action::Aim(Aim::Build(kind)));
        }
        let order = |wanted: fn(&C) -> bool| move |a| matches!(a, Action::Order(c) if wanted(&c));
        match key {
            K::Tab => {
                let roster = self.state.hand.roster();
                let held = self.picked().first().copied();
                let after = held
                    .and_then(|id| roster.iter().position(|&r| r == id))
                    .map_or(0, |i| i + 1);
                if let Some(&next) = roster.get(after % roster.len().max(1)) {
                    self.act(Action::GotoUnit(next));
                }
            }
            K::KeyE => self.act(Action::AllTanks),
            K::Space => {
                if let Some(s) = &mut self.session {
                    s.clock.toggle_pause();
                    self.sound.touch(Touch::Key);
                }
            }
            K::Comma | K::Period => {
                if let Some(s) = &mut self.session {
                    s.clock.faster(if key == K::Period { 1 } else { -1 });
                }
            }
            K::BracketLeft => self.nudge_commitment(-5),
            K::BracketRight => self.nudge_commitment(5),
            K::Home => {
                self.look_at_nation(PLAYER);
                self.act(Action::Goto(PLAYER));
            }
            K::KeyA => self.trigger(order(|c| matches!(c, C::Attack { .. }))),
            K::KeyX => self.trigger(order(|c| matches!(c, C::CancelAttack { .. }))),
            K::KeyB => self.trigger(order(|c| matches!(c, C::LaunchBoat { .. }))),
            K::KeyR => self.trigger(order(|c| matches!(c, C::RecallBoat { .. }))),
            K::KeyF => self.trigger(order(|c| {
                matches!(
                    c,
                    C::OfferAlliance { .. } | C::AcceptAlliance { .. } | C::LeaveAlliance { .. }
                )
            })),
            K::KeyT => self.trigger(order(|c| {
                matches!(c, C::Embargo { .. } | C::LiftEmbargo { .. })
            })),
            K::KeyU => self.trigger(order(|c| matches!(c, C::Upgrade { .. }))),
            K::KeyV => self.trigger(order(|c| matches!(c, C::Seize { .. }))),
            K::Delete => self.trigger(order(|c| matches!(c, C::Demolish { .. }))),
            K::KeyY => self.trigger(order(|c| matches!(c, C::BuyUnit { .. }))),
            K::KeyG => self.trigger(|a| matches!(a, Action::Aim(Aim::March(_)))),
            K::KeyM => self.trigger(order(|c| {
                matches!(
                    c,
                    C::Strike {
                        kind: StrikeKind::Missile,
                        ..
                    }
                )
            })),
            K::KeyN => self.trigger(order(|c| {
                matches!(
                    c,
                    C::Strike {
                        kind: StrikeKind::Nuke,
                        ..
                    }
                )
            })),
            K::KeyC => self.trigger(order(|c| matches!(c, C::ClearWaste | C::CancelClearWaste))),
            _ => {}
        }
    }

    fn map_click(&mut self, at: [f32; 2], shift: bool) {
        let uv = self.uv(at);
        let Some(table) = &self.table else { return };
        let Some(session) = &self.session else { return };
        let picked = table.camera.pick(uv, table.world.heights());
        let world = &session.world;
        let near = |cell: [f32; 2], lift: f32, reach: f32| {
            self.screen_of(cell).and_then(|[x, y]| {
                // Pieces stand on poles: anywhere from the foot to the sign.
                let dy = at[1] - at[1].clamp(y - lift, y);
                let d = (at[0] - x).hypot(dy);
                (d < reach).then_some(d)
            })
        };
        match self.state.screen {
            Screen::Ground => {
                let spawn = world
                    .map()
                    .spawns
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &[x, y])| {
                        Some((near([x as f32 + 0.5, y as f32 + 0.5], 34., 26.)?, i))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((_, index)) = spawn {
                    self.give(Command::PickSpawn(index));
                }
            }
            Screen::Match => {
                let cell = picked.map(|[x, y]| y * world.map().width + x);
                if let Some(aim) = self.state.aim {
                    let Some(cell) = cell else { return };
                    let command = match aim {
                        Aim::Build(kind) => match ui::site(world, kind, cell) {
                            Ok(cell) => Command::Build { kind, cell },
                            Err(e) => return self.toast(e.to_string()),
                        },
                        Aim::Strike(kind) => Command::Strike { kind, cell },
                        // MARCH was pressed; this is the destination.
                        Aim::March(id) => {
                            let mut picked = self.picked();
                            if !picked.contains(&id) {
                                picked = vec![id];
                            }
                            let to = self.sight().and_then(|s| s.target(at, id));
                            if !shift {
                                self.state.aim = None;
                            }
                            return self.send(&picked, to.unwrap_or(Target { cell, foe: None }));
                        }
                    };
                    if let Err(e) = check(world, PLAYER, &command) {
                        return self.toast(e.to_string());
                    }
                    if !shift {
                        self.state.aim = None;
                    }
                    return self.act(Action::Order(command));
                }
                let before = self.state.selection;
                if shift {
                    // Adding to what is in hand; anything else leaves it be.
                    let under = self.sight().map_or_else(Vec::new, |s| s.own_units(at));
                    let picked = self.picked();
                    let next = under
                        .iter()
                        .find(|u| !picked.contains(&u.1))
                        .or_else(|| under.first());
                    if let Some(&(_, id)) = next {
                        self.toggle_unit(id);
                    }
                    return;
                }
                let piece = self.sight().and_then(|s| s.piece(at, before));
                let selection = piece.unwrap_or_else(|| {
                    let Some(cell) = cell else {
                        return Selection::None;
                    };
                    match world.owner()[cell as usize] {
                        0 => Selection::Ground(cell),
                        id => Selection::Nation(id, cell),
                    }
                });
                self.state.selection = match selection {
                    Selection::Unit(id) => self.state.hand.take(&[id]),
                    other => other,
                };
                if self.state.selection != before {
                    self.sound.touch(Touch::Paper);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
