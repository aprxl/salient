//! Cards that stop the game, the closing report and the replay of borders.

use super::{
    Action, Confirm, Interface, View,
    canvas::{Align, Canvas, Rect, rgba},
    hud::{ink, swatch},
    kit::materials::{BRASS, Edge, GREEN, INK, RED, Sheet},
    widgets::{self, Label, Style, brief, button, clock, grouped, percent},
};
use crate::{
    game::{PLAYER, Session, replay::FRAME_TICKS},
    sound::Volumes,
};
use salient_sim::{Command, Phase, StrikeKind};

fn card(c: &mut Canvas, w: f32, h: f32, sheet: Sheet, seed: u32) -> Rect {
    let r = Rect::new((c.size[0] - w) * 0.5, (c.size[1] - h) * 0.5, w, h);
    c.paper(r, sheet, Edge::Torn, seed);
    r
}

fn row(c: &mut Canvas, r: Rect, y: f32, style: Style, text: &str, key: &str, action: Action) {
    button(
        c,
        Rect::new(r.x + 40., y, r.w - 80., 34.),
        style,
        Label {
            text,
            key,
            ..Label::default()
        },
        action,
    );
}

/// Whatever must be answered before play goes on: the menu, a question, or
/// the outcome.
pub fn verdict(view: &View, session: &Session, c: &mut Canvas) {
    let state = view.state;
    let finished = session.world.phase();
    let fallen = session.fallen_at.is_some() && !state.watching;
    let over = matches!(finished, Phase::Finished { .. }) || fallen;
    if !(over || state.menu || state.confirm.is_some()) {
        return;
    }
    c.pop(true);
    c.veil(140);
    if let Some(confirm) = state.confirm {
        question(session, c, confirm);
    } else if state.menu {
        menu(c, &state.volumes, state.interface);
    } else {
        outcome(session, c);
    }
    c.pop(false);
}

fn outcome(session: &Session, c: &mut Canvas) {
    let won = session.world.winner() == Some(PLAYER);
    let running = session.world.phase() == Phase::Running;
    let r = card(c, 440., 300., Sheet::Plain, 131);
    let mid = r.x + r.w * 0.5;
    let text = if won { "VICTORY" } else { "DEFEAT" };
    c.stamp(
        text,
        [mid, r.y + 66.],
        58.,
        if won { GREEN } else { RED },
        -0.09,
        245,
    );
    let line = if won {
        "The theatre is ours.".to_string()
    } else {
        match session
            .world
            .winner()
            .and_then(|id| session.world.nation(id))
        {
            Some(n) => format!("{} has carried the day.", n.name),
            None => "Our nation has been overrun.".to_string(),
        }
    };
    c.text(
        line,
        [mid, r.y + 136.],
        super::fonts::Face::Worn,
        16.,
        rgba(INK, 255),
        Align::Centre,
    );
    row(
        c,
        r,
        r.y + 176.,
        Style::Primary,
        "CLOSING REPORT",
        "",
        Action::Report,
    );
    if running {
        row(
            c,
            r,
            r.y + 220.,
            Style::Plain,
            "KEEP WATCHING",
            "",
            Action::KeepWatching,
        );
    } else {
        row(
            c,
            r,
            r.y + 220.,
            Style::Plain,
            "REPLAY THE BORDERS",
            "",
            Action::Replay,
        );
    }
}

fn menu(c: &mut Canvas, volumes: &Volumes, interface: Interface) {
    // The list of keys closes up, if it must, to keep the card on the screen.
    let pitch = if c.size[1] < 700. { 15. } else { 19. };
    let height = 254. + 56. + widgets::VOLUMES + 12. * pitch;
    let r = card(c, 460., height, Sheet::Manila, 132);
    let mid = r.x + r.w * 0.5;
    c.stencil(
        "STAND EASY",
        [mid, r.y + 16.],
        30.,
        rgba(INK, 255),
        Align::Centre,
    );
    row(
        c,
        r,
        r.y + 68.,
        Style::Primary,
        "RESUME",
        "ESC",
        Action::Resume,
    );
    row(
        c,
        r,
        r.y + 110.,
        Style::Plain,
        "NEW MATCH",
        "",
        Action::ToStart,
    );
    row(
        c,
        r,
        r.y + 152.,
        Style::Danger,
        "QUIT TO DESKTOP",
        "",
        Action::Quit,
    );
    let keys = [
        ("Space", "pause"),
        (", .", "slower, faster"),
        ("[ ]", "commitment (or wheel on lever)"),
        ("1 - 9", "place a building"),
        ("A X", "attack, call off"),
        ("B R", "expedition, recall"),
        ("F T", "alliance, trade ban"),
        ("U Del", "upgrade, demolish"),
        ("Y G", "buy unit, march"),
        ("M N", "missile, nuke"),
        ("C", "clear wasteland"),
        ("Home", "find our nation"),
        ("WASD", "pan (or drag)"),
    ];
    let set = Rect::new(r.x + 40., r.y + 198., r.w - 80., widgets::VOLUMES);
    widgets::volumes(c, set, volumes, true);
    let sizes = Rect::new(set.x, set.y + set.h + 10., set.w, 42.);
    super::start::interface_sizes(c, sizes, interface);
    let mut y = sizes.y + sizes.h + 8.;
    for (key, what) in keys {
        c.figure(key, [r.x + 116., y], 13., INK, Align::Right);
        c.typed(what, [r.x + 132., y], 13., INK);
        y += pitch;
    }
}

fn question(session: &Session, c: &mut Canvas, confirm: Confirm) {
    let r = card(c, 500., 300., Sheet::Telegram, 133);
    let mid = r.x + r.w * 0.5;
    let text = |c: &mut Canvas, s: String, y: f32, color: [u8; 3]| {
        c.text(
            s,
            [mid, y],
            super::fonts::Face::Worn,
            15.,
            rgba(color, 255),
            Align::Centre,
        );
    };
    match confirm {
        Confirm::Betray(_, ally) => {
            let name = session.world.nation(ally).map_or("?", |n| n.name);
            c.stamp("TRAITOR", [mid, r.y + 56.], 40., RED, -0.08, 240);
            text(c, format!("{name} is our ally."), r.y + 108., INK);
            text(
                c,
                "This order ends the alliance at once and brands".into(),
                r.y + 134.,
                INK,
            );
            text(
                c,
                "us traitors: trade halves, and none will trust us.".into(),
                r.y + 153.,
                INK,
            );
        }
        Confirm::War(command, them) => {
            let name = session.world.nation(them).map_or("?", |n| n.name);
            c.stamp("WAR", [mid, r.y + 56.], 40., RED, -0.08, 240);
            text(c, format!("We are at peace with {name}."), r.y + 108., INK);
            let why = if matches!(command, Command::Seize { .. }) {
                [
                    "Seizing their ground is an act of war,",
                    "and they may answer it.",
                ]
            } else {
                [
                    "Sending the tank there opens an attack on them",
                    "with the troops the lever has set aside.",
                ]
            };
            text(c, why[0].into(), r.y + 134., INK);
            text(c, why[1].into(), r.y + 153., INK);
        }
        Confirm::Mirv(cell) => {
            let price = session.world.strike_price(PLAYER, StrikeKind::Mirv);
            let gold = session.world.nation(PLAYER).map_or(0., |n| n.gold);
            let victim = session
                .world
                .owner()
                .get(cell as usize)
                .and_then(|&o| session.world.nation(o))
                .map_or("?", |n| n.name);
            c.hazard(Rect::new(r.x + 8., r.y + 10., r.w - 16., 12.), 255);
            c.stencil(
                "TURN THE KEY?",
                [mid, r.y + 30.],
                34.,
                rgba(RED, 255),
                Align::Centre,
            );
            text(
                c,
                format!("MIRV against {victim}. The whole silo cluster is spent."),
                r.y + 90.,
                INK,
            );
            text(
                c,
                format!("Cost   {} gold", grouped(price)),
                r.y + 124.,
                INK,
            );
            text(
                c,
                format!("Left   {} gold", grouped(gold - price)),
                r.y + 146.,
                RED,
            );
            let quote = session
                .world
                .strike_quote(PLAYER, StrikeKind::Mirv, Some(cell));
            text(
                c,
                format!(
                    "About {} cells and {} troops lost.",
                    grouped(f64::from(quote.cells)),
                    brief(f64::from(quote.troops_killed))
                ),
                r.y + 176.,
                INK,
            );
            text(c, "All will see it coming.".into(), r.y + 196., INK);
        }
    }
    let half = (r.w - 96.) * 0.5;
    button(
        c,
        Rect::new(r.x + 40., r.y + 232., half, 36.),
        Style::Danger,
        Label {
            text: "DO IT",
            ..Label::default()
        },
        Action::Answer(true),
    );
    button(
        c,
        Rect::new(r.x + 56. + half, r.y + 232., half, 36.),
        Style::Primary,
        Label {
            text: "BELAY THAT",
            key: "ESC",
            ..Label::default()
        },
        Action::Answer(false),
    );
}

/// Shares of the leading nations and of the player, over the match.
fn graph(session: &Session, c: &mut Canvas, r: Rect) {
    let rows = &session.history;
    let nations = session.world.nations().len();
    let mut peak: Vec<(usize, f32)> = (0..nations)
        .map(|n| {
            (
                n,
                rows.iter()
                    .filter_map(|s| s.get(n))
                    .fold(0f32, |a, &b| a.max(b)),
            )
        })
        .collect();
    peak.sort_by(|a, b| b.1.total_cmp(&a.1));
    let top = peak.first().map_or(0.1, |p| p.1).max(0.05) * 1.08;
    c.frame(r, 1.5, rgba(INK, 220));
    for i in 1..4 {
        let y = r.y + r.h * i as f32 / 4.;
        c.fill(Rect::new(r.x, y, r.w, 1.), rgba(INK, 50));
        c.figure(
            percent(top * (1. - i as f32 / 4.)),
            [r.x - 6., y - 8.],
            11.,
            INK,
            Align::Right,
        );
    }
    let mut leaders: Vec<usize> = peak.iter().take(6).map(|p| p.0).collect();
    let me = usize::from(PLAYER) - 1;
    leaders.retain(|&n| n != me);
    leaders.push(me);
    let span = rows.len().saturating_sub(1).max(1) as f32;
    let stride = rows.len().div_ceil(120).max(1);
    for &n in &leaders {
        let points: Vec<[f32; 2]> = rows
            .iter()
            .enumerate()
            .step_by(stride)
            .filter_map(|(i, s)| {
                let share = *s.get(n)?;
                Some([
                    r.x + r.w * i as f32 / span,
                    r.y + r.h * (1. - share / top).clamp(0., 1.),
                ])
            })
            .collect();
        let width = if n == me { 3.2 } else { 1.8 };
        for pair in points.windows(2) {
            c.line(pair[0], pair[1], width, rgba(ink(n as u8 + 1), 255));
        }
    }
    let mut x = r.x;
    for &n in leaders.iter().rev() {
        let Some(nation) = session.world.nations().get(n) else {
            continue;
        };
        let w = nation.name.len() as f32 * 6.6 + 24.;
        if x + w > r.x + r.w {
            break;
        }
        swatch(c, [x, r.y + r.h + 10.], 9., nation.id);
        c.typed(nation.name, [x + 13., r.y + r.h + 7.], 11., INK);
        x += w;
    }
}

pub fn report(session: &Session, c: &mut Canvas) {
    let r = card(c, 780., 600., Sheet::Graph, 141);
    let x = r.x + 34.;
    c.stencil(
        "AFTER-ACTION REPORT",
        [x, r.y + 18.],
        32.,
        rgba(INK, 255),
        Align::Left,
    );
    c.fill(Rect::new(x, r.y + 62., r.w - 68., 2.), rgba(INK, 200));
    let won = session.world.winner() == Some(PLAYER);
    c.stamp(
        if won { "VICTORY" } else { "DEFEAT" },
        [r.x + r.w - 118., r.y + 44.],
        30.,
        if won { GREEN } else { RED },
        -0.14,
        240,
    );
    let t = &session.tallies;
    let ticks = session.fallen_at.unwrap_or(session.world.tick());
    let land = session.world.map().land_cells.max(1) as f32;
    let left = [
        ("Length of service", clock(ticks)),
        ("Most land held", percent(t.peak_land as f32 / land)),
        ("Largest army", brief(f64::from(t.peak_troops))),
        ("Nations we overran", t.conquered.to_string()),
    ];
    let right = [
        ("Works ordered", t.built.to_string()),
        ("Expeditions sailed", t.expeditions.to_string()),
        ("Alliances betrayed", t.betrayals.to_string()),
        (
            "Nations standing",
            session
                .world
                .nations()
                .iter()
                .filter(|n| n.alive)
                .count()
                .to_string(),
        ),
    ];
    for (column, rows) in [left, right].into_iter().enumerate() {
        let cx = x + column as f32 * 372.;
        for (i, (name, value)) in rows.into_iter().enumerate() {
            let y = r.y + 78. + i as f32 * 25.;
            c.typed(name, [cx, y], 14., INK);
            c.fill(Rect::new(cx, y + 19., 340., 1.), rgba(INK, 60));
            c.figure(value, [cx + 340., y - 2.], 18., INK, Align::Right);
        }
    }
    c.stencil(
        "LAND HELD",
        [x, r.y + 184.],
        17.,
        rgba(INK, 255),
        Align::Left,
    );
    graph(session, c, Rect::new(x + 40., r.y + 212., r.w - 108., 262.));
    let y = r.y + r.h - 66.;
    button(
        c,
        Rect::new(x, y, 330., 40.),
        Style::Primary,
        Label {
            text: "REPLAY THE BORDERS",
            ..Label::default()
        },
        Action::Replay,
    );
    button(
        c,
        Rect::new(r.x + r.w - 244., y, 210., 40.),
        Style::Plain,
        Label {
            text: "NEW MATCH",
            ..Label::default()
        },
        Action::ToStart,
    );
}

pub fn replay(view: &View, session: &Session, c: &mut Canvas) {
    let (Some(replay), Some(recorder)) = (&view.state.replay, &session.recorder) else {
        return;
    };
    let [w, h] = c.size;
    let frames = recorder.frames().max(1);
    let tag = Rect::new(w * 0.5 - 190., 12., 380., 58.);
    c.paper(tag, Sheet::Telegram, Edge::Torn, 151);
    c.stencil(
        "THE BORDERS AS THEY MOVED",
        [w * 0.5, tag.y + 4.],
        18.,
        rgba(INK, 255),
        Align::Centre,
    );
    let ticks = replay.at as u64 * FRAME_TICKS;
    c.figure(
        clock(ticks),
        [w * 0.5, tag.y + 30.],
        17.,
        RED,
        Align::Centre,
    );

    let bar = Rect::new((w - 720.) * 0.5, h - 76., 720., 62.);
    c.block_of_wood(bar, 17);
    widgets::key(
        c,
        Rect::new(bar.x + 12., bar.y + 13., 62., 36.),
        if replay.playing { "STOP" } else { "PLAY" },
        replay.playing,
        "Play or stop (Space)",
        Action::ReplayPlay,
    );
    widgets::key(
        c,
        Rect::new(bar.x + 82., bar.y + 13., 46., 36.),
        "x4",
        replay.fast,
        "Run four times as fast",
        Action::ReplayFast,
    );
    let track = Rect::new(bar.x + 146., bar.y + 16., bar.w - 326., 30.);
    c.fill(
        Rect::new(track.x, track.y + 11., track.w, 8.),
        rgba(BRASS, 255),
    );
    c.fill(
        Rect::new(track.x + 2., track.y + 14., track.w - 4., 2.),
        [30, 18, 8, 255],
    );
    let share = (replay.at / frames as f32).clamp(0., 1.);
    let knob = track.x + share * track.w;
    c.knob(Rect::new(knob - 9., track.y + 2., 18., 26.));
    c.place(
        track,
        Action::Scrub,
        Some("Drag through the match".into()),
        None,
    );
    button(
        c,
        Rect::new(bar.x + bar.w - 164., bar.y + 14., 150., 34.),
        Style::Primary,
        Label {
            text: "REPORT",
            ..Label::default()
        },
        Action::Report,
    );
}
