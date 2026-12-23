use crate::editor::{Editor, Numeric};
use crate::gizmo::Tool;
use atomic::controller::Setting;
use atomic::equipment::Item;
use atomic::scene::{Kind, Material, Scene};
use atomos::renderer::{Alignment, ClipShape, Color, Font, FontParameters, Layer, Rounding};
use std::collections::{BTreeMap, HashSet};

const PANEL: u32 = 0x20232a;
const BAR: u32 = 0x191c22;
const LINE: u32 = 0x343941;
const FIELD: u32 = 0x15181d;
const INK: u32 = 0xe8e9ec;
const HINT: u32 = 0xa4adb9;
const AMBER: u32 = 0xffbd62;
const SHADOW: u32 = 0x101217;
const BUTTON: u32 = 0x30353d;
const HIGH: u32 = 0x515865;
const WARM: u32 = 0x43382b;
const ROW: f32 = 27.;
pub const PANEL_WIDTH: f32 = 278.;
mod models;
mod player;
mod viewer;

type Rect = [f32; 4];
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Viewer,
    Browse(crate::editor::viewer::Command),
    ImportModel,
    Role,
    Clip(i32),
    Restart,
    Scrub,
    Pause,
    ShowPlayer(bool),
    Slide(Setting),
    Tune(Setting),
    Defaults,
    Mode(Tool),
    Maps,
    Load(usize),
    Start,
    Save,
    Undo,
    Redo,
    Add,
    Duplicate,
    Delete,
    Focus,
    ToggleDoor,
    Collision,
    Surface,
    Field(usize),
    Select(usize),
    Expand(String),
    Cancel,
    Discard,
}

pub struct Layout {
    pub size: [f32; 2],
}
impl Layout {
    pub fn new(size: [f32; 2]) -> Self {
        Self { size }
    }
    pub fn viewport(&self) -> Rect {
        let [w, h] = self.size;
        let left = if w < 1150. { 192. } else { 226. };
        [
            left,
            52.,
            (w - left - PANEL_WIDTH).max(1.),
            (h - 82.).max(1.),
        ]
    }
    pub fn slider(&self) -> (f32, f32) {
        (self.size[0] - PANEL_WIDTH + 116., 59.)
    }
    pub fn inside(&self, p: (f32, f32)) -> bool {
        contains(self.viewport(), p)
    }
    fn visible_rows(&self) -> usize {
        ((self.size[1] - 144.) / ROW).max(0.) as usize
    }
}

fn contains([x, y, w, h]: Rect, (px, py): (f32, f32)) -> bool {
    px >= x && py >= y && px < x + w && py < y + h
}

#[derive(Default)]
pub struct Controls {
    hits: Vec<(Rect, Action)>,
    rows: Vec<(usize, Action)>,
}

impl Controls {
    pub fn hit(&self, pos: (f32, f32)) -> Option<Action> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| contains(*r, pos))
            .map(|(_, a)| a.clone())
    }
    pub fn max_scroll(&self, e: &Editor) -> usize {
        self.rows.len().saturating_sub(e.layout.visible_rows())
    }
    pub fn reveal(&self, e: &Editor, i: usize) -> usize {
        let Some(row) = self.rows.iter().position(|(_, a)| *a == Action::Select(i)) else {
            return 0;
        };
        let count = e.layout.visible_rows().max(1);
        e.scroll.clamp((row + 1).saturating_sub(count), row)
    }
    pub fn rebuild(&mut self, scene: &Scene, expanded: &HashSet<String>) {
        #[derive(Default)]
        struct Group<'a> {
            children: BTreeMap<&'a str, Group<'a>>,
            objects: Vec<usize>,
        }
        fn walk(
            g: &Group,
            prefix: &str,
            depth: usize,
            open: &HashSet<String>,
            rows: &mut Vec<(usize, Action)>,
        ) {
            for i in &g.objects {
                rows.push((depth, Action::Select(*i)));
            }
            for (name, child) in &g.children {
                let path = format!("{prefix}{name}");
                rows.push((depth, Action::Expand(path.clone())));
                if open.contains(&path) {
                    walk(child, &(path + "/"), depth + 1, open, rows);
                }
            }
        }
        let mut root = Group::default();
        for (i, obj) in scene.objects.iter().enumerate() {
            let mut group = &mut root;
            for part in obj.group.split('/') {
                group = group.children.entry(part).or_default();
            }
            group.objects.push(i);
        }
        self.rows.clear();
        walk(&root, "", 0, expanded, &mut self.rows);
    }
}

fn color(v: u32) -> Color {
    Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
fn rect(l: &Layer, [x, y, w, h]: Rect, tint: u32, r: f32) {
    l.draw_rectangle((x, y), (w, h), color(tint), Rounding::uniform(r));
}
fn text(l: &Layer, x: f32, y: f32, s: &str, tint: u32, size: f32) {
    l.draw_text(
        s,
        (x, y),
        color(tint),
        Alignment::TOP_LEFT,
        Font::Named("Segoe UI".into()),
        FontParameters::new(size),
    );
}
fn center(l: &Layer, [x, y, w, h]: Rect, s: &str, tint: u32) {
    l.draw_text(
        s,
        (x + w / 2., y + h / 2.),
        color(tint),
        Alignment::CENTER,
        Font::Named("Segoe UI Semibold".into()),
        FontParameters::new(13.),
    );
}
fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.into()
    } else {
        format!(
            "{}…",
            s.chars().take(n.saturating_sub(1)).collect::<String>()
        )
    }
}
fn inset(l: &Layer, [x, y, w, h]: Rect, tint: u32) {
    rect(l, [x, y + 1., w, h], 0x414753, 7.);
    rect(l, [x, y - 1., w, h], SHADOW, 7.);
    rect(l, [x + 2., y + 2., w - 3., h - 3.], tint, 6.);
}
struct Paint<'a> {
    active: Tool,
    l: &'a Layer,
    hits: Vec<(Rect, Action)>,
    mouse: (f32, f32),
}
impl Paint<'_> {
    fn button(&mut self, r: Rect, s: &str, action: Action) {
        let [x, y, w, h] = r;
        let l = self.l;
        let hot = contains(r, self.mouse);
        let primary = action == Action::Start;
        let active = matches!(action,Action::Mode(t) if t==self.active);
        rect(l, [x + 2., y + 3., w + 2., h + 2.], 0x16191f, 8.);
        rect(l, [x + 1., y + 2., w + 1., h], SHADOW, 7.);
        rect(
            l,
            [x - 1., y - 1., w + 1., h + 1.],
            if primary || active { 0xffdeae } else { HIGH },
            7.,
        );
        let fill = match (primary, hot) {
            (true, true) => 0xffcf8a,
            (true, false) => AMBER,
            (false, true) => 0x434a56,
            _ => BUTTON,
        };
        rect(l, r, if active { AMBER } else { fill }, 7.);
        if primary {
            l.draw_polygon(
                &[(x + 16., y + 9.), (x + 26., y + 15.), (x + 16., y + 21.)],
                color(FIELD),
            );
            center(l, [x + 17., y, w - 17., h], s, FIELD);
        } else {
            center(l, r, s, if active { FIELD } else { INK });
        }
        self.hits.push((r, action));
    }

    fn chrome(&mut self, e: &Editor) {
        use Action::*;
        let l = self.l;
        let [w, h] = e.layout.size;
        let left = e.area()[0];
        let right = w - PANEL_WIDTH;
        rect(l, [0., 0., w, 52.], BAR, 0.);
        rect(l, [0., 51., w, 1.], LINE, 0.);
        rect(l, [0., 52., left, h - 82.], PANEL, 0.);
        rect(l, [right, 52., PANEL_WIDTH, h - 82.], PANEL, 0.);
        rect(l, [0., h - 30., w, 30.], BAR, 0.);
        l.draw_polygon(
            &[(17., 35.), (27., 15.), (34., 15.), (24., 35.)],
            color(AMBER),
        );
        l.draw_polygon(&[(29., 35.), (35., 24.), (41., 35.)], color(AMBER));
        text(l, 51., 14., "ATOMIC", INK, 16.);
        text(l, 135., 16., "/", HINT, 13.);
        text(
            l,
            155.,
            16.,
            &format!("{}    ⌄", short(&e.doc.scene().name, 20)),
            INK,
            14.,
        );
        self.hits.push(([148., 7., 208., 38.], Maps));
        self.button([left + 17., 70., 88., 30.], "Move    W", Mode(Tool::Move));
        self.button(
            [left + 114., 70., 93., 30.],
            "Rotate    E",
            Mode(Tool::Rotate),
        );
        self.button(
            [left + 216., 70., 86., 30.],
            "Scale    R",
            Mode(Tool::Scale),
        );
        self.button(
            [((left + right) * 0.5 - 68.).round(), 11., 136., 30.],
            "Play here    F5",
            Start,
        );
        self.button([w - 412., 11., 102., 30.], "Import GLB", ImportModel);
        self.button([w - 302., 11., 60., 30.], "Undo", Undo);
        self.button([w - 235., 11., 60., 30.], "Redo", Redo);
        self.button([w - 168., 11., 69., 30.], "+   Box", Add);
        self.button([w - 92., 11., 77., 30.], "Save", Save);
        for x in [left - 1., right] {
            rect(l, [x, 52., 1., h - 82.], LINE, 0.);
        }
        text(l, 17., 68., "Hierarchy", INK, 15.);
        rect(l, [0., 103., left, 1.], LINE, 0.);
        self.tabs(e);
        self.button([left - 103., 63., 88., 29.], "Viewer   V", Viewer);
        text(l, 16., h - 24., "Editor", AMBER, 13.);
        let tip = if w >= 1110. {
            "Right drag   Fly      WASD   Move      Q / E   Height      Ctrl + click   Place      Shift + click   Play at point"
        } else {
            "Right drag   Fly      WASD   Move      Shift + click   Play at point"
        };
        let message = if e.drag.is_some() {
            "Release to apply      Esc   Cancel drag"
        } else if !e.message.is_empty() {
            e.message.as_str()
        } else if e.number.is_some() {
            "Type a value      Enter   Apply      Esc   Cancel"
        } else if e.player_tab {
            "Drag a slider   •   Click a value to type   •   F4   Player settings during play"
        } else {
            tip
        };
        text(
            l,
            left + 12.,
            h - 24.,
            &short(message, ((w - left - 170.) / 6.6) as usize),
            if e.message.is_empty() { HINT } else { AMBER },
            13.,
        );
        text(
            l,
            w - 110.,
            h - 24.,
            if e.doc.dirty() { "Unsaved" } else { "Saved" },
            if e.doc.dirty() { AMBER } else { HINT },
            13.,
        );
    }

    fn hierarchy(&mut self, e: &Editor) {
        let l = self.l;
        let left = e.area()[0];
        let visible = e.layout.visible_rows();
        let scroll = e.scroll.min(e.controls.max_scroll(e));
        let clip = ClipShape::Rectangle {
            top_left: (0., 104.),
            size: (left - 3., e.layout.size[1] - 134.),
            rounding: Rounding::NONE,
        };
        l.with_clip(clip, |l| {
            for (row, (depth, action)) in e
                .controls
                .rows
                .iter()
                .skip(scroll)
                .take(visible)
                .enumerate()
            {
                let y = 114. + row as f32 * ROW;
                let x = 17. + (*depth).min(5) as f32 * 16.;
                let r = [7., y, left - 15., 26.];
                let selected = matches!(action,Action::Select(i) if Some(*i)==e.selected);
                if selected {
                    inset(l, r, WARM);
                    rect(l, [10., y + 6., 3., 15.], AMBER, 1.);
                } else if contains(r, self.mouse) {
                    rect(l, r, BUTTON, 5.);
                }
                let (mark, label) = match action {
                    Action::Expand(path) => (
                        if e.expanded.contains(path) {
                            "⌄"
                        } else {
                            "›"
                        },
                        path.rsplit('/').next().unwrap(),
                    ),
                    Action::Select(i) => ("◇", e.doc.scene().objects[*i].name.as_str()),
                    _ => unreachable!(),
                };
                text(
                    l,
                    x + 2.,
                    y + 3.,
                    mark,
                    if selected { AMBER } else { HINT },
                    14.,
                );
                text(
                    l,
                    x + 21.,
                    y + 4.,
                    &short(label, ((left - x - 33.) / 7.) as usize),
                    if selected { AMBER } else { INK },
                    13.,
                );
                self.hits.push((r, action.clone()));
            }
        })
        .unwrap();
        if e.controls.rows.len() > visible {
            let max_h = visible as f32 * ROW;
            let grip = (max_h * visible as f32 / e.controls.rows.len() as f32).max(18.);
            let offset = (max_h - grip) * scroll as f32 / e.controls.max_scroll(e) as f32;
            rect(l, [left - 5., 114. + offset, 3., grip], HIGH, 1.);
        }
    }

    fn inspector(&mut self, e: &Editor) {
        use Action::*;
        let l = self.l;
        let x = e.layout.size[0] - 259.;
        let Some(o) = e.object() else {
            text(l, x, 125., "Select an object to inspect it.", HINT, 13.);
            return;
        };

        text(l, x, 121., &short(&o.name, 22), INK, 19.);
        text(l, x, 153., &short(&o.id, 30), HINT, 13.);
        if let Some(link) = &o.model {
            self.button(
                [x, 188., 132., 30.],
                if link.is_body() {
                    "Player body   ›"
                } else if link.first_person {
                    "First person   ›"
                } else {
                    "World   ›"
                },
                Role,
            );
            if let Some(asset) = &link.asset {
                text(
                    l,
                    x + 150.,
                    194.,
                    &format!("{} joints", asset.joint_count),
                    HINT,
                    13.,
                );
            }
        } else {
            self.button([x, 188., 104., 30.], "Focus     F", Focus);
            if o.kind == Kind::Door {
                self.button(
                    [x + 111., 188., 129., 30.],
                    if o.open {
                        "Close door    O"
                    } else {
                        "Open door    O"
                    },
                    ToggleDoor,
                );
            } else {
                text(
                    l,
                    x + 125.,
                    194.,
                    if o.kind == Kind::Box { "Box" } else { "Spruce" },
                    HINT,
                    13.,
                );
            }
        }
        for y in [240., 445., 593.] {
            rect(l, [x, y, 240., 1.], LINE, 0.);
        }
        text(l, x, 245., "TRANSFORM", HINT, 11.);
        text(l, x + 215., 245., "m", HINT, 12.);
        let fields = if o.model.as_ref().is_some_and(|m| m.is_body()) {
            ["Root offset", "Rotation (°)", "Scale"]
        } else if o.first_person() {
            ["Camera offset", "Rotation (°)", "Scale"]
        } else {
            ["Position", "Rotation (°)", "Size"]
        };
        for (row, label) in fields.iter().enumerate() {
            let y = 271. + 59. * row as f32;
            text(l, x, y, label, INK, 13.);
            for (column, axis) in ["X", "Y", "Z"].iter().enumerate() {
                let field = [0, 6, 3][row] + column;
                let left = x + 82. * column as f32;
                let r = [left, y + 24., 77., 30.];
                let edit = e
                    .number
                    .as_ref()
                    .filter(|n| n.field == Numeric::Transform(field));
                let value =
                    edit.map_or_else(|| format!("{:.2}", e.value(field)), |n| n.text.clone());
                inset(l, r, if edit.is_some() { WARM } else { BAR });
                text(
                    l,
                    left + 7.,
                    y + 30.,
                    axis,
                    if edit.is_some() || contains(r, self.mouse) {
                        AMBER
                    } else {
                        HINT
                    },
                    12.,
                );
                let trimmed = if value.len() > 8 {
                    &value[value.len() - 8..]
                } else {
                    &value
                };
                text(
                    l,
                    left + 21.,
                    y + 30.,
                    trimmed,
                    if edit.is_some() { AMBER } else { INK },
                    if trimmed.len() > 6 { 11. } else { 13. },
                );
                self.hits.push((r, Field(field)));
            }
        }
        if let Some(link) = &o.model {
            self.model_panel(e, link, x, o.solid);
            return;
        }
        text(l, x, 466., "SURFACE", HINT, 11.);
        let surface = [x, 494., 240., 32.];
        inset(
            l,
            surface,
            if contains(surface, self.mouse) {
                BUTTON
            } else {
                BAR
            },
        );
        let (swatch, name) = match o.material {
            Material::Plaster => (0xc5b59a, "Faded plaster"),
            Material::Concrete => (0x8c8983, "Concrete"),
            Material::Enamel => (0x437368, "Green enamel"),
            Material::Snow => (0xdce3e9, "Snow"),
            Material::Glass => (0x435663, "Window glass"),
            Material::Asphalt => (0x6f7276, "Asphalt"),
            Material::Tile => (0xaea18e, "Tile"),
            Material::Steel => (0x3f464b, "Steel"),
            Material::Wood => (0x9e6d49, "Wood"),
            Material::Brick => (0x95593d, "Brick"),
            Material::Orange => (0xdd6e35, "Signal orange"),
            Material::Grid => (0x9b9fa3, "Metre grid"),
            Material::Stripe => (0xf2eed7, "Lane paint"),
            Material::Pine => (0x24413a, "Pine"),
        };
        rect(l, [x + 10., 502., 16., 16.], swatch, 2.);
        text(l, x + 36., 501., name, INK, 13.);
        text(l, x + 219., 498., "›", HINT, 17.);
        self.hits.push((surface, Surface));
        text(l, x, 546., "Collision", INK, 13.);
        let r = [x, 539., 240., 30.];
        text(
            l,
            x + 186.,
            546.,
            if o.solid { "Solid" } else { "Off" },
            if contains(r, self.mouse) { AMBER } else { HINT },
            13.,
        );
        self.hits.push((r, Collision));
        self.button([x, 608., 116., 30.], "Duplicate", Duplicate);
        self.button([x + 124., 608., 116., 30.], "Delete", Delete);
    }
}

pub fn draw(e: &mut Editor, l: &Layer) {
    l.clear();
    let mut p = Paint {
        l,
        hits: vec![],
        mouse: e.cursor,
        active: e.tool,
    };
    let [w, h] = e.layout.size;
    if let Some(viewer) = &e.viewer {
        p.viewer(e, viewer);
    } else if let Some(play) = &e.play {
        if e.captured && !e.play_panel {
            let mut x = w - 312.;
            rect(l, [x, 16., 296., 34.], BAR, 7.);
            for (slot, label, width) in [
                (Some(Item::Crowbar), "1   Crowbar", 94.),
                (Some(Item::Pistol), "2   Compact pistol", 124.),
                (None, "0   Empty", 78.),
            ] {
                let ink = if play.equipped() == slot { AMBER } else { HINT };
                center(l, [x, 16., width, 34.], label, ink);
                x += width;
            }
        }
        if e.debug {
            let player = &play.player;
            let state = if !player.grounded() {
                "Airborne"
            } else if player.crouching() {
                "Crouch"
            } else if player.sprinting() {
                "Sprint"
            } else if player.speed() > 0.01 {
                "Walk"
            } else {
                "Idle"
            };
            let info = format!(
                "{}     {:.2} m/s     Y  {:.2} m     Body  {:.2} m     Roll  {:+.1}°",
                state,
                player.speed(),
                player.feet[1],
                player.height(),
                player.camera().roll.to_degrees()
            );
            rect(l, [16., 16., 396., 34.], BAR, 7.);
            text(l, 30., 24., &info, INK, 13.);
        }
        l.draw_circle((w / 2., h / 2.), 3., color(SHADOW));
        l.draw_circle((w / 2., h / 2.), 1.8, color(INK));
        let hint = if e.play_panel {
            p.player(e);
            if !e.message.is_empty() {
                e.message.as_str()
            } else if e.number.is_some() {
                "Enter   Apply      Esc   Cancel"
            } else {
                "WASD   Move     F4   Return to play"
            }
        } else if !e.captured {
            "Click to resume    •    Esc to stop"
        } else if !e.message.is_empty() {
            &e.message
        } else if let Some(i) = play.door() {
            if play.scene.objects[i].open {
                "F    Close door"
            } else {
                "F    Open door"
            }
        } else {
            "F3   Stats     F4   Player     R   Reset     Esc   Stop"
        };
        let r = [w / 2. - 166., h - 60., 332., 30.];
        rect(l, r, BAR, 7.);
        center(l, r, hint, INK);
    } else {
        if let Some(g) = e.handles() {
            let [x, y, w, h] = e.area();
            l.with_clip(
                ClipShape::Rectangle {
                    top_left: (x, y),
                    size: (w, h),
                    rounding: Rounding::NONE,
                },
                |l| g.draw(l, e.cursor, e.drag.as_ref()),
            )
            .unwrap();
        }
        p.chrome(e);
        p.hierarchy(e);
        if e.player_tab {
            p.player(e);
        } else {
            p.inspector(e);
        }
        if e.map_menu {
            p.hits.clear();
            rect(l, [145., 46., 190., 93.], BAR, 8.);
            for (i, (name, _)) in crate::MAPS.iter().enumerate() {
                p.button(
                    [154., 55. + i as f32 * 40., 171., 30.],
                    name,
                    Action::Load(i),
                );
            }
        }
    }
    if e.closing {
        l.draw_rectangle((0., 0.), (w, h), Color::rgba(0, 0, 0, 160), Rounding::NONE);
        p.hits.clear();
        let (x, y) = (w * 0.5 - 211., h * 0.5 - 76.);
        rect(l, [x, y, 422., 152.], PANEL, 12.);
        text(
            l,
            x + 22.,
            y + 18.,
            "Save changes before closing?",
            INK,
            18.,
        );
        text(l, x + 22., y + 53., &short(&e.message, 54), AMBER, 12.);
        for (i, (s, a)) in [
            ("Cancel", Action::Cancel),
            ("Discard", Action::Discard),
            ("Save", Action::Save),
        ]
        .into_iter()
        .enumerate()
        {
            p.button([x + 22. + i as f32 * 130., y + 97., 116., 31.], s, a);
        }
    }
    e.controls.hits = p.hits;
}
