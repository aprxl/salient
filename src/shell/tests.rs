//! The game driven as the window drives it: pointer, buttons and keys over the
//! controls actually on screen. Tests that need the map drawn use a GPU and
//! pass without doing anything where there is none.

use super::*;
use crate::game::Difficulty;
use atomos::renderer::test_support::Scene;
use salient_sim::{NationId, Refusal, Target, UnitKind};
use std::sync::{Mutex, MutexGuard, PoisonError};

const SIZE: [u32; 2] = [1360, 800];

fn options() -> Options {
    Options {
        samples: 1,
        scale: 1.,
    }
}

fn map(nations: usize, seed: u64) -> Map {
    Map::generate(&MapConfig {
        width: 320,
        height: 200,
        nations,
        seed,
        setting: ui::Setup::default().setting,
    })
}

/// A shell with a match running and no map drawn, so no GPU is needed.
fn playing() -> Shell {
    let mut shell = Shell::new(SIZE, 1., options());
    shell.session = Some(Session::from_map(map(4, 3), Difficulty::Easy));
    shell.state.screen = Screen::Match;
    shell.act(Action::Begin);
    shell.interface();
    shell
}

/// A shell on a device of its own.
/// Held by the test that has a device. Several drivers coming and going at
/// once stall now and then, and the run never ends.
static GPU: Mutex<()> = Mutex::new(());

struct Rig {
    scene: Scene,
    shell: Shell,
    /// Last, so the device is gone before the next test makes one.
    _turn: MutexGuard<'static, ()>,
}

impl Rig {
    fn new() -> Option<Self> {
        let turn = GPU.lock().unwrap_or_else(PoisonError::into_inner);
        let scene = Scene::new((SIZE[0], SIZE[1]));
        if scene.is_none() {
            eprintln!("no GPU adapter; nothing exercised");
        }
        Some(Self {
            scene: scene?,
            shell: Shell::new(SIZE, 1., options()),
            _turn: turn,
        })
    }

    /// A match on a small map with gold to spare, the player's flag planted
    /// and the opponents holding still.
    fn start(&mut self, nations: usize, gold: f64) {
        let session = Session::with_start(map(nations, 11), Difficulty::Easy, gold);
        self.lay_out(session);
        self.click_action(|a| a == Action::Begin);
        self.session().passive = true;
    }

    fn lay_out(&mut self, session: Session) {
        let (device, queue) = self.scene.gpu();
        self.shell.lay_out(device, queue, session);
        self.frame(0.);
    }

    /// One frame, recorded and submitted like the window's.
    fn frame(&mut self, dt: f32) {
        let (device, queue) = self.scene.gpu();
        self.shell.update(device, queue, dt);
        self.shell.interface();
        let mut encoder = device.create_command_encoder(&Default::default());
        self.shell.render(device, queue, &mut encoder);
        queue.submit([encoder.finish()]);
    }

    fn session(&mut self) -> &mut Session {
        self.shell.session.as_mut().expect("a match")
    }

    /// Run the match itself on by `seconds`, then show the result.
    fn pass(&mut self, seconds: f32) {
        for _ in 0..(seconds * 10.) as u32 {
            self.session().step();
        }
        self.frame(0.);
    }

    fn click(&mut self, at: [f32; 2]) {
        self.shell.pointer_moved(at);
        self.shell.press();
        self.shell.release(false);
        self.frame(0.);
    }

    /// Click the control on screen that does what `wanted` says, checking that
    /// nothing lies over it.
    fn click_action(&mut self, wanted: impl Fn(Action) -> bool) {
        self.frame(0.);
        let hit = self
            .shell
            .hits
            .iter()
            .rev()
            .find(|h| wanted(h.action))
            .cloned()
            .expect("no such control on screen");
        assert_eq!(hit.refused, None, "the control is disabled");
        let at = hit.rect.centre();
        let top = Canvas::hit_at(&self.shell.hits, at).expect("a control there");
        assert_eq!(top.action, hit.action, "something lies over it");
        self.click(at);
    }

    fn right_click(&mut self, at: [f32; 2]) {
        self.shell.pointer_moved(at);
        self.shell.right_click();
        self.frame(0.);
    }

    /// Look at a map position, and say where on screen it is.
    fn look(&mut self, cell: [f32; 2], zoom: f32) -> [f32; 2] {
        let camera = self.shell.camera_mut().expect("a map");
        camera.set_zoom(zoom);
        camera.look_at(cell);
        self.frame(0.);
        self.shell.screen_of(cell).expect("on screen")
    }

    fn right_click_map(&mut self, cell: [f32; 2]) {
        let at = self.look(cell, 0.3);
        self.right_click(at);
    }

    /// A match with a yard of ours and several tanks standing in it.
    fn armed(nations: usize) -> Option<Self> {
        let mut rig = Self::new()?;
        rig.start(nations, 200_000.);
        crate::script::army(rig.session());
        rig.pass(20.);
        assert!(rig.tanks().len() > 1, "no tanks");
        Some(rig)
    }

    /// Our tanks' ids, TANK 1 first.
    fn tanks(&mut self) -> Vec<u32> {
        self.frame(0.);
        self.shell.state.hand.tanks()
    }

    /// Where unit `id`'s model is drawn, with the camera over it.
    fn model(&mut self, id: u32) -> [f32; 2] {
        let at = self.session().world.unit(id).expect("alive").position;
        self.look(at, 0.3);
        let spot = self.shell.unit_spot(id).expect("drawn");
        self.shell.screen_of(spot).expect("on screen")
    }

    fn bound_for(&mut self, id: u32) -> Option<[f32; 2]> {
        self.session().world.unit_report(id)?.destination
    }

    /// A cell of our own ground well away from every unit.
    fn open_ground(&mut self) -> [f32; 2] {
        let home = self.centre_of(PLAYER);
        let world = &self.session().world;
        (1..20)
            .flat_map(|i| {
                let d = i as f32 * 3.;
                [[d, 0.], [-d, 0.], [0., d], [0., -d]]
            })
            .map(|[x, y]| [home[0] + x, home[1] + y])
            .find(|&[x, y]| {
                let cell = y as u32 * world.map().width + x as u32;
                world.owner().get(cell as usize) == Some(&PLAYER)
                    && !world.map().terrain[cell as usize].is_water()
                    && world.building_at(cell).is_none()
                    && world
                        .units()
                        .iter()
                        .all(|u| (u.position[0] - x).hypot(u.position[1] - y) > 9.)
            })
            .expect("open ground")
    }

    /// Bring a map position to the middle of the screen and click it.
    fn click_map(&mut self, cell: [f32; 2]) {
        let camera = self.shell.camera_mut().expect("a map");
        camera.set_zoom(0.3);
        camera.look_at(cell);
        self.frame(0.);
        let at = self.shell.screen_of(cell).expect("on screen");
        self.click(at);
    }

    fn click_cell(&mut self, cell: u32) {
        let at = adapter::cell_position(&self.session().world, cell);
        self.click_map(at);
    }

    /// Put up a building of `kind` near `about` by the tray's key and a click.
    fn build(&mut self, kind: BuildingKind, about: [f32; 2]) -> u32 {
        let digit = BuildingKind::ALL.iter().position(|&k| k == kind).unwrap();
        let keys = [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit7,
            KeyCode::Digit8,
            KeyCode::Digit9,
        ];
        let world = &self.session().world;
        let width = world.map().width;
        let from = about[1] as u32 * width + about[0] as u32;
        let cell = world
            .placement_near(PLAYER, kind, from, 60)
            .unwrap_or_else(|| panic!("nowhere for a {kind:?}"));
        let before = world.buildings().len();
        self.frame(0.);
        self.shell.key(keys[digit]);
        assert_eq!(self.shell.state.aim, Some(Aim::Build(kind)), "{kind:?}");
        self.click_cell(cell);
        self.pass(0.2);
        let toast = self.shell.state.toast.clone();
        let built = &self.session().world.buildings()[before..];
        let id = built.iter().find(|b| b.owner == PLAYER && b.kind == kind);
        id.unwrap_or_else(|| panic!("no {kind:?}: {toast:?}")).id
    }

    /// Banks, and time to fill them: gold is capped by storage.
    fn deepen_the_vaults(&mut self, about: [f32; 2]) {
        for _ in 0..3 {
            self.pass(60.);
            self.build(BuildingKind::Bank, about);
        }
        self.pass(120.);
    }

    fn centre_of(&mut self, nation: NationId) -> [f32; 2] {
        self.session().world.nation(nation).expect("alive").centre
    }
}

#[test]
fn the_map_number_is_typed_only_into_its_field() {
    let mut shell = Shell::new(SIZE, 1., options());
    let before = shell.state.setup.seed.clone();
    shell.typed("12");
    assert_eq!(shell.state.setup.seed, before);
    shell.act(Action::SeedField);
    shell.typed("4x2");
    assert_eq!(shell.state.setup.seed, "42");
    shell.key(KeyCode::Backspace);
    assert_eq!(shell.state.setup.seed, "4");
}

#[test]
fn keys_work_the_controls_they_name() {
    let mut shell = playing();
    let speed = |s: &Shell| s.session.as_ref().unwrap().clock.speed;
    shell.key(KeyCode::Space);
    assert_eq!(speed(&shell), 0);
    shell.key(KeyCode::Space);
    shell.key(KeyCode::Period);
    assert_eq!(speed(&shell), 2);

    // Nothing is affordable or not according to the tray, and says so.
    shell.key(KeyCode::Digit4);
    assert!(shell.state.aim.is_some() || shell.state.toast.is_some());

    // Escape puts the piece down, then opens and closes the menu.
    shell.state.aim = Some(Aim::Build(BuildingKind::City));
    shell.key(KeyCode::Escape);
    assert!(shell.state.aim.is_none() && !shell.state.menu);
    shell.key(KeyCode::Escape);
    assert!(shell.state.menu && speed(&shell) == 0);
    shell.key(KeyCode::Escape);
    assert!(!shell.state.menu && speed(&shell) == 2);
}

#[test]
fn clicks_on_a_panel_stay_on_the_panel() {
    let mut shell = playing();
    // The gold row: the troops row opens our own file.
    let ledger = ui::canvas::Rect::new(12., 12., 334., 40.);
    shell.pointer_moved(ledger.centre());
    shell.press();
    shell.release(false);
    assert_eq!(shell.state.selection, Selection::None);
}

#[test]
fn tanks_are_bought_and_marched() {
    let Some(mut rig) = Rig::new() else { return };
    rig.start(2, 60_000.);
    rig.pass(60.);
    let home = rig.centre_of(PLAYER);
    rig.deepen_the_vaults(home);
    let outposts: Vec<u32> = (0..3)
        .map(|_| rig.build(BuildingKind::Outpost, home))
        .collect();
    rig.pass(40.);
    let cell = rig.session().world.building(outposts[0]).unwrap().cell;
    rig.click_cell(cell);
    let picked = rig.shell.state.selection;
    assert!(
        matches!(picked, Selection::Building(id) if outposts.contains(&id)),
        "picked {picked:?}, phase {:?}, aim {:?}",
        rig.session().world.phase(),
        rig.shell.state.aim
    );
    rig.shell.key(KeyCode::KeyY);
    rig.pass(1.);
    let tank = rig
        .session()
        .world
        .units()
        .iter()
        .find(|u| u.owner == PLAYER && u.kind == UnitKind::Tank)
        .map(|u| (u.id, u.position))
        .unwrap_or_else(|| panic!("no tank: {:?}", rig.shell.state.toast));
    // The model stands aside from the yard's signs; click it where it is.
    let camera = rig.shell.camera_mut().expect("a map");
    camera.set_zoom(0.3);
    camera.look_at(tank.1);
    rig.frame(0.);
    let model = rig.shell.unit_spot(tank.0).expect("drawn");
    rig.click_map(model);
    assert_eq!(rig.shell.state.selection, Selection::Unit(tank.0));
    rig.frame(0.);
    rig.shell.key(KeyCode::KeyG);
    assert_eq!(rig.shell.state.aim, Some(Aim::March(tank.0)));
    let home = rig.centre_of(PLAYER);
    let there = [home[0] + 6., home[1] + 2.];
    rig.click_map(there);
    assert_eq!(rig.shell.state.aim, None, "{:?}", rig.shell.state.toast);
    rig.pass(5.);
    let now = rig
        .session()
        .world
        .unit(tank.0)
        .expect("still there")
        .position;
    assert!(now != tank.1, "the tank never moved");

    // The roster jumps to it, and then a right click on ground is an order.
    rig.shell.state.selection = Selection::None;
    rig.click_action(|a| a == Action::GotoUnit(tank.0));
    assert_eq!(rig.shell.state.selection, Selection::Unit(tank.0));
    rig.pass(10.);
    rig.right_click_map([home[0] - 6., home[1] - 3.]);
    assert_eq!(rig.shell.state.selection, Selection::Unit(tank.0));
    rig.pass(0.2);
    let moving = rig
        .session()
        .world
        .unit(tank.0)
        .expect("still there")
        .moving();
    assert!(moving, "no order: {:?}", rig.shell.state.toast);

    // Their name plate opens their file, unit in hand or not.
    let theirs = rig.centre_of(2);
    rig.click_map(theirs);
    assert!(
        matches!(rig.shell.state.selection, Selection::Nation(2, _)),
        "{:?}",
        rig.shell.state.selection
    );

    // Into a neighbour at peace, the order is asked about first.
    rig.click_action(|a| a == Action::GotoUnit(tank.0));
    let world = &rig.session().world;
    let width = world.map().width;
    let centre = theirs[1] as u32 * width + theirs[0] as u32;
    // Their ground clear of the name plate.
    let cell = (0..world.owner().len() as u32)
        .filter(|&c| world.would_start_war(PLAYER, tank.0, c) == Some(2))
        .filter(|&c| world.building_at(c).is_none())
        .filter(|&c| (c % width).abs_diff(centre % width) < 4)
        .find(|&c| (c / width).abs_diff(centre / width) > 14)
        .expect("ground of theirs away from the plate");
    let command = Command::MoveUnit { id: tank.0, cell };
    assert_eq!(check(world, PLAYER, &command), Ok(()));
    let there = adapter::cell_position(&rig.session().world, cell);
    rig.right_click_map(there);
    assert_eq!(rig.shell.state.confirm, Some(Confirm::War(command, 2)));
    rig.click_action(|a| a == Action::Answer(true));
    rig.pass(0.2);
    assert!(rig.session().world.at_war(PLAYER, 2));
}

#[test]
fn a_left_click_never_orders_and_a_right_click_does() {
    let Some(mut rig) = Rig::armed(2) else { return };
    let tank = rig.tanks()[0];
    rig.shell.act(Action::GotoUnit(tank));
    rig.pass(30.);
    assert_eq!(rig.bound_for(tank), None);
    let ground = rig.open_ground();
    rig.click_map(ground);
    rig.pass(0.2);
    assert_eq!(rig.bound_for(tank), None, "a left click gave an order");
    assert!(!matches!(rig.shell.state.selection, Selection::Unit(_)));
    // With nothing picked up a right click only closes the file.
    rig.right_click_map(ground);
    assert_eq!(rig.shell.state.selection, Selection::None);

    let model = rig.model(tank);
    rig.click(model);
    assert!(matches!(rig.shell.state.selection, Selection::Unit(_)));
    let tank = rig.shell.picked()[0];
    rig.right_click_map(ground);
    rig.pass(0.2);
    let to = rig.bound_for(tank).expect("no order");
    assert!((to[0] - ground[0]).hypot(to[1] - ground[1]) < 2., "{to:?}");
}

#[test]
fn a_drag_sends_the_unit_and_leaves_the_map_still() {
    let Some(mut rig) = Rig::armed(2) else { return };
    let tank = rig.tanks()[0];
    rig.pass(30.);
    let ground = rig.open_ground();
    let model = rig.model(tank);
    // Zoomed out enough to see both the tank and where it is to go.
    let there = rig.shell.screen_of(ground).expect("on screen");
    let drag = |rig: &mut Rig, to: [f32; 2]| {
        rig.shell.pointer_moved(model);
        rig.shell.press();
        rig.shell.pointer_moved(to);
        rig.frame(0.);
    };

    // Escape drops it, and letting go then does nothing.
    drag(&mut rig, there);
    assert!(rig.shell.state.hand.drag.is_some());
    rig.shell.key(KeyCode::Escape);
    rig.shell.release(false);
    rig.pass(0.2);
    assert!(rig.shell.state.hand.drag.is_none() && !rig.shell.state.menu);
    let carried = rig.shell.picked()[0];
    assert_eq!(rig.bound_for(carried), None);

    // So does putting it back where it was.
    let model = rig.model(tank);
    rig.shell.pointer_moved(model);
    rig.shell.press();
    rig.shell.pointer_moved([model[0] + 80., model[1]]);
    rig.shell.pointer_moved(model);
    rig.shell.release(false);
    rig.pass(0.2);
    let carried = rig.shell.picked()[0];
    assert_eq!(rig.bound_for(carried), None);

    let model = rig.model(tank);
    let there = rig.shell.screen_of(ground).expect("on screen");
    rig.shell.pointer_moved(model);
    rig.shell.press();
    rig.shell.pointer_moved(there);
    rig.frame(0.);
    assert_eq!(
        rig.shell.screen_of(ground),
        Some(there),
        "the map was panned"
    );
    rig.shell.release(false);
    rig.pass(0.2);
    let carried = rig.shell.picked()[0];
    assert!(rig.bound_for(carried).is_some(), "no order");
}

#[test]
fn tanks_sent_together_spread_out_and_war_is_asked_about_once() {
    let Some(mut rig) = Rig::armed(2) else { return };
    let tanks = rig.tanks();
    rig.shell.key(KeyCode::KeyE);
    assert_eq!(rig.shell.picked(), tanks);
    rig.pass(30.);
    let ground = rig.open_ground();
    rig.right_click_map(ground);
    rig.pass(0.2);
    let mut spots: Vec<[f32; 2]> = tanks
        .iter()
        .map(|&id| rig.bound_for(id).expect("no order"))
        .collect();
    spots.dedup();
    assert_eq!(spots.len(), tanks.len(), "on one cell: {spots:?}");

    // Into a neighbour at peace: one question for the lot.
    let theirs = rig.centre_of(2);
    rig.right_click_map(theirs);
    assert!(
        matches!(rig.shell.state.confirm, Some(Confirm::War(_, 2))),
        "{:?} {:?}",
        rig.shell.state.confirm,
        rig.shell.state.toast
    );
    assert_eq!(rig.shell.state.hand.held.len(), tanks.len() - 1);
    rig.shell.act(Action::Answer(true));
    assert_eq!(rig.shell.state.confirm, None);
    rig.pass(0.2);
    for &id in &tanks {
        let unit = rig.session().world.unit(id).expect("alive");
        assert_eq!(unit.objective, Some(2));
    }

    // Shift click takes one out of the group and puts it back.
    rig.click_action(|a| a == Action::GotoUnit(tanks[0]));
    assert_eq!(rig.shell.picked(), [tanks[0]]);
    rig.shell
        .gesture(Gesture::Click(Action::GotoUnit(tanks[1])), true);
    assert_eq!(rig.shell.picked(), tanks[..2]);
    rig.shell
        .gesture(Gesture::Click(Action::GotoUnit(tanks[0])), true);
    assert_eq!(rig.shell.picked(), [tanks[1]]);

    // Tab goes on to the next in the roster.
    rig.shell.key(KeyCode::Tab);
    assert_ne!(rig.shell.picked(), [tanks[1]]);
}

#[test]
fn our_tanks_are_picked_out_of_a_pile_with_theirs_nearer_the_pointer() {
    let Some(mut rig) = Rig::new() else { return };
    rig.start(4, 200_000.);
    rig.session().passive = false;
    crate::script::play(rig.session(), 150., true);
    crate::script::melee(rig.session()).expect("tanks among ours");
    rig.session().passive = true;
    let apart = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let world = &rig.session().world;
    let tanks = |ours: bool| {
        world
            .units()
            .iter()
            .filter(move |u| (u.owner == PLAYER) == ours && u.kind == UnitKind::Tank)
            .map(|u| (u.id, u.position))
    };
    // Theirs nearest to any of ours, and where the two stand.
    let (foe, at) = tanks(true)
        .flat_map(|a| tanks(false).map(move |b| (a.1, b)))
        .min_by(|a, b| apart(a.0, a.1.1).total_cmp(&apart(b.0, b.1.1)))
        .map(|(ours, theirs)| (theirs.0, ours))
        .expect("tanks of both");
    // The rest of ours drive up to make a pile there.
    let ids: Vec<u32> = tanks(true).map(|t| t.0).collect();
    let cell = at[1] as u32 * world.map().width + at[0] as u32;
    for id in ids {
        let _ = rig.session().order(Command::MoveUnit { id, cell });
    }
    rig.pass(8.);
    // From high enough, a pointer nearer theirs than any of ours that still
    // has two of ours in a pile under it.
    let (pointer, pile) = [0.3, 0.4, 0.5, 0.65, 0.8, 1.]
        .into_iter()
        .find_map(|zoom| {
            rig.look(at, zoom);
            let [fx, fy] = rig.shell.screen_of(rig.shell.unit_spot(foe)?)?;
            let sight = rig.shell.sight()?;
            (-30..=30)
                .flat_map(|x| (-30..=30).map(move |y| [fx + x as f32, fy + y as f32]))
                .find_map(|p| {
                    let units = sight.own_units(p);
                    let &(nearest, _) = units.first()?;
                    let theirs = (p[0] - fx).hypot(p[1] - fy);
                    let pile: Vec<u32> = units
                        .iter()
                        .filter(|u| u.0 <= nearest + 16.)
                        .map(|u| u.1)
                        .collect();
                    (theirs < nearest && pile.len() > 1).then_some((p, pile))
                })
        })
        .expect("a pile beside one of theirs");
    let mut reached = Vec::new();
    for _ in 0..pile.len() + 2 {
        rig.click(pointer);
        reached.extend(rig.shell.picked());
    }
    for id in pile {
        assert!(reached.contains(&id), "{id} never picked: {reached:?}");
    }
}

/// A match with another nation's pocket on our border, its file open.
fn with_pocket() -> Option<(Rig, u32, u8)> {
    let mut rig = Rig::new()?;
    rig.start(4, 200_000.);
    rig.session().passive = false;
    crate::script::play(rig.session(), 150., true);
    let pocket = (0..6_000).find_map(|_| {
        let found = crate::script::pocket_to_seize(rig.session())
            .filter(|p| !rig.session().world.at_war(PLAYER, p.owner));
        if found.is_none() {
            rig.session().step();
        }
        found
    });
    let pocket = pocket.expect("a pocket on our border");
    rig.session().passive = true;
    rig.shell.state.selection = Selection::Nation(pocket.owner, pocket.cell);
    rig.frame(0.);
    Some((rig, pocket.cell, pocket.owner))
}

#[test]
fn seizing_from_the_file_asks_about_war_and_betrayal() {
    let Some((mut rig, cell, them)) = with_pocket() else {
        return;
    };
    let seize = Command::Seize { cell };
    let order = |a| a == Action::Order(seize);
    rig.click_action(order);
    assert_eq!(rig.shell.state.confirm, Some(Confirm::War(seize, them)));
    rig.click_action(|a| a == Action::Answer(false));
    rig.pass(0.2);
    assert!(!rig.session().world.at_war(PLAYER, them));
    assert!(rig.session().world.seizures().is_empty());

    // An ally's pocket is asked about as a betrayal.
    let offer = Command::OfferAlliance { to: PLAYER };
    rig.session().scripted.push((them, offer));
    rig.pass(0.2);
    let accept = Command::AcceptAlliance { from: them };
    assert!(rig.session().order(accept).is_ok());
    rig.pass(0.2);
    assert!(rig.session().world.allied(PLAYER, them));
    rig.click_action(order);
    assert_eq!(rig.shell.state.confirm, Some(Confirm::Betray(seize, them)));
    rig.click_action(|a| a == Action::Answer(true));
    rig.pass(0.2);
    assert!(!rig.session().world.allied(PLAYER, them));
    let seizures = rig.session().world.seizures();
    assert!(seizures.iter().any(|s| s.attacker == PLAYER), "no seizure");
}

#[test]
fn a_pocket_we_do_not_touch_is_refused() {
    let Some((mut rig, _, _)) = with_pocket() else {
        return;
    };
    let far = (0..6_000).find_map(|_| {
        let world = &rig.session().world;
        let found = world
            .pockets()
            .into_iter()
            .find(|p| p.owner != PLAYER && p.owner != 0 && !p.touches(PLAYER));
        if found.is_none() {
            rig.session().step();
        }
        found
    });
    let far = far.expect("a pocket away from us");
    rig.shell.state.selection = Selection::Nation(far.owner, far.cell);
    rig.frame(0.);
    let seize = Action::Order(Command::Seize { cell: far.cell });
    let hit = rig.shell.hits.iter().find(|h| h.action == seize);
    let refused = hit.expect("the button").refused.clone();
    assert_eq!(refused, Some(Refusal::PocketOutOfReach.to_string()));
}

#[test]
fn a_right_click_on_their_tank_chases_it() {
    let Some(mut rig) = Rig::new() else { return };
    rig.start(4, 200_000.);
    rig.session().passive = false;
    crate::script::play(rig.session(), 150., true);
    crate::script::melee(rig.session()).expect("tanks among ours");
    rig.session().passive = true;
    let ours = rig.tanks()[0];
    let foe = rig
        .session()
        .world
        .units()
        .iter()
        .find(|u| u.owner != PLAYER && u.kind == UnitKind::Tank)
        .expect("theirs")
        .id;
    rig.shell.state.selection = Selection::Unit(ours);
    let at = rig.model(foe);
    rig.right_click(at);
    if rig.shell.state.confirm.is_some() {
        rig.click_action(|a| a == Action::Answer(true));
    }
    rig.pass(0.2);
    let unit = rig.session().world.unit(ours).expect("alive");
    assert!(unit.chasing.is_some(), "not chasing: {:?}", unit.objective);
}

#[test]
fn works_are_upgraded_and_demolished() {
    let Some(mut rig) = Rig::new() else { return };
    rig.start(2, 60_000.);
    rig.pass(40.);
    let home = rig.centre_of(PLAYER);
    let id = rig.build(BuildingKind::Market, home);
    rig.pass(30.);
    let cell = rig.session().world.building(id).unwrap().cell;
    rig.click_cell(cell);
    assert_eq!(rig.shell.state.selection, Selection::Building(id));
    rig.shell.key(KeyCode::KeyU);
    rig.pass(30.);
    assert_eq!(rig.session().world.building(id).unwrap().level, 2);
    rig.shell.key(KeyCode::Delete);
    rig.pass(1.);
    assert!(rig.session().world.building(id).is_none());
    assert_eq!(rig.shell.state.selection, Selection::None, "stale file");
}

#[test]
fn an_expedition_sails_and_is_recalled() {
    let Some(mut rig) = Rig::new() else { return };
    rig.start(2, 60_000.);
    // Far enough to have reached a shore.
    let port = BuildingKind::Port;
    for _ in 0..30 {
        rig.pass(10.);
        let home = rig.centre_of(PLAYER);
        let world = &rig.session().world;
        let from = home[1] as u32 * world.map().width + home[0] as u32;
        if world.placement_near(PLAYER, port, from, 60).is_some() {
            break;
        }
    }
    let home = rig.centre_of(PLAYER);
    rig.build(port, home);
    rig.pass(40.);
    // Any shore across the water that the world will take a boat to.
    let world = &rig.session().world;
    let target = (0..world.owner().len() as u32)
        .find(|&cell| {
            let order = Command::LaunchBoat {
                cell,
                percent: None,
            };
            let far = adapter::cell_position(world, cell);
            (far[0] - home[0]).hypot(far[1] - home[1]) > 15.
                && world.owner()[cell as usize] != PLAYER
                && check(world, PLAYER, &order).is_ok()
        })
        .unwrap_or_else(|| {
            let mut why = std::collections::BTreeMap::new();
            for cell in (0..world.owner().len() as u32).step_by(7) {
                let order = Command::LaunchBoat {
                    cell,
                    percent: None,
                };
                *why.entry(format!("{:?}", check(world, PLAYER, &order)))
                    .or_insert(0) += 1;
            }
            panic!("no shore to sail to from {home:?}: {why:?}")
        });
    // The staff would mention that shore, were it an island.
    assert!(notes::island_in_reach(rig.session(), &[target]));
    rig.click_cell(target);
    rig.frame(0.);
    rig.shell.key(KeyCode::KeyB);
    rig.pass(1.);
    let boat = rig
        .session()
        .world
        .boats()
        .iter()
        .find(|b| b.owner == PLAYER)
        .map(|b| (b.id, b.position))
        .unwrap_or_else(|| panic!("no boat: {:?}", rig.shell.state.toast));
    rig.click_map(boat.1);
    assert_eq!(rig.shell.state.selection, Selection::Boat(boat.0));
    rig.shell.key(KeyCode::KeyR);
    rig.pass(120.);
    assert!(rig.session().world.boat(boat.0).is_none(), "still at sea");
    assert_eq!(rig.shell.state.selection, Selection::None);
    let lines = &rig.session().feed.lines;
    assert!(lines.iter().any(|l| l.text == "EXPEDITION IS HOME"));
}

#[test]
fn a_telegram_is_answered_either_way() {
    let Some(mut rig) = Rig::new() else { return };
    rig.start(4, 500.);
    rig.pass(5.);
    let offer = Command::OfferAlliance { to: PLAYER };
    for (other, accept) in [(2, false), (3, true)] {
        rig.session().scripted.push((other, offer));
        rig.pass(0.2);
        assert!(rig.session().world.relation(PLAYER, other).offer.is_some());
        rig.click_action(|a| match a {
            Action::Order(Command::AcceptAlliance { from }) => accept && from == other,
            Action::Order(Command::RejectAlliance { from }) => !accept && from == other,
            _ => false,
        });
        rig.pass(0.2);
        assert_eq!(rig.session().world.allied(PLAYER, other), accept);
        assert!(rig.session().world.relation(PLAYER, other).offer.is_none());
    }
}

#[test]
fn a_strike_on_us_raises_the_alarm() {
    let Some(mut rig) = Rig::new() else { return };
    rig.start(2, 60_000.);
    rig.pass(30.);
    crate::script::incoming(rig.session()).expect("a missile in the air");
    rig.frame(0.);
    // The plate is a warning, not a control; what matters is that it is up.
    let panes = rig.shell.interface();
    let shouted = panes
        .iter()
        .flatten()
        .any(|op| matches!(op, Op::Text { text, .. } if text.starts_with("INCOMING")));
    assert!(shouted, "no INCOMING plate");
}

#[test]
fn under_attack_goes_to_each_front_in_turn() {
    let Some(mut rig) = Rig::new() else { return };
    rig.start(2, 500.);
    let danger = &mut rig.session().danger;
    danger.invasions.clear();
    for x in [200., 440.] {
        danger
            .invasions
            .push(crate::game::danger::Invasion::at([x, 200.]));
    }
    rig.shell.camera_mut().unwrap().set_zoom(0.1);
    let mut seen = Vec::new();
    for _ in 0..3 {
        rig.shell.act(Action::NextDanger);
        seen.push(rig.shell.camera_mut().unwrap().focus()[0]);
    }
    assert!(seen[0] < seen[1], "{seen:?}");
    assert_eq!(seen[0], seen[2]);
}

#[test]
fn losing_focus_drops_a_drag() {
    let Some(mut rig) = Rig::new() else { return };
    rig.start(2, 500.);
    let home = rig.centre_of(PLAYER);
    rig.shell.camera_mut().unwrap().set_zoom(0.3);
    rig.shell.camera_mut().unwrap().look_at(home);
    rig.frame(0.);
    let watched = [home[0] + 3., home[1]];
    rig.shell.pointer_moved([700., 400.]);
    rig.shell.press();
    rig.shell.pointer_moved([760., 430.]);
    let dragged = rig.shell.screen_of(watched).unwrap();
    rig.shell.focus_lost();
    rig.shell.pointer_moved([900., 500.]);
    assert_eq!(rig.shell.screen_of(watched).unwrap(), dragged);
    rig.shell.release(false);
    assert_eq!(rig.shell.state.selection, Selection::None, "a click leaked");
}

#[test]
fn resizing_and_minimising_mid_match_keep_the_controls_usable() {
    let Some(mut rig) = Rig::new() else { return };
    rig.start(4, 500.);
    rig.pass(5.);
    for (size, dpi) in [([960, 680], 1.), ([1920, 1360], 2.), ([3840, 2160], 1.5)] {
        let (device, _) = rig.scene.gpu();
        let device = device.clone();
        // Minimised: the window reports no size, then comes back.
        rig.shell.resize(&device, [0, 0], dpi);
        rig.shell.resize(&device, size, dpi);
        rig.frame(0.25);
        let [w, h] = rig.shell.ui_size();
        assert!(w >= 960. && h >= 680., "{size:?} at {dpi} gives {w}x{h}");
        for hit in &rig.shell.hits {
            let r = hit.rect;
            assert!(
                r.x >= -1. && r.y >= -1. && r.x + r.w <= w + 1. && r.y + r.h <= h + 1.,
                "{size:?} at {dpi}: {:?} is off screen at {r:?}",
                hit.action
            );
        }
        rig.click_action(|a| a == Action::Speed(2));
        assert_eq!(rig.session().clock.speed, 2);
        rig.click_action(|a| a == Action::Speed(1));
    }
}

/// Everything a finished match could leave behind for the next one.
fn assert_clean(shell: &Shell) {
    assert!(shell.session.is_none() && shell.table.is_none() && shell.loading.is_none());
    let s = &shell.state;
    assert_eq!(s.screen, Screen::Start);
    assert!(s.confirm.is_none() && !s.menu && s.replay.is_none());
}

#[test]
fn two_matches_run_to_victory_and_defeat_and_return_to_the_start() {
    let Some(mut rig) = Rig::new() else { return };
    let mut cache = Vec::new();
    for (round, win) in [(0, true), (1, false), (2, true), (3, false)] {
        if win {
            let session = Session::with_start(map(2, 11), Difficulty::Easy, 500.);
            rig.lay_out(session);
            assert_eq!(rig.shell.state.selection, Selection::None);
            assert!(!rig.shell.state.watching && rig.shell.state.aim.is_none());
            assert_eq!(rig.shell.state.toast, None, "round {round}");
            rig.click_action(|a| a == Action::Begin);
            crate::script::play(rig.session(), 1500., false);
        } else {
            let session = Session::with_start(map(8, 11), Difficulty::Brutal, 500.);
            rig.lay_out(session);
            rig.click_action(|a| a == Action::Begin);
            // We stand idle with nothing committed until we are overrun.
            assert!(rig.session().order(Command::SetCommitment(1)).is_ok());
            for _ in 0..36_000 {
                rig.session().step();
                if rig.session().fallen_at.is_some() {
                    break;
                }
            }
        }
        rig.frame(0.);
        let session = rig.session();
        if win {
            assert_eq!(session.world.winner(), Some(PLAYER), "round {round}");
        } else {
            assert!(session.fallen_at.is_some(), "round {round}");
            rig.click_action(|a| a == Action::KeepWatching);
            assert!(rig.shell.state.watching);
            rig.shell.state.watching = false;
        }
        rig.click_action(|a| a == Action::Report);
        assert_eq!(rig.shell.state.screen, Screen::Report);
        replay_runs_and_scrubs(&mut rig);
        rig.click_action(|a| a == Action::Report);
        rig.click_action(|a| a == Action::ToStart);
        assert_clean(&rig.shell);
        cache.push(rig.shell.cache.len());
    }
    // Panels are reused from match to match, not piled up.
    assert!(cache[3] <= cache[1] + 12, "textures grow: {cache:?}");
}

fn replay_runs_and_scrubs(rig: &mut Rig) {
    rig.click_action(|a| a == Action::Replay);
    let at = |rig: &Rig| rig.shell.state.replay.as_ref().unwrap().at;
    let held = |rig: &Rig| rig.shell.state.replay.as_ref().unwrap().playback.at;
    assert_eq!(rig.shell.state.screen, Screen::Replay);
    for _ in 0..30 {
        rig.frame(0.1);
    }
    let played = at(rig);
    assert!(played > 1. && held(rig) == played as usize, "{played}");

    // Drag the scrub bar to near its end, then back to near its start.
    rig.frame(0.);
    let track = rig
        .shell
        .hits
        .iter()
        .find(|h| h.action == Action::Scrub)
        .unwrap()
        .rect;
    let along = |share: f32| [track.x + track.w * share, track.y + track.h * 0.5];
    rig.shell.pointer_moved(along(0.5));
    rig.shell.press();
    rig.shell.pointer_moved(along(0.9));
    rig.frame(0.1);
    let late = held(rig);
    rig.shell.pointer_moved(along(0.1));
    rig.shell.release(false);
    rig.frame(0.1);
    assert!(held(rig) < late, "scrubbing back did nothing");
    assert!(!rig.shell.state.replay.as_ref().unwrap().playing);

    // It plays on from there, and stops at the end.
    rig.click_action(|a| a == Action::ReplayPlay);
    rig.click_action(|a| a == Action::ReplayFast);
    for _ in 0..200 {
        rig.frame(0.25);
    }
    let replay = rig.shell.state.replay.as_ref().unwrap();
    let frames = rig
        .shell
        .session
        .as_ref()
        .unwrap()
        .recorder
        .as_ref()
        .unwrap();
    assert_eq!(replay.playback.at, frames.frames());
    assert!(!replay.playing);
}

#[test]
fn at_150_percent_a_staff_note_stands_at_the_side_and_takes_clicks() {
    let Some(mut rig) = Rig::new() else { return };
    rig.shell = Shell::new(SIZE, 1.5, options());
    let session = Session::with_start(map(4, 11), Difficulty::Easy, 500.);
    rig.lay_out(session);
    rig.shell.act(Action::Begin);
    rig.session().passive = true;
    rig.pass(3.);
    let done = Action::NoteDone(Note::Expansion);
    let hit = rig
        .shell
        .hits
        .iter()
        .find(|h| h.action == done)
        .expect("the note is open")
        .rect;
    let scale = rig.shell.scale();
    let centre = hit.centre();
    // At the left edge, clear of the middle where the seat is.
    assert!(centre[0] * scale < SIZE[0] as f32 / 3., "{centre:?}");
    rig.click(centre);
    assert!(rig.shell.state.notes.read(Note::Expansion));
}

/// A match with the longest files in it: a war both ways with a neighbour, a
/// silo of ours, every order to choose from. Returns that neighbour.
fn crowded() -> (Session, NationId) {
    let crowded_map = Map::generate(&MapConfig {
        width: 640,
        height: 400,
        nations: 22,
        seed: 1,
        setting: ui::Setup::default().setting,
    });
    let mut s = Session::with_start(crowded_map, Difficulty::Normal, 400_000.);
    s.order(Command::Begin).expect("begin");
    for _ in 0..900 {
        s.step();
    }
    s.passive = true;
    let seat = s.world.nation(PLAYER).expect("us").centre;
    let width = s.world.map().width;
    let seat = seat[1] as u32 * width + seat[0] as u32;
    // Vaults first: gold is capped by storage, and a silo is dear.
    use BuildingKind as K;
    for kind in [K::Bank, K::Bank, K::Bank, K::Outpost, K::Silo] {
        let built = (0..3_000).any(|_| {
            let done = s
                .world
                .placement_near(PLAYER, kind, seat, 80)
                .is_some_and(|cell| s.order(Command::Build { kind, cell }).is_ok());
            s.step();
            done
        });
        assert!(built, "no room or gold for a {kind:?}");
    }
    let them = (2..=s.world.nations().len() as u8)
        .find(|&n| salient_sim::check(&s.world, PLAYER, &Command::Attack { target: n }).is_ok())
        .expect("a neighbour");
    s.scripted.push((them, Command::Attack { target: PLAYER }));
    s.order(Command::Attack { target: them }).expect("attack");
    s.step();
    // Both reports, the longest a file can be.
    assert!(
        s.world.is_attacking(PLAYER, Target::Nation(them)),
        "our war"
    );
    assert!(s.world.is_attacking(them, Target::Nation(PLAYER)), "theirs");
    (s, them)
}

#[test]
fn every_order_in_a_long_file_is_within_reach_at_any_scale() {
    let (session, them) = crowded();
    let world = &session.world;
    let centre = world.nation(them).expect("them").centre;
    let cell = centre[1] as u32 * world.map().width + centre[0] as u32;
    let mine = |kind| {
        let b = world
            .buildings()
            .iter()
            .find(|b| b.owner == PLAYER && b.kind == kind);
        Selection::Building(b.expect("built").id)
    };
    let files = [
        Selection::Nation(them, cell),
        Selection::Nation(PLAYER, cell),
        mine(BuildingKind::Silo),
        mine(BuildingKind::Outpost),
        Selection::Ground(cell),
    ];
    let mut shell = Shell::new(SIZE, 1., options());
    shell.session = Some(session);
    shell.state.screen = Screen::Match;
    for screen in [[1920, 1080], [2560, 1440]] {
        for dpi in [1., 1.25, 1.5, 2.] {
            // The whole screen, and a window short of it by a taskbar.
            for trim in [0, 72] {
                for file in files {
                    let size = [screen[0], screen[1] - trim];
                    let mut shell_at = Shell::new(size, dpi, options());
                    std::mem::swap(&mut shell_at.session, &mut shell.session);
                    shell_at.state.screen = Screen::Match;
                    shell_at.state.selection = file;
                    shell_at.interface();
                    let [w, h] = shell_at.ui_size();
                    for hit in &shell_at.hits {
                        let r = hit.rect;
                        assert!(
                            r.x >= 0. && r.y >= 0. && r.x + r.w <= w && r.y + r.h <= h,
                            "{size:?} at {dpi}: {:?} lies outside {w}x{h}: {r:?}",
                            hit.action
                        );
                    }
                    if matches!(file, Selection::Nation(n, _) if n == them) {
                        // Call off, sail, alliance, ban, and all three strikes.
                        let wanted: [fn(Action) -> bool; 4] = [
                            |a| matches!(a, Action::Order(Command::CancelAttack { .. })),
                            |a| matches!(a, Action::Order(Command::Embargo { .. })),
                            |a| {
                                matches!(
                                    a,
                                    Action::Order(Command::Strike {
                                        kind: StrikeKind::Nuke,
                                        ..
                                    })
                                )
                            },
                            |a| matches!(a, Action::AskMirv(_)),
                        ];
                        for is in wanted {
                            let hit = shell_at
                                .hits
                                .iter()
                                .find(|hit| is(hit.action))
                                .unwrap_or_else(|| panic!("{size:?} at {dpi}: an order is gone"));
                            let top = Canvas::hit_at(&shell_at.hits, hit.rect.centre());
                            assert_eq!(
                                top.map(|t| t.action),
                                Some(hit.action),
                                "{size:?} at {dpi}: covered"
                            );
                        }
                    }
                    std::mem::swap(&mut shell_at.session, &mut shell.session);
                }
            }
        }
    }
}

#[test]
fn the_tenth_work_is_on_the_0_key_and_its_guns_are_heard_of() {
    let mut s = Session::with_start(
        Map::generate(&MapConfig {
            width: 640,
            height: 400,
            nations: 22,
            seed: 1,
            setting: ui::Setup::default().setting,
        }),
        Difficulty::Normal,
        400_000.,
    );
    s.order(Command::Begin).expect("begin");
    for _ in 0..900 {
        s.step();
    }
    let mut shell = playing();
    shell.session = Some(s);
    shell.interface();
    shell.key(KeyCode::Digit0);
    // In hand, or said to be too dear; either way the key reached it.
    let said = shell.state.toast.as_ref().map(|t| t.0.as_str());
    assert!(
        shell.state.aim == Some(Aim::Build(BuildingKind::FlakTower))
            || said.is_some_and(|t| t.starts_with("Flak Tower [key 0]")),
        "{said:?}"
    );

    let s = shell.session.as_mut().expect("a match");
    crate::script::flak(s).expect("a missile shot down");
    let burst = |l: &crate::game::feed::Line| l.text.starts_with("OUR FLAK BURST");
    assert!(s.feed.lines.iter().any(burst));
}

#[test]
fn staff_notes_are_put_away_by_click_and_can_be_turned_off() {
    let Some(mut rig) = Rig::new() else { return };
    rig.start(4, 500.);
    rig.pass(3.);
    assert_eq!(rig.shell.state.notes.current, Some(Note::Expansion));
    rig.click_action(|a| a == Action::NoteDone(Note::Expansion));
    assert!(rig.shell.state.notes.read(Note::Expansion));
    assert_ne!(rig.shell.state.notes.current, Some(Note::Expansion));

    let mut shell = Shell::new(SIZE, 1., options());
    shell.interface();
    let toggle = shell
        .hits
        .iter()
        .find(|h| h.action == Action::ToggleNotes)
        .expect("a switch on the opening order")
        .rect;
    shell.pointer_moved(toggle.centre());
    shell.press();
    shell.release(false);
    assert!(shell.state.notes.off);
}

#[test]
fn the_default_map_has_islands_to_tell_of() {
    let map = Map::generate(&MapConfig {
        width: 1280,
        height: 800,
        nations: 32,
        seed: 1944,
        setting: ui::Setup::default().setting,
    });
    let found = notes::islands(&map);
    assert!(found.len() > 2, "{}", found.len());
    assert!(found.iter().all(|&c| !map.terrain[c as usize].is_water()));
}

#[test]
fn the_wireless_set_in_the_menu_turns_the_sound_down_and_off() {
    let mut shell = playing();
    shell.act(Action::Menu);
    shell.interface();
    let press = |shell: &mut Shell, wanted: Action| {
        let hit = shell.hits.iter().rev().find(|h| h.action == wanted);
        let at = hit.expect("no such control on screen").rect.centre();
        let top = Canvas::hit_at(&shell.hits, at).map(|h| h.action);
        assert_eq!(top, Some(wanted), "something lies over it");
        shell.pointer_moved(at);
        shell.press();
        shell.release(false);
        shell.interface();
    };
    let full = shell.state.volumes;
    press(&mut shell, Action::Volume(sound::Channel::Alarms, -1));
    assert_eq!(shell.state.volumes.alarms, full.alarms - 1);
    press(&mut shell, Action::Volume(sound::Channel::Ambience, 1));
    assert_eq!(shell.state.volumes.ambience, full.ambience + 1);
    press(&mut shell, Action::Mute);
    assert!(shell.state.volumes.muted);
}

#[test]
fn the_table_is_silent_from_above_and_the_ground_speaks_close_in() {
    let Some(mut rig) = Rig::new() else { return };
    rig.start(4, 200.);
    let loudest = |rig: &mut Rig, zoom: f32| {
        let at = rig.session().world.nation(PLAYER).unwrap().centre;
        let camera = rig.shell.camera_mut().expect("a map");
        camera.set_zoom(zoom);
        camera.look_at(at);
        for _ in 0..180 {
            rig.frame(1. / 60.);
        }
        let layers = rig.shell.sound.frame().layers;
        layers.into_iter().fold(0f32, f32::max)
    };
    assert_eq!(loudest(&mut rig, 1.), 0.);
    assert!(loudest(&mut rig, 0.05) > 0.2);
    rig.shell.act(Action::Menu);
    assert_eq!(loudest(&mut rig, 0.05), 0., "stood down");
}
