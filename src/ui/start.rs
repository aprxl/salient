//! The opening order: a file on the bare table.

use super::{
    Action, Interface, SIZES, View,
    canvas::{Align, Canvas, Rect, rgba},
    fonts::Face,
    icons,
    kit::materials::{BRASS, Edge, INK, PAPER, RED, Sheet},
    widgets::{self, Label, Style, button, choice},
};
use crate::game::DIFFICULTIES;
use salient_sim::{BuildingKind, map::Setting};

/// Counters and pins left lying about.
fn clutter(c: &mut Canvas, folder: Rect) {
    let [w, h] = c.size;
    let pieces = [
        (BuildingKind::City, -110., 90., [176, 48, 36]),
        (BuildingKind::Factory, -160., 190., [214, 196, 150]),
        (BuildingKind::Port, -96., 420., [70, 96, 140]),
        (BuildingKind::Silo, 58., 150., [214, 196, 150]),
        (BuildingKind::Outpost, 120., 330., [92, 108, 74]),
        (BuildingKind::Base, 70., 470., [176, 48, 36]),
    ];
    for (i, (kind, dx, dy, face)) in pieces.into_iter().enumerate() {
        let x = if dx < 0. {
            folder.x + dx
        } else {
            folder.x + folder.w + dx
        };
        let y = folder.y + dy;
        if x < 8. || x + 60. > w || y + 60. > h {
            continue;
        }
        let r = Rect::new(x, y, 52., 52.);
        c.counter(r, face, false, 90 + i as u32);
        let ink = if face[0] > 200 { INK } else { PAPER };
        icons::building(c, kind, r.centre(), 32., rgba(ink, 255));
    }
}

/// The three interface sizes, in a row under their heading.
pub(super) fn interface_sizes(c: &mut Canvas, r: Rect, chosen: Interface) {
    c.stencil(
        "INTERFACE SIZE",
        [r.x + r.w * 0.5, r.y - 3.],
        12.,
        rgba(INK, 255),
        Align::Centre,
    );
    let w = (r.w - 8.) / 3.;
    for (i, (size, name)) in Interface::ALL.into_iter().enumerate() {
        let b = Rect::new(r.x + i as f32 * (w + 4.), r.y + r.h - 22., w, 22.);
        let over = c.place(b, Action::InterfaceSize(size), None, None);
        let on = size == chosen;
        c.fill(
            b,
            if on {
                rgba(RED, 235)
            } else {
                [255, 248, 222, if over { 220 } else { 110 }]
            },
        );
        c.frame(b, 1.4, rgba(INK, 210));
        c.figure(
            name,
            [b.x + w * 0.5, b.y + 4.],
            11.5,
            if on { PAPER } else { INK },
            Align::Centre,
        );
    }
}

pub fn draw(view: &View, c: &mut Canvas) {
    c.table();
    let setup = &view.state.setup;
    let [sw, sh] = c.size;
    let folder = Rect::new((sw - 640.) * 0.5, (sh - 632.) * 0.5 + 4., 640., 626.);
    clutter(c, folder);
    c.paper(folder, Sheet::Manila, Edge::Punched, 101);
    let page = Rect::new(
        folder.x + 34.,
        folder.y + 104.,
        folder.w - 58.,
        folder.h - 122.,
    );
    c.paper(page, Sheet::Plain, Edge::Cut, 102);

    let plate = Rect::new(folder.x + 120., folder.y - 4., folder.w - 240., 96.);
    c.brass(plate, true, 103);
    let enamel = plate.inset(8.);
    c.fill(enamel, rgba([38, 56, 46], 255));
    c.frame(enamel.inset(3.), 1.5, rgba(BRASS, 255));
    c.stencil(
        "SALIENT",
        [plate.x + plate.w * 0.5, plate.y + 4.],
        62.,
        rgba([244, 234, 204], 255),
        Align::Centre,
    );

    let x = page.x + 26.;
    let mut y = page.y + 16.;
    c.text(
        "OPERATION ORDER",
        [x, y],
        Face::Worn,
        22.,
        rgba(INK, 255),
        Align::Left,
    );
    c.fill(Rect::new(x, y + 30., page.w - 52., 2.), rgba(INK, 200));
    y += 46.;
    let label = |c: &mut Canvas, text: &str, y: f32| {
        c.stencil(text, [x, y + 5.], 16., rgba(INK, 255), Align::Left);
    };
    let field = x + 150.;
    let column = 128.;

    label(c, "THEATRE", y);
    for (i, (setting, name)) in [
        (Setting::Taiga, "Taiga"),
        (Setting::Desert, "Desert"),
        (Setting::Tundra, "Tundra"),
    ]
    .into_iter()
    .enumerate()
    {
        choice(
            c,
            Rect::new(field + i as f32 * column, y, column - 12., 36.),
            name,
            setup.setting == setting,
            i as u32,
            Action::Theatre(setting),
        );
    }
    y += 52.;
    label(c, "EXTENT", y);
    for (i, (name, cells, _)) in SIZES.iter().enumerate() {
        let r = Rect::new(field + i as f32 * column, y, column - 12., 36.);
        choice(c, r, name, setup.size == i, 3 + i as u32, Action::Size(i));
        c.text(
            format!("{}x{}", cells[0], cells[1]),
            [r.x + r.w * 0.5, y + 36.],
            Face::Figures,
            11.,
            rgba([66, 48, 32], 255),
            Align::Centre,
        );
    }
    y += 62.;
    label(c, "NATIONS", y);
    for (i, (text, by)) in [("-", -1), ("+", 1)].into_iter().enumerate() {
        let r = Rect::new(field + i as f32 * 120. + 4., y + 3., 36., 30.);
        let over = c.hit(r, Action::Nations(by));
        c.fill(r, [255, 248, 222, if over { 200 } else { 90 }]);
        c.frame(r, 1.6, rgba(INK, 210));
        c.figure(text, [r.x + 18., r.y + 3.], 19., INK, Align::Centre);
    }
    c.figure(
        setup.nations.to_string(),
        [field + 82., y + 4.],
        24.,
        INK,
        Align::Centre,
    );
    c.typed(
        "ourselves included",
        [field + 176., y + 11.],
        12.,
        [66, 48, 32],
    );
    y += 52.;
    label(c, "OPPOSITION", y);
    let narrow = 3. * column / DIFFICULTIES.len() as f32;
    for (i, (level, name)) in DIFFICULTIES.into_iter().enumerate() {
        choice(
            c,
            Rect::new(field + i as f32 * narrow, y, narrow - 4., 36.),
            name,
            setup.difficulty == level,
            7 + i as u32,
            Action::Level(level),
        );
    }
    y += 52.;
    label(c, "MAP NUMBER", y);
    let box_ = Rect::new(field + 4., y + 2., 214., 32.);
    c.place(
        box_,
        Action::SeedField,
        Some("Click, then type a number. The same number draws the same map.".into()),
        None,
    );
    c.fill(
        box_,
        [255, 250, 230, if setup.typing_seed { 200 } else { 70 }],
    );
    c.fill(
        Rect::new(box_.x, box_.y + box_.h - 2., box_.w, 2.),
        rgba(INK, 220),
    );
    if setup.typing_seed {
        c.frame(box_, 1.5, rgba(RED, 220));
    }
    let caret = if setup.typing_seed && ((view.state.time * 2.) as u32).is_multiple_of(2) {
        "_"
    } else {
        ""
    };
    c.worn(
        format!("{}{caret}", setup.seed),
        [box_.x + 8., box_.y + 5.],
        18.,
        INK,
    );
    button(
        c,
        Rect::new(box_.x + box_.w + 12., y + 3., 130., 30.),
        Style::Plain,
        Label {
            text: "DRAW LOTS",
            ..Label::default()
        },
        Action::SeedRandom,
    );
    y += 52.;
    // The ground the number stands for.
    let sketch = Rect::new(x, y, 230., 144.);
    c.fill(sketch, rgba([206, 190, 150], 255));
    match view.sketch {
        Some(pixels) => c.picture(sketch.inset(4.), pixels.clone()),
        None => c.text(
            "Surveying...",
            sketch.centre(),
            Face::Worn,
            14.,
            rgba([66, 48, 32], 255),
            Align::Centre,
        ),
    }
    c.frame(sketch, 1.5, rgba(INK, 220));
    let side = Rect::new(x + 248., y, page.w - 52. - 248., 144.);
    button(
        c,
        Rect::new(side.x, side.y + 30., side.w, 54.),
        Style::Primary,
        Label {
            text: "DRAW UP THE MAP",
            ..Label::default()
        },
        Action::Draw,
    );
    c.figure(
        "or press Enter",
        [side.x + side.w * 0.5, side.y + 90.],
        11.,
        [66, 48, 32],
        Align::Centre,
    );
    c.worn(
        "Survey sketch of the ground.",
        [side.x, side.y],
        13.,
        [66, 48, 32],
    );
    c.worn(
        "Burn after reading.",
        [side.x, side.y + 122.],
        13.,
        [66, 48, 32],
    );
    c.stamp(
        "SECRET",
        [page.x + page.w - 76., page.y + 34.],
        24.,
        RED,
        -0.16,
        215,
    );
    let sized = Rect::new(
        6.,
        sh - 52. - (widgets::VOLUMES_NARROW + 20.) - 60.,
        150.,
        52.,
    );
    c.paper(sized, Sheet::Plain, Edge::Cut, 106);
    interface_sizes(c, sized.inset(8.), view.state.interface);
    let set = Rect::new(
        6.,
        sh - 52. - (widgets::VOLUMES_NARROW + 20.),
        150.,
        widgets::VOLUMES_NARROW + 20.,
    );
    c.paper(set, Sheet::Plain, Edge::Cut, 105);
    widgets::volumes(c, set.inset(10.), &view.state.volumes, false);
    c.paper(
        Rect::new(6., sh - 44., 150., 36.),
        Sheet::Plain,
        Edge::Cut,
        104,
    );
    button(
        c,
        Rect::new(10., sh - 40., 142., 28.),
        Style::Plain,
        Label {
            text: if view.state.notes.off {
                "NOTES: OFF"
            } else {
                "NOTES: ON"
            },
            note: Some("Short advice from the staff as things first come up.".into()),
            ..Label::default()
        },
        Action::ToggleNotes,
    );
    button(
        c,
        Rect::new(sw - 118., sh - 44., 104., 30.),
        Style::Danger,
        widgets::Label {
            text: "QUIT",
            ..Label::default()
        },
        Action::Quit,
    );
}

pub fn loading(view: &View, c: &mut Canvas) {
    c.table();
    let [w, h] = c.size;
    let r = Rect::new(w * 0.5 - 220., h * 0.5 - 80., 440., 160.);
    c.paper(r, Sheet::Graph, Edge::Torn, 111);
    c.stencil(
        "DRAWING THE MAP",
        [w * 0.5, r.y + 30.],
        32.,
        rgba(INK, 255),
        Align::Centre,
    );
    let dots = ".".repeat((view.state.time * 3.) as usize % 4);
    c.text(
        format!(
            "Survey section at work, sheet {}{dots}",
            view.state.setup.seed
        ),
        [w * 0.5, r.y + 92.],
        Face::Worn,
        15.,
        rgba(INK, 255),
        Align::Centre,
    );
}
