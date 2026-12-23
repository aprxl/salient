//! The staff table during a match: ledger, order of battle, signals tape,
//! counter tray, throw lever, clock keys, alarms and telegrams.

use super::{
    Action, Aim, View,
    canvas::{Align, Canvas, Rect, rgba, wrap},
    danger, dossier, field,
    fonts::{self, Face},
    icons,
    kit::materials::{BLUE, BRASS, Edge, GREEN, INK, PAPER, RED, Sheet},
    labels, minimap, notes,
    widgets::{self, Label, Style, brief, button, clock, grouped, percent},
};
use crate::{
    game::{
        PLAYER, Session, adapter,
        adapter::Selection,
        feed::{Line, Tone},
    },
    render::nation_colors,
};
use salient_sim::{
    BuildingKind, Command, Gain, NationId, Phase, PriceCut, Refusal, StrikeKind, World,
    balance::FLAK_MISSILE,
    balance::TICKS_PER_SECOND,
    balance::{CLUSTER_RADIUS, MISSILE_RELOAD, SILO_GROUP_BONUS, SILO_GROUP_MOST},
    check,
};

/// Where the fixed furniture lies on a screen of a given size.
pub struct Layout {
    pub ledger: Rect,
    pub board: Rect,
    pub lever: Rect,
    pub keys: Rect,
    pub chart: Rect,
    pub tray: Rect,
    pub tape: Rect,
    pub dossier: Rect,
}

pub const TRAY_PITCH: f32 = 43.;

impl Layout {
    pub fn new([w, h]: [f32; 2], nations: usize) -> Self {
        let ledger = Rect::new(10., 10., 288., 104.);
        // Five places and our own; a short window lists fewer.
        let rows = nations.min(if h < 640. { 4 } else { 6 }) as f32;
        let board = Rect::new(w - 224., 10., 214., 34. + rows * 15.5);
        let chart = Rect::new(w - 184., h - 118., 174., 108.);
        let keys = Rect::new(w - 184., h - 150., 174., 26.);
        let top = board.y + board.h + 12.;
        let lever = Rect::new(w - 90., top, 80., (keys.y - top - 12.).min(230.));
        let tray_w = BuildingKind::ALL.len() as f32 * TRAY_PITCH + 12.;
        let tray_x = ((w - tray_w) * 0.5).max(238.).min(chart.x - tray_w - 12.);
        let tray = Rect::new(tray_x, h - 78., tray_w, 68.);
        let tape = Rect::new(10., h - 92., (tray_x - 20.).min(262.), 82.);
        let dossier = Rect::new(12., 124., 292., tape.y - 124. - 12.);
        Self {
            ledger,
            board,
            lever,
            keys,
            chart,
            tray,
            tape,
            dossier,
        }
    }
}

pub fn ink(nation: NationId) -> [u8; 3] {
    let palette = nation_colors();
    palette[usize::from(nation.max(1) - 1) % palette.len()]
}

/// A square of a nation's colour.
pub fn swatch(c: &mut Canvas, at: [f32; 2], size: f32, nation: NationId) {
    let r = Rect::new(at[0], at[1], size, size);
    c.fill(r, rgba(ink(nation), 255));
    c.frame(r, 1., rgba(INK, 220));
}

pub fn draw(view: &View, session: &Session, c: &mut Canvas) {
    let layout = Layout::new(c.size, session.world.nations().len());
    alarms(view, session, &layout, c);
    ledger(session, &layout, c);
    field::roster(view, session, &layout, c);
    board(session, &layout, c);
    lever(view, session, &layout, c);
    // Staff notes make room for the roster.
    let anchor = field::roster_rect(session, &layout).unwrap_or(layout.lever);
    notes::draw(view, session, &layout, anchor, c);
    keys(session, &layout, c);
    minimap::frame(view, layout.chart, c);
    tape(session, &layout, c);
    tray(view, session, &layout, c);
    discount(view, session, &layout, c);
    dossier::draw(view, session, layout.dossier, c);
    mode_hint(view, session, &layout, c);
    preview(view, session, c);
    if let Some(Aim::Strike(kind)) = view.state.aim {
        strike_preview(view, session, kind, c);
    }
    field::draw(view, session, c);
    // Last, so that it can steer clear of every panel laid.
    danger::draw(view, session, c);
}

/// Where a click would actually put a building: the cell itself, or the
/// nearest good one within a few cells.
pub fn site(world: &World, kind: BuildingKind, cell: u32) -> Result<u32, Refusal> {
    let command = Command::Build { kind, cell };
    match check(world, PLAYER, &command) {
        Ok(()) => Ok(cell),
        Err(e @ (Refusal::TooClose | Refusal::NotOnCoast | Refusal::OnWater)) => world
            .placement_near(PLAYER, kind, cell, 4)
            .ok_or(e)
            .and_then(|at| check(world, PLAYER, &Command::Build { kind, cell: at }).map(|()| at)),
        Err(e) => Err(e),
    }
}

/// The strike being aimed: what it would do here, and how far we can reach.
fn strike_preview(view: &View, session: &Session, kind: StrikeKind, c: &mut Canvas) {
    let world = &session.world;
    for silo in world.buildings() {
        let range = world.strike_quote(PLAYER, kind, None).range;
        if silo.owner == PLAYER && silo.kind == BuildingKind::Silo && silo.level > 0 {
            let at = adapter::cell_position(world, silo.cell);
            labels::ring(view, session, c, at, range, rgba(PAPER, 200));
        }
    }
    let (Some(p), Some((camera, heights))) = (c.pointer, view.map) else {
        return;
    };
    if c.blockers.iter().any(|b| b.contains(p)) {
        return;
    }
    let Some([x, y]) = camera.pick([p[0] / c.size[0], p[1] / c.size[1]], heights) else {
        return;
    };
    let cell = y * world.map().width + x;
    let quote = world.strike_quote(PLAYER, kind, Some(cell));
    let refusal = check(world, PLAYER, &Command::Strike { kind, cell }).err();
    let at = [x as f32 + 0.5, y as f32 + 0.5];
    labels::ring(view, session, c, at, quote.radius as f32, rgba(RED, 255));
    let words = match refusal {
        Some(e) => e.to_string(),
        None => format!(
            "{} gold. About {} cells, {} troops and {} works lost. Lands in {:.0}s.{}{}",
            grouped(quote.price),
            quote.cells,
            brief(f64::from(quote.troops_killed)),
            quote.buildings,
            quote.flight,
            if quote.stop_chance > 0. {
                format!(
                    " Flak stops it {:.0}% of the time.",
                    quote.stop_chance * 100.
                )
            } else {
                String::new()
            },
            if quote.betrays.is_some() {
                " It would betray an ally."
            } else {
                ""
            }
        ),
    };
    let lines = wrap(&words, 32);
    let tag = Rect::new(p[0] + 18., p[1] + 18., 250., lines.len() as f32 * 15. + 10.);
    c.fill(tag, rgba(PAPER, 248));
    c.frame(tag, 1.5, rgba(RED, 255));
    for (i, line) in lines.into_iter().enumerate() {
        c.typed(line, [tag.x + 9., tag.y + 5. + i as f32 * 15.], 12., INK);
    }
}

/// What placing `kind` under the pointer would do: the verdict in a word or
/// two, and the particulars.
struct Site {
    color: [u8; 3],
    short: String,
    full: String,
}

fn site_under(view: &View, session: &Session, c: &Canvas, kind: BuildingKind) -> Option<Site> {
    let world = &session.world;
    let cell = field::pointed(view, session, c)?;
    // A site is judged whether or not the gold is there yet.
    let short_of = |at| {
        (world.build_cost(PLAYER, kind) - world.nation(PLAYER).map_or(0., |n| n.gold)).max(0.)
            * f64::from(u8::from(world.check_site(PLAYER, kind, at).is_ok()))
    };
    let judged = match site(world, kind, cell) {
        // What is wrong with the ground, if anything, matters more.
        Err(Refusal::NotEnoughGold) => world.check_site(PLAYER, kind, cell).map(|()| cell),
        other => other,
    };
    Some(match judged {
        Ok(at) => {
            let progress = field::progress(world, kind, at);
            let preview = world.cluster_preview(PLAYER, kind, at);
            let (short, color) = match (&progress, preview.completes, preview.joins) {
                (None, ..) if kind == BuildingKind::FlakTower => (
                    format!("Stops {:.0}% of missiles", FLAK_MISSILE[0] * 100.),
                    INK,
                ),
                (None, ..) => ("No group bonus".to_string(), INK),
                (_, true, _) => ("COMPLETES IT".to_string(), GREEN),
                (_, _, true) => ("Extends it".to_string(), GREEN),
                _ => (format!("{} of 3", preview.count.min(2)), INK),
            };
            let mut full = progress.unwrap_or_else(|| match kind {
                BuildingKind::FlakTower => "Towers do not add up; MIRVs cannot be stopped".into(),
                _ => "No bonus for standing together".into(),
            });
            if let Some(gain) = gain_words(world.build_gain(PLAYER, kind, at)) {
                full = format!("{full}. {gain}");
            }
            if kind == BuildingKind::Silo {
                full = format!("{full}. {}", silo_words(world, at));
            }
            let lacking = short_of(at);
            if lacking > 0. {
                full = format!("{full}. We lack {} gold", grouped(lacking.ceil()));
            }
            Site { color, short, full }
        }
        Err(e) => Site {
            color: RED,
            short: dossier::short(e).to_string(),
            full: e.to_string(),
        },
    })
}

/// How fast a silo put at `cell` would reload, given those in reach.
fn silo_words(world: &World, cell: u32) -> String {
    let at = adapter::cell_position(world, cell);
    let near = world
        .buildings()
        .iter()
        .filter(|b| b.owner == PLAYER && b.kind == BuildingKind::Silo && b.level > 0)
        .map(|b| adapter::cell_position(world, b.cell))
        .filter(|p| (p[0] - at[0]).hypot(p[1] - at[1]) <= CLUSTER_RADIUS as f32)
        .count()
        .min(SILO_GROUP_MOST);
    let seconds = MISSILE_RELOAD as f32 / (1. + SILO_GROUP_BONUS * near as f32);
    match near {
        0 => format!("Reloads a missile in {seconds:.0}s; silos close by speed each other up"),
        1 => format!("Beside 1 silo it reloads a missile in {seconds:.0}s, and speeds that one up"),
        n => format!("Beside {n} silos it reloads a missile in {seconds:.0}s, and speeds them up"),
    }
}

/// The discount stamped over the tray while our prices are cut.
fn discount(view: &View, session: &Session, layout: &Layout, c: &mut Canvas) {
    let world = &session.world;
    let Some(why) = world.price_scale_reason(PLAYER) else {
        return;
    };
    // The banner over the tray has the room while something is in hand.
    if view.state.aim.is_some() || matches!(view.state.selection, Selection::Unit(_)) {
        return;
    }
    let off = (1. - world.price_scale(PLAYER)) * 100.;
    let (word, reason) = match why {
        PriceCut::LostLand => (
            "REBUILDING",
            "We hold less ground than we once did, so building and upgrading cost less.",
        ),
        PriceCut::SmallNation => (
            "SMALL NATION",
            "We are smaller than most nations, so building and upgrading cost less.",
        ),
    };
    let text = format!("{word} -{off:.0}%");
    let wide = fonts::width(&text, Face::Stencil, 15.) + 22.;
    let tray = layout.tray;
    let r = Rect::new(tray.x + tray.w - wide - 8., tray.y - 19., wide, 23.);
    c.fill(Rect::new(r.x + 2., r.y + 3., r.w, r.h), [10, 6, 2, 120]);
    c.fill(r, rgba(PAPER, 255));
    c.frame(r.inset(2.), 2., rgba(GREEN, 255));
    c.stencil(
        &text,
        [r.x + r.w * 0.5, r.y + 3.],
        15.,
        rgba(GREEN, 255),
        Align::Centre,
    );
    c.place(r, Action::Explain, Some(reason.to_string()), None);
}

/// The piece in hand, following the pointer and saying whether it may go there.
fn preview(view: &View, session: &Session, c: &mut Canvas) {
    let (Some(Aim::Build(kind)), Some(p)) = (view.state.aim, c.pointer) else {
        return;
    };
    let Some(found) = site_under(view, session, c, kind) else {
        return;
    };
    c.disc(p, 15., rgba(PAPER, 235));
    c.disc(p, 12.5, rgba(found.color, 255));
    icons::building(c, kind, p, 17., rgba(PAPER, 255));
    field::tag(view, session, c, &[(found.short, found.color)]);
}

/// What a building or a level would add, in one line.
pub fn gain_words(gain: Gain) -> Option<String> {
    let mut parts = Vec::new();
    if gain.population >= 1. {
        parts.push(format!(
            "+{} population",
            grouped(f64::from(gain.population))
        ));
    }
    if gain.max_troops >= 1. {
        parts.push(format!("+{} army", grouped(f64::from(gain.max_troops))));
    }
    if gain.income >= 0.5 {
        parts.push(format!("+{:.0} gold/s", gain.income));
    }
    if gain.storage >= 1. {
        parts.push(format!("+{} vault room", brief(gain.storage)));
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// The lever's setting for the pointer at height `y` on its `track`.
pub fn lever_value(track: Rect, y: f32) -> u8 {
    let share = 1. - (y - track.y - 11.) / (track.h - 22.).max(1.);
    (1. + share.clamp(0., 1.) * 99.).round() as u8
}

fn ledger(session: &Session, layout: &Layout, c: &mut Canvas) {
    let r = layout.ledger;
    let world = &session.world;
    let Some(stats) = world.stats(PLAYER) else {
        return;
    };
    c.paper(r, Sheet::Ledger, Edge::Punched, 11);
    let x = r.x + 26.;
    let right = r.x + r.w - 10.;
    let row = |c: &mut Canvas, y: f32, name: &str, value: f64, limit: f64| {
        c.stencil(name, [x, y + 2.], 13., rgba(INK, 255), Align::Left);
        // However long the number, it starts clear of its name.
        let text = grouped(value);
        let room = 152. - fonts::width(name, Face::Stencil, 13.) - 6.;
        let size = (18. * room / fonts::width(&text, Face::Figures, 18.)).min(18.);
        c.figure(
            text,
            [x + 152., y - 1. + (18. - size) * 0.5],
            size,
            INK,
            Align::Right,
        );
        let limit = if limit < 1e6 {
            grouped(limit)
        } else {
            brief(limit)
        };
        c.figure(
            format!("/{limit}"),
            [x + 154., y + 3.],
            11.5,
            [96, 76, 54],
            Align::Left,
        );
    };
    let income = world
        .nation(PLAYER)
        .map_or(0., |n| n.income() + n.trade_income());
    row(c, r.y + 6., "GOLD", stats.gold, stats.storage);
    let bar = r.w - 36.;
    widgets::gauge(
        c,
        Rect::new(x, r.y + 27., bar, 7.),
        (stats.gold / stats.storage.max(1.)) as f32,
        [178, 132, 40],
    );
    row(
        c,
        r.y + 38.,
        "TROOPS",
        f64::from(stats.troops),
        f64::from(stats.max_troops),
    );
    // The gauge shows what is kept back and what the war may take.
    let gauge = Rect::new(x, r.y + 59., bar, 9.);
    let share = stats.troops / stats.max_troops.max(1.);
    widgets::gauge(c, gauge, share, RED);
    let kept = (stats.reserve / stats.max_troops.max(1.)).clamp(0., 1.);
    c.fill(
        Rect::new(
            gauge.x + 1.,
            gauge.y + 1.,
            (gauge.w - 2.) * kept.min(share),
            gauge.h - 2.,
        ),
        rgba(BLUE, 245),
    );
    // What has just fallen is left struck through beyond the bar.
    let lost = session.recent_losses() / stats.max_troops.max(1.);
    if lost > 0.002 {
        let from = gauge.x + 1. + (gauge.w - 2.) * share.clamp(0., 1.);
        let w = ((gauge.w - 2.) * lost).min(gauge.x + gauge.w - 1. - from);
        c.hazard(Rect::new(from, gauge.y + 1., w.max(3.), gauge.h - 2.), 255);
    }
    let elsewhere = stats.landed + stats.at_sea;
    let falling = session.losses_per_second();
    if c.place(
        Rect::new(x, r.y + 37., bar, 32.),
        Action::Goto(PLAYER),
        Some(format!(
            "The army can hold {}: {} population, {:.0}% of it called up. Blue is kept home, \
             red may go to war. +{income:.0} gold a second. Click for where it comes from.",
            grouped(f64::from(stats.max_troops)),
            grouped(f64::from(stats.population)),
            stats.availability * 100.
        )),
        None,
    ) {
        c.fill(
            Rect::new(x - 4., r.y + 38., bar + 8., 19.),
            [80, 50, 20, 30],
        );
    }
    // One line: what is coming in, or what is going wrong.
    let (aside, ink) = if falling >= 1. {
        (format!("-{}/s", brief(f64::from(falling))), RED)
    } else if elsewhere >= 1. {
        (format!("+{} abroad", brief(f64::from(elsewhere))), GREEN)
    } else {
        (format!("+{income:.0} gold/s"), GREEN)
    };
    let y = r.y + 80.;
    c.stencil("LAND", [x, y + 1.], 13., rgba(INK, 255), Align::Left);
    c.figure(
        percent(stats.land_share),
        [x + 40., y - 1.],
        16.,
        INK,
        Align::Left,
    );
    c.figure(aside, [right - 46., y + 2.], 11.5, ink, Align::Right);
    c.figure(clock(world.tick()), [right, y + 1.], 13., INK, Align::Right);
}

fn board(session: &Session, layout: &Layout, c: &mut Canvas) {
    let r = layout.board;
    c.paper(r, Sheet::Plain, Edge::Torn, 23);
    c.stencil(
        "ORDER OF BATTLE",
        [r.x + r.w * 0.5, r.y + 4.],
        13.,
        rgba(INK, 255),
        Align::Centre,
    );
    c.fill(
        Rect::new(r.x + 10., r.y + 23., r.w - 20., 1.),
        rgba(INK, 160),
    );
    let world = &session.world;
    let mut ranked: Vec<_> = world.nations().iter().filter(|n| n.alive).collect();
    ranked.sort_by(|a, b| b.land.cmp(&a.land).then(a.id.cmp(&b.id)));
    let rows = ((r.h - 34.) / 15.5).round() as usize;
    let mine = ranked.iter().position(|n| n.id == PLAYER);
    let mut shown: Vec<usize> = (0..rows.min(ranked.len())).collect();
    if let (Some(mine), Some(last)) = (mine, shown.last_mut())
        && mine >= rows
    {
        *last = mine;
    }
    let land = world.map().land_cells.max(1) as f32;
    for (row, &rank) in shown.iter().enumerate() {
        let n = ranked[rank];
        let y = r.y + 26. + row as f32 * 15.5;
        let line = Rect::new(r.x + 6., y, r.w - 12., 15.5);
        if n.id == PLAYER {
            c.fill(line, [190, 60, 44, 48]);
        }
        if c.place(
            line,
            Action::Goto(n.id),
            Some(format!("Find {}", n.name)),
            None,
        ) {
            c.fill(line, [80, 50, 20, 34]);
        }
        c.figure(
            format!("{}", rank + 1),
            [r.x + 22., y + 1.],
            11.5,
            INK,
            Align::Right,
        );
        swatch(c, [r.x + 27., y + 3.], 9., n.id);
        let mut name = n.name.to_string();
        name.truncate(13);
        c.typed(name, [r.x + 40., y + 1.], 11.5, INK);
        c.figure(
            percent(n.land as f32 / land),
            [r.x + r.w - 46., y + 1.],
            11.5,
            INK,
            Align::Right,
        );
        c.figure(
            brief(f64::from(n.troops)),
            [r.x + r.w - 8., y + 1.],
            11.5,
            INK,
            Align::Right,
        );
    }
}

fn lever(view: &View, session: &Session, layout: &Layout, c: &mut Canvas) {
    let r = layout.lever;
    c.block_of_wood(r, 5);
    let set = session.commitment();
    let spent = session.spent() && ((view.state.time * 3.) as u32).is_multiple_of(2);
    let cx = r.x + r.w * 0.5;
    c.stencil(
        "COMMIT",
        [cx, r.y + 3.],
        12.,
        rgba(PAPER, 255),
        Align::Centre,
    );
    let track = Rect::new(r.x + 8., r.y + 19., r.w - 16., r.h - 65.);
    // The brass slot.
    c.fill(
        Rect::new(cx - 8., track.y - 2., 16., track.h + 4.),
        rgba(BRASS, 255),
    );
    c.fill(
        Rect::new(cx - 3.5, track.y + 4., 7., track.h - 8.),
        [24, 14, 6, 255],
    );
    let reach = track.h - 22.;
    let y_of = |percent: f32| track.y + 11. + reach * (1. - (percent - 1.) / 99.);
    for step in 0..=10 {
        let y = y_of((step as f32 * 10.).max(1.));
        let long = step % 5 == 0;
        let len = if long { 10. } else { 5. };
        c.fill(Rect::new(cx - 9. - len, y, len, 1.5), rgba(PAPER, 210));
        c.fill(Rect::new(cx + 9., y, len, 1.5), rgba(PAPER, 210));
    }
    let y = y_of(f32::from(set));
    c.knob(Rect::new(cx - 25., y - 10., 50., 20.));
    c.fill(Rect::new(cx - 17., y - 0.5, 34., 1.5), [255, 226, 190, 170]);
    c.place(
        track,
        Action::Lever,
        Some(format!(
            "Willing to lose {set}% of our troops in war; the rest stay home. Drag, scroll, or \
             press [ and ]."
        )),
        None,
    );
    let plate = Rect::new(r.x + 4., r.y + r.h - 42., r.w - 8., 38.);
    c.fill(plate, rgba(if spent { RED } else { PAPER }, 255));
    c.frame(plate.inset(2.), 1., rgba(INK, 150));
    let ink = if spent { PAPER } else { INK };
    c.figure(format!("{set}%"), [cx, plate.y], 18., ink, Align::Centre);
    let kept = session.world.nation(PLAYER).map_or(0., |n| {
        n.baseline.unwrap_or(n.troops) * (1. - f32::from(set) / 100.)
    });
    c.figure(
        format!("keep {}", brief(f64::from(kept))),
        [cx, plate.y + 22.],
        11.5,
        ink,
        Align::Centre,
    );
}

fn keys(session: &Session, layout: &Layout, c: &mut Canvas) {
    let r = layout.keys;
    let speed = session.clock.speed;
    let w = (r.w - 12.) / 5.;
    widgets::key(
        c,
        Rect::new(r.x, r.y, w, r.h),
        "ESC",
        false,
        "Stand down: pause and menu",
        Action::Menu,
    );
    for (i, (value, text, note)) in [
        (0, "II", "Pause (Space)"),
        (1, "1x", "Normal speed (, and .)"),
        (2, "2x", "Double speed (, and .)"),
        (4, "4x", "Four times speed (, and .)"),
    ]
    .into_iter()
    .enumerate()
    {
        let x = r.x + (i + 1) as f32 * (w + 3.);
        widgets::key(
            c,
            Rect::new(x, r.y, w, r.h),
            text,
            speed == value,
            note,
            Action::Speed(value),
        );
    }
}

/// Seconds after which a signal fades, and after which it is taken down.
const STALE: (u64, u64) = (25, 80);

/// Whether a board, a flag or a card on the map is saying this now.
fn on_the_map(session: &Session, line: &Line) -> bool {
    let danger = &session.danger;
    line.tone == Tone::Alarm
        && (line.text.ends_with("HAS ATTACKED US")
            && danger
                .invasions
                .iter()
                .any(|i| Some(i.nation) == line.about)
            || line.text.contains(" INBOUND FROM ") && !danger.incoming.is_empty())
}

/// The teleprinter roll, as long as what there is to say.
fn tape(session: &Session, layout: &Layout, c: &mut Canvas) {
    let full = layout.tape;
    let now = session.world.tick();
    let second = u64::from(TICKS_PER_SECOND);
    let columns = ((full.w - 32.) / 7.) as usize;
    let room = ((full.h - 22.) / 14.) as usize;
    let mut printed: Vec<(String, Tone, Option<NationId>, bool)> = Vec::new();
    for line in session.feed.lines.iter().rev() {
        let age = now.saturating_sub(line.tick) / second;
        if age > STALE.1 {
            break;
        }
        if on_the_map(session, line) {
            continue;
        }
        let parts = wrap(&line.text, columns.max(12));
        if printed.len() + parts.len() > room {
            break;
        }
        for part in parts.into_iter().rev() {
            printed.push((part, line.tone, line.about, age > STALE.0));
        }
    }
    if printed.is_empty() {
        return;
    }
    let tall = 22. + printed.len() as f32 * 14.;
    let r = Rect::new(full.x, full.y + full.h - tall, full.w, tall);
    c.paper(r, Sheet::Plain, Edge::Cut, 31);
    // Sprocket holes of the teleprinter roll.
    let mut y = r.y + 7.;
    while y < r.y + r.h - 4. {
        c.disc([r.x + 6., y], 2., [60, 40, 20, 190]);
        c.disc([r.x + r.w - 6., y], 2., [60, 40, 20, 190]);
        y += 12.;
    }
    c.stencil(
        "SIGNALS",
        [r.x + 14., r.y + 2.],
        12.,
        rgba(INK, 235),
        Align::Left,
    );
    let base = r.y + r.h - 17.;
    for (i, (text, tone, about, old)) in printed.into_iter().enumerate() {
        let y = base - i as f32 * 14.;
        let color = match tone {
            Tone::Alarm => RED,
            Tone::Ours => INK,
            Tone::World => [112, 92, 68],
        };
        if let Some(about) = about {
            let row = Rect::new(r.x + 12., y, r.w - 24., 14.);
            if c.hit(row, Action::Goto(about)) {
                c.fill(row, [80, 50, 20, 34]);
            }
        }
        let alpha = if old { 120 } else { 255 };
        c.text(
            text,
            [r.x + 14., y],
            Face::Worn,
            12.,
            rgba(color, alpha),
            Align::Left,
        );
    }
}

fn tray(view: &View, session: &Session, layout: &Layout, c: &mut Canvas) {
    let r = layout.tray;
    let world = &session.world;
    c.block_of_wood(r, 9);
    let gold = world.nation(PLAYER).map_or(0., |n| n.gold);
    let running = world.phase() == Phase::Running;
    for (i, kind) in BuildingKind::ALL.into_iter().enumerate() {
        let x = r.x + 8. + i as f32 * TRAY_PITCH;
        let slot = Rect::new(x, r.y + 5., 39., 58.);
        let cost = world.build_cost(PLAYER, kind);
        let chosen = view.state.aim == Some(Aim::Build(kind));
        let together = field::cluster_words(kind).map_or_else(
            || match kind {
                BuildingKind::FlakTower => format!(
                    "Level 1 stops {:.0}% of missiles and no nukes; MIRVs cannot be \
                     stopped. Towers do not add up.",
                    FLAK_MISSILE[0] * 100.
                ),
                _ => "No bonus for standing together.".to_string(),
            },
            |(name, gives)| format!("Three together make {name}: {gives}."),
        );
        let about = format!(
            "{} [key {}]: {}. Costs {} gold. {together}",
            kind.name(),
            (i + 1) % 10,
            purpose(kind),
            grouped(cost)
        );
        let lacking = gold < cost;
        let refused = lacking
            .then(|| format!("{about} We lack {}.", grouped(cost - gold)))
            .or_else(|| (!running).then(|| "The match is not running.".into()));
        let off = refused.is_some();
        let over = c.place(slot, Action::Aim(Aim::Build(kind)), Some(about), refused);
        let lift = if chosen {
            -3.
        } else if over && !off {
            -1.5
        } else {
            0.
        };
        let face = Rect::new(x + 2., r.y + 7. + lift, 35., 35.);
        let paint = if chosen {
            [176, 48, 36]
        } else if off {
            [158, 140, 112]
        } else {
            [244, 228, 184]
        };
        c.counter(face, paint, off, 40 + i as u32);
        // Counters sit under their pictures, which are ink.
        let mark = if chosen {
            rgba(PAPER, 255)
        } else if off {
            rgba([44, 32, 22], 215)
        } else {
            rgba(INK, 255)
        };
        icons::building(c, kind, [face.x + 17.5, face.y + 19.], 22., mark);
        c.figure(
            // The tenth is on the 0 key.
            format!("{}", (i + 1) % 10),
            [face.x + 4., face.y + 1.],
            11.5,
            if off { PAPER } else { INK },
            Align::Left,
        );
        // Affordable prices stand on a paper ticket; the rest are bare and red.
        let ticket = Rect::new(x + 1., r.y + 47., 37., 16.);
        if !off {
            c.fill(ticket, rgba(PAPER, 255));
            c.fill(
                Rect::new(ticket.x, ticket.y, ticket.w, 3.),
                rgba(GREEN, 255),
            );
        }
        c.figure(
            brief(cost),
            [x + 19.5, r.y + 48.],
            11.5,
            if off { [232, 128, 100] } else { INK },
            Align::Centre,
        );
    }
}

pub fn purpose(kind: BuildingKind) -> &'static str {
    match kind {
        BuildingKind::Factory => "gold income",
        BuildingKind::Port => "sea trade and expeditions; level 2 makes warships",
        BuildingKind::Market => "land trade, cheap",
        BuildingKind::Bank => "holds more gold",
        BuildingKind::City => "more population",
        BuildingKind::Base => "more of the population under arms",
        BuildingKind::Hospital => "troops recover faster",
        BuildingKind::Outpost => "holds off attackers, better each level; three make tanks",
        BuildingKind::Silo => "missiles; three make nukes and MIRVs",
        BuildingKind::FlakTower => "shoots down missiles and nukes",
    }
}

/// What can be done with the units in hand, told while they are held.
fn unit_hint(view: &View, session: &Session) -> String {
    let world = &session.world;
    let hand = &view.state.hand;
    let picked = hand.picked(world, view.state.selection);
    match picked.first().and_then(|&id| world.unit(id)) {
        None => String::new(),
        Some(_) if picked.len() > 1 => format!(
            "{} units: right click sends them. Shift click adds or drops.",
            picked.len()
        ),
        Some(unit) => format!(
            "{}: right click or drag to send. E all tanks, Tab next.",
            hand.name(unit)
        ),
    }
}

fn mode_hint(view: &View, session: &Session, layout: &Layout, c: &mut Canvas) {
    let tray = layout.tray;
    let mut y = tray.y - 34.;
    let (text, cancel) = match view.state.aim {
        // Told above, with its particulars.
        Some(Aim::Build(_)) => (String::new(), true),
        Some(Aim::Strike(kind)) => (
            format!(
                "{}: click the target",
                match kind {
                    StrikeKind::Missile => "Missile",
                    StrikeKind::Nuke => "Nuke",
                    StrikeKind::Mirv => "MIRV",
                }
            ),
            true,
        ),
        Some(Aim::March(_)) => ("March: click the destination".to_string(), true),
        None => (unit_hint(view, session), false),
    };
    if !cancel && !text.is_empty() {
        // Never narrower than its words.
        let wide = (text.len() as f32 * 7.7 + 24.).max(tray.w - 80.);
        let r = Rect::new(tray.x + (tray.w - wide) * 0.5, y, wide, 26.);
        c.paper(r, Sheet::Manila, Edge::Cut, 53);
        c.worn(text.clone(), [r.x + 12., r.y + 5.], 14., INK);
        y -= 30.;
    }
    // The particulars of a site are docked here, clear of the ground.
    if let Some(Aim::Build(kind)) = view.state.aim {
        let found = site_under(view, session, c, kind);
        let (full, color) = found.map_or_else(
            || (format!("Placing {}: click our land", kind.name()), INK),
            |f| (f.full, f.color),
        );
        let lines = wrap(&full, ((tray.w - 40.) / 7.3) as usize);
        let tall = 26. + lines.len() as f32 * 15.;
        let r = Rect::new(tray.x + 10., tray.y - tall - 6., tray.w - 20., tall);
        c.paper(r, Sheet::Manila, Edge::Cut, 51);
        c.stencil(
            &format!(
                "{}: {} GOLD",
                kind.name().to_uppercase(),
                grouped(session.world.build_cost(PLAYER, kind))
            ),
            [r.x + 12., r.y + 3.],
            14.,
            rgba(INK, 255),
            Align::Left,
        );
        for (i, line) in lines.into_iter().enumerate() {
            c.worn(line, [r.x + 12., r.y + 22. + i as f32 * 15.], 12., color);
        }
        button(
            c,
            Rect::new(r.x + r.w - 92., r.y + 3., 86., 19.),
            Style::Plain,
            Label {
                text: "CANCEL",
                ..Label::default()
            },
            Action::CancelAim,
        );
        return;
    }
    if cancel {
        let r = Rect::new(tray.x + 20., y, tray.w - 40., 26.);
        c.paper(r, Sheet::Manila, Edge::Cut, 51);
        c.worn(text, [r.x + 12., r.y + 5.], 14., INK);
        button(
            c,
            Rect::new(r.x + r.w - 92., r.y + 3., 86., 20.),
            Style::Plain,
            Label {
                text: "CANCEL",
                ..Label::default()
            },
            Action::CancelAim,
        );
        y -= 30.;
    }
    if let Some((message, at)) = &view.state.toast
        && view.state.time - at < 3.5
    {
        let w = (message.chars().count() as f32 * 8.2 + 30.).min(tray.w + 40.);
        let r = Rect::new(tray.x + (tray.w - w) * 0.5, y, w, 26.);
        c.paper(r, Sheet::Telegram, Edge::Cut, 52);
        c.worn(message.clone(), [r.x + 14., r.y + 5.], 14., RED);
    } else if session.clock.speed == 0 && view.state.aim.is_none() {
        c.stamp(
            "PAUSED",
            [tray.x + tray.w * 0.5, y + 6.],
            22.,
            RED,
            -0.05,
            235,
        );
    }
}

/// The loud part: invasion, an empty pool, incoming weapons, telegrams.
fn alarms(view: &View, session: &Session, layout: &Layout, c: &mut Canvas) {
    let world = &session.world;
    let time = view.state.time;
    let flash = ((time * 2.5) as u32).is_multiple_of(2);
    let invaders = session.invaders();
    let spent = session.spent();
    let name = |id: NationId| world.nation(id).map_or("?", |n| n.name).to_uppercase();
    let left = layout.ledger.x + layout.ledger.w + 14.;
    let right = layout.board.x - 14.;
    let w = (right - left).min(370.);
    let x = ((c.size[0] - w) * 0.5).clamp(left, right - w);
    let mut y = 8.;

    // Loud while a danger is new: the screen is edged and the plate is tall.
    let fresh = session.danger.invasions.iter().any(|i| i.loud(time));
    let just_fired = session
        .danger
        .incoming
        .iter()
        .any(|i| world.tick().saturating_sub(i.launched) < u64::from(TICKS_PER_SECOND) * 4);
    if fresh || just_fired {
        let [sw, sh] = c.size;
        let alpha = if flash { 255 } else { 150 };
        for edge in [
            Rect::new(0., 0., sw, 5.),
            Rect::new(0., sh - 5., sw, 5.),
            Rect::new(0., 5., 5., sh - 10.),
            Rect::new(sw - 5., 5., 5., sh - 10.),
        ] {
            c.hazard(edge, alpha);
        }
    }
    if !invaders.is_empty() {
        // Where the fighting is, the map says; this says who, and takes us
        // there.
        let r = Rect::new(x, y, w, if fresh { 46. } else { 22. });
        if fresh {
            c.brass(r, true, 61);
        }
        let enamel = if fresh { r.inset(4.) } else { r };
        c.fill(
            enamel,
            rgba(
                if fresh && flash {
                    [196, 38, 26]
                } else {
                    [138, 24, 18]
                },
                255,
            ),
        );
        c.frame(enamel.inset(1.5), 1., rgba(PAPER, 230));
        let head = "UNDER ATTACK";
        let size = if fresh { 19. } else { 13. };
        // Settled, the heading and the names share the one line.
        let lead = if fresh {
            0.
        } else {
            fonts::width(head, Face::Stencil, size) + 12.
        };
        let mut shown = Vec::new();
        let mut used = 0.;
        for &n in &invaders {
            let text = name(n);
            let wide = fonts::width(&text, Face::Figures, 11.5) + 24.;
            if used + wide > enamel.w - 36. - lead && !shown.is_empty() {
                break;
            }
            used += wide;
            shown.push((n, text, wide));
        }
        let more = invaders.len() - shown.len();
        if more > 0 {
            used += 26.;
        }
        let mut at = r.x + (r.w - used - lead) * 0.5;
        let row = if fresh { r.y + 26. } else { r.y + 5. };
        if fresh {
            c.stencil(
                head,
                [r.x + r.w * 0.5, r.y + 4.],
                size,
                rgba(PAPER, 255),
                Align::Centre,
            );
        } else {
            c.stencil(head, [at, r.y + 3.], size, rgba(PAPER, 255), Align::Left);
            at += lead;
        }
        for (n, text, wide) in shown {
            swatch(c, [at + 3., row + 1.], 10., n);
            c.frame(Rect::new(at + 2., row, 12., 12.), 1.5, rgba(PAPER, 255));
            c.figure(text, [at + 18., row], 11.5, PAPER, Align::Left);
            at += wide;
        }
        if more > 0 {
            c.figure(format!("+{more}"), [at + 4., row], 11.5, PAPER, Align::Left);
        }
        c.hit(r, Action::NextDanger);
        y += r.h + 2.;
    }
    if spent {
        let r = Rect::new(x, y, w, 20.);
        c.fill(r, rgba(PAPER, 250));
        c.frame(r.inset(1.5), 1.5, rgba(RED, if flash { 255 } else { 150 }));
        c.stencil(
            "COMMITTED TROOPS SPENT",
            [r.x + r.w * 0.5, r.y + 2.],
            13.,
            rgba(RED, 255),
            Align::Centre,
        );
        c.place(
            r,
            Action::Explain,
            Some("Push the lever up, or our land goes undefended.".to_string()),
            None,
        );
        y += r.h + 2.;
    }
    // One strip for all that is coming at us: the map shows each.
    let incoming = &session.danger.incoming;
    if let Some(first) = incoming.first() {
        let eta = first
            .arrives
            .saturating_sub(world.tick())
            .div_ceil(u64::from(TICKS_PER_SECOND));
        let count = |k: StrikeKind| incoming.iter().filter(|i| i.kind == k).count();
        let mut what = Vec::new();
        for (kind, one, many) in [
            (StrikeKind::Mirv, "MIRV", "WARHEADS"),
            (StrikeKind::Nuke, "NUKE", "NUKES"),
            (StrikeKind::Missile, "MISSILE", "MISSILES"),
        ] {
            match count(kind) {
                0 => {}
                1 => what.push(one.to_string()),
                n => what.push(format!("{n} {many}")),
            }
        }
        let r = Rect::new(x, y, w, 24.);
        c.hazard(r, 255);
        let face = r.inset(3.);
        c.fill(
            face,
            rgba(if flash { [30, 18, 12] } else { [138, 24, 18] }, 255),
        );
        c.stencil(
            &format!("INCOMING: {}", what.join(", ")),
            [face.x + 8., face.y + 1.],
            13.,
            rgba(PAPER, 255),
            Align::Left,
        );
        c.figure(
            format!("{eta}s"),
            [face.x + face.w - 8., face.y],
            17.,
            [255, 214, 120],
            Align::Right,
        );
        c.hit(r, Action::GotoCell(cell_of(world, first.target)));
        y += r.h + 2.;
    }
    // Another's MIRV is news for everyone.
    let far = world.strikes().iter().find(|s| {
        s.kind == StrikeKind::Mirv && s.radius == 0 && s.owner != PLAYER && s.victim != Some(PLAYER)
    });
    if let Some(strike) = far {
        let r = Rect::new(x, y, w, 26.);
        c.fill(r, rgba([34, 22, 16], 245));
        c.frame(r.inset(2.), 1., rgba(PAPER, 200));
        c.stencil(
            &format!(
                "{} FIRES A MIRV AT {}",
                name(strike.owner),
                name(strike.victim.unwrap_or(PLAYER))
            ),
            [r.x + r.w * 0.5, r.y + 4.],
            12.,
            rgba(PAPER, 255),
            Align::Centre,
        );
        y += 30.;
    }
    telegrams(session, c, x, w, y);
}

fn cell_of(world: &World, at: [f32; 2]) -> u32 {
    let map = world.map();
    (at[1] as u32).min(map.height - 1) * map.width + (at[0] as u32).min(map.width - 1)
}

fn telegrams(session: &Session, c: &mut Canvas, x: f32, w: f32, mut y: f32) {
    let world = &session.world;
    let offers = world
        .nations()
        .iter()
        .filter(|n| n.alive && n.id != PLAYER)
        .filter_map(|n| {
            let (by, lapses) = world.relation(PLAYER, n.id).offer?;
            (by == n.id).then_some((n, lapses))
        });
    let w = w.min(350.);
    let x = x + (w.max(350.) - w) * 0.5;
    for (nation, lapses) in offers.take(2) {
        let r = Rect::new(x + 18., y + 4., w - 36., 98.);
        c.paper(r, Sheet::Telegram, Edge::Torn, 70 + u32::from(nation.id));
        c.pin([r.x + r.w * 0.5, r.y + 3.]);
        c.worn("TELEGRAM", [r.x + 12., r.y + 7.], 13., INK);
        let left = lapses.saturating_sub(world.tick()) / u64::from(TICKS_PER_SECOND);
        c.figure(
            format!("{left}s"),
            [r.x + r.w - 12., r.y + 8.],
            12.,
            RED,
            Align::Right,
        );
        swatch(c, [r.x + 12., r.y + 32.], 10., nation.id);
        let renewal = world.allied(PLAYER, nation.id);
        c.worn(
            format!(
                "{} {}",
                nation.name.to_uppercase(),
                if renewal {
                    "WISHES TO RENEW"
                } else {
                    "PROPOSES ALLIANCE"
                }
            ),
            [r.x + 28., r.y + 30.],
            13.,
            INK,
        );
        let terms = if world.at_war(PLAYER, nation.id) {
            "Accepting ends the war between us."
        } else if renewal {
            "Neither attacks the other for longer."
        } else {
            "Neither may attack the other meanwhile."
        };
        c.typed(terms, [r.x + 12., r.y + 47.], 11., INK);
        let half = (r.w - 34.) * 0.5;
        for (i, (text, command)) in [
            ("ACCEPT", Command::AcceptAlliance { from: nation.id }),
            ("DECLINE", Command::RejectAlliance { from: nation.id }),
        ]
        .into_iter()
        .enumerate()
        {
            button(
                c,
                Rect::new(r.x + 12. + i as f32 * (half + 10.), r.y + 65., half, 24.),
                Style::Plain,
                Label {
                    text,
                    refused: check(world, PLAYER, &command).err().map(|e| e.to_string()),
                    ..Label::default()
                },
                Action::Order(command),
            );
        }
        y += 108.;
    }
}

pub fn stamp_row(c: &mut Canvas, at: [f32; 2], stamps: &[(&str, [u8; 3])]) {
    let mut x = at[0];
    for (i, &(text, color)) in stamps.iter().enumerate() {
        let w = text.len() as f32 * 10. + 16.;
        let tilt = if i % 2 == 0 { -0.07 } else { 0.05 };
        c.stamp(text, [x + w * 0.5, at[1]], 14., color, tilt, 235);
        x += w + 8.;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lever_reaches_both_ends_of_its_slot() {
        let track = Rect::new(0., 100., 40., 222.);
        assert_eq!(lever_value(track, 0.), 100);
        assert_eq!(lever_value(track, 111.), 100);
        assert_eq!(lever_value(track, 311.), 1);
        assert_eq!(lever_value(track, 900.), 1);
        assert_eq!(lever_value(track, 211.), 51);
    }

    #[test]
    fn furniture_does_not_overlap_at_the_sizes_supported() {
        for size in [[960., 680.], [1360., 800.], [1920., 1080.], [2194., 1234.]] {
            let l = Layout::new(size, 32);
            let all = [
                l.ledger, l.board, l.lever, l.keys, l.chart, l.tray, l.tape, l.dossier,
            ];
            for (i, a) in all.iter().enumerate() {
                assert!(a.x >= 0. && a.y >= 0. && a.x + a.w <= size[0] && a.y + a.h <= size[1]);
                for b in &all[i + 1..] {
                    assert!(!a.overlaps(b), "{size:?}: {a:?} over {b:?}");
                }
            }
            assert!(l.lever.h >= 200. && l.dossier.h >= 376.);
        }
    }
}
