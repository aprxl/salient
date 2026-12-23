//! The interface: what the player sees around the map and what their mouse and
//! keys mean. Screens are pure functions of the game's state that fill a
//! [`canvas::Canvas`]. Coordinates are interface units.

pub mod canvas;
mod danger;
mod dossier;
mod end;
mod field;
pub mod fonts;
mod ground;
mod hud;
mod icons;
pub mod input;
pub mod kit;
mod labels;
pub mod minimap;
pub mod notes;
mod start;
mod widgets;

use crate::{
    camera::GameCamera,
    game::{Difficulty, Session, adapter::Selection, replay::Playback},
    render::Heightfield,
    sound::{Channel, Volumes},
};
use atomos::renderer::Pixels;
use canvas::Canvas;
use salient_sim::{BuildingKind, Command, NationId, StrikeKind, map::Setting};

/// Map sizes offered: name, cells and the nations they are made for.
pub const SIZES: [(&str, [u32; 2], usize); 3] = [
    ("Small", [640, 400], 12),
    ("Medium", [960, 600], 22),
    ("Large", [1280, 800], 32),
];
pub const MAX_NATIONS: usize = salient_sim::MAX_NATIONS;

/// How much larger than the display's own scale the interface is drawn, for a
/// window of `logical` size.
pub fn zoom_for(logical: [f32; 2]) -> f32 {
    (logical[0] / 1360.).min(logical[1] / 800.).clamp(1., 1.75)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Start,
    /// The map is being drawn up.
    Loading,
    /// Looking over the new map and choosing where to start.
    Ground,
    Match,
    /// The closing report.
    Report,
    Replay,
}

/// The choices on the start screen.
#[derive(Clone, Debug)]
pub struct Setup {
    pub setting: Setting,
    pub size: usize,
    pub nations: usize,
    pub difficulty: Difficulty,
    /// Digits of the map number.
    pub seed: String,
    pub typing_seed: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            setting: Setting::Taiga,
            size: 2,
            nations: SIZES[2].2,
            difficulty: Difficulty::Normal,
            seed: "1944".into(),
            typing_seed: false,
        }
    }
}

impl Setup {
    pub fn seed_number(&self) -> u64 {
        self.seed.parse().unwrap_or(0)
    }
}

/// Something waiting for the next click on the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aim {
    Build(BuildingKind),
    Strike(StrikeKind),
    March(u32),
}

/// A question the player must answer before an order goes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirm {
    /// The order turns on an ally.
    Betray(Command, NationId),
    /// The all-in strike, at this cell.
    Mirv(u32),
    /// The order starts a war with this nation.
    War(Command, NationId),
}

pub struct Replaying {
    pub playback: Playback,
    /// Frames, fractional while playing.
    pub at: f32,
    pub playing: bool,
    /// The table does not show this moment yet.
    pub redraw: bool,
    pub fast: bool,
}

/// Everything the screens show that is not the match itself.
pub struct State {
    pub screen: Screen,
    pub setup: Setup,
    pub selection: Selection,
    pub aim: Option<Aim>,
    pub confirm: Option<Confirm>,
    pub menu: bool,
    /// Carrying on as an onlooker after defeat.
    pub watching: bool,
    pub notes: notes::Notes,
    pub volumes: Volumes,
    /// A short message and when it was raised.
    pub toast: Option<(String, f32)>,
    pub replay: Option<Replaying>,
    /// Seconds since the program started.
    pub time: f32,
    /// Which danger the UNDER ATTACK plate goes to next.
    pub danger_next: usize,
}

impl Default for State {
    fn default() -> Self {
        Self {
            screen: Screen::Start,
            setup: Setup::default(),
            selection: Selection::None,
            aim: None,
            confirm: None,
            menu: false,
            watching: false,
            notes: notes::Notes::default(),
            volumes: Volumes::default(),
            toast: None,
            replay: None,
            time: 0.,
            danger_next: 0,
        }
    }
}

/// What a click or key asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Theatre(Setting),
    Size(usize),
    Nations(i32),
    Level(Difficulty),
    SeedField,
    SeedRandom,
    /// Generate the map and go to it.
    Draw,
    AnotherMap,
    ToStart,
    Begin,
    Speed(u32),
    Aim(Aim),
    CancelAim,
    Order(Command),
    AskMirv(u32),
    Answer(bool),
    Select(Selection),
    /// Select a nation and look at it.
    Goto(NationId),
    /// Look at a place on the map.
    GotoCell(u32),
    /// Look at the next place we are in danger.
    NextDanger,
    /// Something that only explains itself when pointed at.
    Explain,
    ClosePanel,
    /// Pick out a tank or warship of ours and look at it.
    GotoUnit(u32),
    /// Dragged: the commitment lever.
    Lever,
    NoteDone(notes::Note),
    /// Open a staff note folded out of the way.
    NoteOpen(notes::Note),
    /// Staff notes on or off.
    ToggleNotes,
    /// Turn one of the volumes up or down a step.
    Volume(Channel, i8),
    Mute,
    /// Dragged: the minimap.
    Chart,
    /// Dragged: the replay's timeline.
    Scrub,
    Menu,
    Resume,
    Quit,
    KeepWatching,
    Report,
    Replay,
    ReplayPlay,
    ReplayFast,
}

/// What a screen may look at.
pub struct View<'a> {
    pub state: &'a State,
    pub session: Option<&'a Session>,
    pub map: Option<(&'a GameCamera, &'a Heightfield)>,
    /// Where each tank and warship model was last drawn, in map cells.
    pub spots: &'a [(u32, [f32; 2])],
    /// The minimap as last drawn.
    pub chart: Option<&'a Pixels>,
    /// The map the start screen's settings stand for.
    pub sketch: Option<&'a Pixels>,
}

pub use field::{cluster_words, orders as orders_unit};
pub use hud::{lever_value, site};
pub use widgets::brief;

/// The commitment lever's block, which also takes the wheel.
pub fn layout_for(size: [f32; 2], session: Option<&Session>) -> Option<canvas::Rect> {
    session.map(|s| hud::Layout::new(size, s.world.nations().len()).lever)
}

/// Lay out the current screen.
pub fn build(view: &View, canvas: &mut Canvas) {
    let state = view.state;
    match (state.screen, view.session) {
        (Screen::Start, _) => start::draw(view, canvas),
        (Screen::Loading, _) => start::loading(view, canvas),
        (Screen::Ground, Some(session)) => ground::draw(view, session, canvas),
        (Screen::Match, Some(session)) => {
            labels::draw(view, session, canvas);
            hud::draw(view, session, canvas);
            end::verdict(view, session, canvas);
        }
        (Screen::Report, Some(session)) => {
            canvas.veil(110);
            end::report(session, canvas);
        }
        (Screen::Replay, Some(session)) => {
            labels::draw(view, session, canvas);
            end::replay(view, session, canvas);
        }
        _ => {}
    }
    canvas.finish();
}
