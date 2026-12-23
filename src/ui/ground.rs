//! The new map laid out: choosing where our flag goes.

use super::{
    Action, SIZES, View,
    canvas::{Align, Canvas, Rect, rgba},
    hud::swatch,
    kit::materials::{Edge, INK, RED, Sheet},
    labels,
    widgets::{Label, Style, button},
};
use crate::game::{DIFFICULTIES, PLAYER, Session};

pub fn draw(view: &View, session: &Session, c: &mut Canvas) {
    labels::draw(view, session, c);
    let world = &session.world;
    let map = world.map();
    // A strip across the head of the table, so that no pole lies under it.
    let r = Rect::new(12., 8., c.size[0] - 24., 62.);
    c.paper(r, Sheet::Plain, Edge::Cut, 121);
    c.stencil(
        "OPERATION MAP",
        [r.x + 16., r.y + 6.],
        22.,
        rgba(INK, 255),
        Align::Left,
    );
    let size = SIZES
        .iter()
        .find(|s| s.1 == [map.width, map.height])
        .map_or("Special", |s| s.0);
    let level = DIFFICULTIES
        .iter()
        .find(|d| d.0 == session.difficulty)
        .map_or("", |d| d.1);
    c.typed(
        format!(
            "Sheet {} \u{2022} {:?} \u{2022} {size} \u{2022} {level}",
            map.seed, map.setting
        ),
        [r.x + 16., r.y + 37.],
        12.,
        INK,
    );
    let x = r.x + 330.;
    if let Some(me) = world.nation(PLAYER) {
        swatch(c, [x, r.y + 13.], 14., PLAYER);
        c.worn(
            format!("We are {}", me.name),
            [x + 22., r.y + 11.],
            15.,
            INK,
        );
    }
    c.worn(
        "Click a pole to plant our flag there.",
        [x, r.y + 35.],
        12.,
        RED,
    );
    let right = r.x + r.w - 12.;
    button(
        c,
        Rect::new(right - 116., r.y + 12., 116., 38.),
        Style::Primary,
        Label {
            text: "BEGIN",
            ..Label::default()
        },
        Action::Begin,
    );
    button(
        c,
        Rect::new(right - 238., r.y + 17., 114., 28.),
        Style::Plain,
        Label {
            text: "NEW MAP",
            key: "R",
            ..Label::default()
        },
        Action::AnotherMap,
    );
    button(
        c,
        Rect::new(right - 318., r.y + 17., 72., 28.),
        Style::Plain,
        Label {
            text: "BACK",
            ..Label::default()
        },
        Action::ToStart,
    );
    if let Some((message, at)) = &view.state.toast
        && view.state.time - at < 3.5
    {
        let r = Rect::new(c.size[0] * 0.5 - 220., c.size[1] - 56., 440., 30.);
        c.paper(r, Sheet::Telegram, Edge::Cut, 122);
        c.worn(message.clone(), [r.x + 14., r.y + 7.], 14., RED);
    }
}
