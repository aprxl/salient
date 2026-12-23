//! The file on whatever is picked out: a nation, a building, a boat, a tank or
//! a stretch of ground, with what can be done about it and why not.

use super::{
    Action, Aim, View,
    canvas::{Align, Canvas, Rect, rgba, wrap},
    field,
    hud::{self, ink, swatch},
    icons,
    kit::materials::{BLUE, Edge, GREEN, INK, PAPER, RED, Sheet},
    widgets::{Label, Style, brief, button, gauge, grouped, percent},
};
use crate::game::{PLAYER, Session, adapter::Selection};
use salient_sim::{
    BuildingKind, CollapseLimit, Command, FrontReport, Modifier, NationId, OutpostStats, Refusal,
    StrikeKind, Target, UnitKind, Verdict, Waste, World,
    balance::{FLAK_MISSILE, FLAK_NUKE},
    check,
};

/// A few words for a button's edge; the full sentence is in the hover note.
pub fn short(refusal: Refusal) -> &'static str {
    use Refusal::*;
    match refusal {
        NoSharedBorder | PocketOutOfReach => "no land border",
        NotAPocket => "not cut off",
        AlreadyAttacking => "already attacking",
        NotAttacking => "not attacking",
        NoAdjacentWaste => "none adjoins",
        NotEnoughGold => "not enough gold",
        StillBuilding => "work under way",
        NotUpgradable => "cannot upgrade",
        AlreadyOffered => "offer pending",
        AlreadyAllied => "already allied",
        NoPort => "needs a port",
        NotAShore => "no shore here",
        ShoreUnreachable => "no sea route",
        AllBoatsAtSea => "all boats out",
        TooFewTroops => "too few troops",
        CannotLandThere => "cannot land",
        NoCluster => "needs 3 together",
        PortTooSmall => "needs level 2",
        UnitLimit => "at the limit",
        NoSilo => "needs a silo",
        SilosReloading => "reloading",
        OutOfRange => "out of range",
        NoTarget => "no target",
        MatchNotStarted => "not started",
        _ => "not possible",
    }
}

/// The shore nearest `cell` that an expedition could be sent to.
pub fn shore_near(world: &World, cell: u32) -> u32 {
    let map = world.map();
    let (w, h) = (map.width as i64, map.height as i64);
    let (cx, cy) = (i64::from(cell) % w, i64::from(cell) / w);
    let wet = |x: i64, y: i64| {
        x >= 0 && y >= 0 && x < w && y < h && map.terrain[(y * w + x) as usize].is_water()
    };
    let mut best = (i64::MAX, cell);
    for y in (cy - 14).max(0)..=(cy + 14).min(h - 1) {
        for x in (cx - 14).max(0)..=(cx + 14).min(w - 1) {
            let d = (x - cx).pow(2) + (y - cy).pow(2);
            let at = (y * w + x) as u32;
            if d < best.0
                && !wet(x, y)
                && world.owner()[at as usize] != PLAYER
                && (wet(x - 1, y) || wet(x + 1, y) || wet(x, y - 1) || wet(x, y + 1))
            {
                best = (d, at);
            }
        }
    }
    best.1
}

/// The orders at the foot of a file. They are gathered as the file is written
/// and set down last, so that they are always within reach.
enum Order {
    Button {
        style: Style,
        text: String,
        key: String,
        aside: String,
        note: Option<String>,
        refused: Option<String>,
        action: Action,
    },
    /// Words that belong to the button under them.
    Words(Vec<String>),
    /// The all-in strike, behind its guard.
    Mirv {
        cell: u32,
        refused: Option<Refusal>,
        price: f64,
    },
}

/// How hard a file is squeezed to fit its window: 0 is at leisure; 1 sets the
/// report tighter; 2 the buttons too; 3 folds the report to its verdicts.
const FOLDED: u8 = 3;

struct Writer<'c, 'a> {
    c: &'c mut Canvas<'a>,
    x: f32,
    w: f32,
    y: f32,
    detail: u8,
    orders: Vec<Order>,
}

impl Writer<'_, '_> {
    fn title(&mut self, text: &str, sub: &str, nation: Option<NationId>) {
        let mut x = self.x;
        if let Some(n) = nation {
            swatch(self.c, [x, self.y + 5.], 16., n);
            x += 23.;
        }
        let size = if text.chars().count() > 14 { 17. } else { 21. };
        self.c.stencil(
            &text.to_uppercase(),
            [x, self.y],
            size,
            rgba(INK, 255),
            Align::Left,
        );
        self.c.worn(sub, [self.x, self.y + 29.], 12., [74, 56, 38]);
        self.y += 48.;
        self.c
            .fill(Rect::new(self.x, self.y - 3., self.w, 1.5), rgba(INK, 190));
    }

    fn field(&mut self, name: &str, value: impl Into<String>) {
        self.c.typed(name, [self.x, self.y + 1.], 12., INK);
        self.c
            .figure(value, [self.x + self.w, self.y], 14., INK, Align::Right);
        self.y += if self.detail == 0 { 17. } else { 15. };
    }

    fn note(&mut self, text: &str, color: [u8; 3]) {
        for line in wrap(text, (self.w / 7.1) as usize) {
            self.c.worn(line, [self.x, self.y], 12., color);
            self.y += if self.detail == 0 { 15. } else { 13. };
        }
    }

    fn act(&mut self, style: Style, label: Label, action: Action) {
        self.orders.push(Order::Button {
            style,
            text: label.text.to_string(),
            key: label.key.to_string(),
            aside: label.aside,
            note: label.note,
            refused: label.refused,
            action,
        });
    }

    /// The room the gathered orders will take.
    fn orders_height(&self) -> f32 {
        let tight = self.detail >= 2;
        self.orders
            .iter()
            .map(|o| match o {
                Order::Button { .. } => {
                    if tight {
                        25.
                    } else {
                        30.
                    }
                }
                Order::Words(lines) => lines.len() as f32 * 13. + 2.,
                Order::Mirv { .. } => {
                    if tight {
                        32.
                    } else {
                        42.
                    }
                }
            })
            .sum()
    }

    fn set_down_orders(&mut self) {
        let tight = self.detail >= 2;
        for order in std::mem::take(&mut self.orders) {
            match order {
                Order::Button {
                    style,
                    text,
                    key,
                    aside,
                    note,
                    refused,
                    action,
                } => {
                    let tall = if tight { 22. } else { 26. };
                    button(
                        self.c,
                        Rect::new(self.x, self.y + 2., self.w, tall),
                        style,
                        Label {
                            text: &text,
                            key: &key,
                            aside,
                            note,
                            refused,
                        },
                        action,
                    );
                    self.y += tall + if tight { 3. } else { 4. };
                }
                Order::Words(lines) => {
                    self.y += 2.;
                    for line in lines {
                        self.c.worn(line, [self.x, self.y], 12., GREEN);
                        self.y += 13.;
                    }
                }
                Order::Mirv {
                    cell,
                    refused,
                    price,
                } => self.mirv(cell, refused, price),
            }
        }
    }

    fn mirv(&mut self, cell: u32, refusal: Option<Refusal>, price: f64) {
        let tall = if self.detail >= 2 { 27. } else { 34. };
        let guard = Rect::new(self.x, self.y + 3., self.w, tall);
        self.c
            .hazard(guard, if refusal.is_some() { 120 } else { 255 });
        let key = guard.inset(4.);
        let over = self.c.place(
            guard,
            Action::AskMirv(cell),
            Some(format!("The all-in strike: {} gold.", grouped(price))),
            refusal.map(|r| format!("{r} The MIRV costs {} gold.", grouped(price))),
        );
        let face = if refusal.is_some() {
            [128, 92, 80]
        } else if over {
            [204, 48, 34]
        } else {
            [164, 34, 24]
        };
        self.c.fill(key, rgba(face, 255));
        self.c.frame(key.inset(2.), 1., rgba(PAPER, 160));
        let size = (key.h - 4.).min(15.);
        self.c.stencil(
            "MIRV",
            [key.x + 8., key.y + (key.h - size * 1.3) * 0.5],
            size,
            rgba(PAPER, 255),
            Align::Left,
        );
        self.c.figure(
            match refusal {
                Some(r) => short(r).to_string(),
                None => format!("{} gold", brief(price)),
            },
            [key.x + key.w - 8., key.y + (key.h - 16.) * 0.5],
            13.,
            PAPER,
            Align::Right,
        );
        self.y += tall + if self.detail >= 2 { 5. } else { 8. };
    }

    /// A button that gives an order, refused when the world would refuse it.
    fn order(&mut self, session: &Session, style: Style, text: &str, key: &str, command: Command) {
        let refusal = check(&session.world, PLAYER, &command).err();
        let aside = if session.pending(&command) {
            "ordered".to_string()
        } else {
            refusal.map_or(String::new(), |r| short(r).to_string())
        };
        self.act(
            style,
            Label {
                text,
                key,
                aside,
                refused: refusal.map(|r| r.to_string()),
                note: None,
            },
            Action::Order(command),
        );
    }

    /// One front, told from our side: the two committed forces, what is
    /// working for and against, what it has cost and where it is heading.
    fn front(&mut self, session: &Session, attacker: NationId, defender: NationId) {
        let world = &session.world;
        let Some(r) = world.front_report(attacker, defender) else {
            return;
        };
        let attacking = attacker == PLAYER;
        let (ours, theirs) = if attacking {
            (r.attacker_committed, r.defender_committed)
        } else {
            (r.defender_committed, r.attacker_committed)
        };
        let heading = match (r.active, attacking) {
            (false, _) => "IF WE ATTACK",
            (true, true) => "OUR ATTACK",
            (true, false) => "THEIR ATTACK",
        };
        self.c
            .stencil(heading, [self.x, self.y], 14., rgba(INK, 255), Align::Left);
        self.c.figure(
            format!(
                "us {}  them {}",
                brief(f64::from(ours)),
                brief(f64::from(theirs))
            ),
            [self.x + self.w, self.y + 1.],
            12.,
            INK,
            Align::Right,
        );
        self.y += 18.;
        let folded = self.detail >= FOLDED;
        if !folded {
            let bar = Rect::new(self.x, self.y, self.w, 8.);
            let share = ours / (ours + theirs).max(1.);
            self.c.fill(bar, rgba(INK, 90));
            self.c.fill(
                Rect::new(bar.x, bar.y, bar.w * share, bar.h),
                rgba(RED, 255),
            );
            self.c.frame(bar, 1., rgba(INK, 230));
            self.y += 12.;
        }
        let (text, color) = plain_verdict(&r, attacking);
        self.note(&text, color);
        let limit = session.limit(attacker, defender);
        if r.verdict != Verdict::Stalled && !folded {
            let pace = if limit.is_some() {
                r.effective_speed
            } else {
                r.speed
            };
            self.field("Pace", format!("{pace:.1} cells a second"));
        }
        if let Some(limit) = limit {
            let second = world
                .attacks()
                .iter()
                .any(|a| a.attacker != attacker && a.target == Target::Nation(defender));
            self.note(limit_words(limit, attacking, second), [140, 90, 20]);
        }
        if !folded {
            self.modifiers(&r, attacking);
        }
        if r.active && self.detail > 0 {
            let (mine, them) = if attacking {
                (r.attacker_losses, r.defender_losses)
            } else {
                (r.defender_losses, r.attacker_losses)
            };
            self.field(
                if attacking {
                    "Fallen, taken"
                } else {
                    "Fallen, lost"
                },
                format!(
                    "{} / {}, {}",
                    brief(f64::from(mine)),
                    brief(f64::from(them)),
                    grouped(f64::from(r.captured))
                ),
            );
        } else if r.active {
            let (mine, them) = if attacking {
                (r.attacker_losses, r.defender_losses)
            } else {
                (r.defender_losses, r.attacker_losses)
            };
            self.field(
                "Fallen: us / them",
                format!("{} / {}", brief(f64::from(mine)), brief(f64::from(them))),
            );
            self.field(
                if attacking {
                    "Ground taken"
                } else {
                    "Ground lost"
                },
                grouped(f64::from(r.captured)),
            );
        }
        self.y += if self.detail == 0 { 6. } else { 3. };
    }

    /// What helps and hinders: a line each, or run together when squeezed.
    fn modifiers(&mut self, r: &FrontReport, attacking: bool) {
        let squeezed = self.detail > 0;
        let mut at = 0.;
        for m in r.modifiers.iter().take(4) {
            let good = m.helps_attacker == attacking;
            let part = match () {
                () if m.share >= 0.95 => String::new(),
                () if squeezed => format!(" ({:.0}%)", m.share * 100.),
                () => format!(" on {:.0}% of it", m.share * 100.),
            };
            let places = if (m.value - 1.).abs() < 0.1 { 2 } else { 1 };
            let words = format!(
                "{} {} x{:.places$}{part}",
                if good { "+" } else { "-" },
                m.name,
                m.value
            );
            let wide = words.chars().count() as f32 * 6.8;
            if at > 0. && at + wide > self.w {
                self.y += 13.;
                at = 0.;
            }
            self.c.typed(
                words,
                [self.x + at, self.y],
                11.,
                if good { GREEN } else { RED },
            );
            if squeezed {
                at += wide + 10.;
            } else {
                self.y += 14.;
            }
        }
        if at > 0. {
            self.y += 14.;
        }
    }

    fn strikes(&mut self, session: &Session, cell: u32) {
        let world = &session.world;
        if !world
            .buildings()
            .iter()
            .any(|b| b.owner == PLAYER && b.kind == BuildingKind::Silo)
        {
            // One line says it for all three.
            self.act(
                Style::Plain,
                Label {
                    text: "STRIKES",
                    aside: "needs a silo".into(),
                    refused: Some("Missiles and bombs are launched from a silo.".into()),
                    ..Label::default()
                },
                Action::Menu,
            );
            return;
        }
        for (kind, text, key) in [
            (StrikeKind::Missile, "MISSILE", "M"),
            (StrikeKind::Nuke, "NUKE", "N"),
        ] {
            let command = Command::Strike { kind, cell };
            let refusal = check(world, PLAYER, &command).err();
            let price = world.strike_price(PLAYER, kind);
            self.act(
                Style::Plain,
                Label {
                    text,
                    key,
                    aside: refusal
                        .map_or_else(|| format!("{} gold", brief(price)), |r| short(r).into()),
                    refused: refusal.map(|r| r.to_string()),
                    note: Some(format!("{} gold", grouped(price))),
                },
                Action::Order(command),
            );
        }
        // The all-in option sits behind a guard.
        let command = Command::Strike {
            kind: StrikeKind::Mirv,
            cell,
        };
        self.orders.push(Order::Mirv {
            cell,
            refused: check(world, PLAYER, &command).err(),
            price: world.strike_price(PLAYER, StrikeKind::Mirv),
        });
    }
}

/// Why ground goes more slowly than the odds would have it. `second` is
/// whether someone else is attacking the defender too.
fn limit_words(limit: CollapseLimit, attacking: bool, second: bool) -> &'static str {
    use CollapseLimit::*;
    match (limit, attacking, second) {
        (TheirDefence, true, _) => "Their raised defence holds the retreat to a pace.",
        (TheirDefence, false, _) => "Our raised lever is slowing them.",
        (CommitMore, true, _) => "They can only fall back so fast: commit more to press harder.",
        (CommitMore, false, _) => {
            "We can only fall back so fast: they must commit more to press harder."
        }
        (GoodOrder, true, false) => {
            "They fall back in good order: more of our force will not speed this up. A second \
             front, ours or an ally's, would."
        }
        (GoodOrder, true, true) => {
            "They fall back in good order: more of our force will not speed this up."
        }
        (GoodOrder, false, false) => {
            "We fall back in good order: more of their force will not speed this up. A second \
             enemy would."
        }
        (GoodOrder, false, true) => {
            "We fall back in good order: more of their force will not speed this up."
        }
    }
}

/// The front in one sentence, from our side, with the chief reason.
fn plain_verdict(r: &FrontReport, attacking: bool) -> (String, [u8; 3]) {
    let strongest = |helps_attacker: bool| {
        r.modifiers
            .iter()
            .filter(|m| m.helps_attacker == helps_attacker)
            // Too slight to name as the reason.
            .filter(|m| (m.value - 1.).abs() * m.share > 0.08)
            .max_by(|a, b| {
                let weight = |m: &Modifier| (m.value - 1.).abs() * m.share;
                weight(a).total_cmp(&weight(b))
            })
            .map(|m| m.name.to_lowercase())
    };
    let amber = [140, 90, 20];
    if r.verdict == Verdict::Stalled {
        let why = r.stall.unwrap_or("Neither side can move.");
        return match (attacking, strongest(false)) {
            (true, Some(m)) => (format!("Holding: their {m} stops us. {why}"), RED),
            (true, None) => (format!("Holding. {why}"), RED),
            (false, Some(m)) => (format!("We are holding them: our {m} counts."), GREEN),
            (false, None) => ("We are holding them.".into(), GREEN),
        };
    }
    let (words, color) = match (attacking, r.verdict) {
        (true, Verdict::Overrunning) => ("We are overrunning them", GREEN),
        (true, Verdict::Winning) => ("We are winning this", GREEN),
        (true, _) => ("We gain ground slowly", amber),
        (false, Verdict::Overrunning) => ("They are overrunning us", RED),
        (false, Verdict::Winning) => ("They are winning this", RED),
        (false, _) => ("They gain ground slowly", amber),
    };
    let words = if r.active {
        words.to_string()
    } else {
        match r.verdict {
            Verdict::Overrunning => "We would overrun them".into(),
            Verdict::Winning => "We would win this".into(),
            _ => "We would gain ground slowly".into(),
        }
    };
    match strongest(true) {
        Some(m) => (format!("{words}: {m} helps the attack."), color),
        None => (format!("{words}."), color),
    }
}

pub fn draw(view: &View, session: &Session, area: Rect, c: &mut Canvas) {
    let selection = view.state.selection;
    if selection == Selection::None {
        return;
    }
    let world = &session.world;
    // A long file runs down over the tape and tray, so it is drawn above
    // them; never above a question or the menu.
    let over = view.state.confirm.is_none() && !view.state.menu;
    c.pop(over);
    let bottom = c.size[1] - area.y - 8.;
    let foot = area.y + bottom;
    let mark = c.mark();
    let mut w = Writer {
        x: area.x + 14.,
        w: area.w - 28.,
        y: area.y + 10.,
        detail: 0,
        orders: Vec::new(),
        c,
    };
    // Squeeze the file until the report and its orders both fit.
    let shown = loop {
        w.y = area.y + 10.;
        w.orders.clear();
        let shown = match selection {
            Selection::None => false,
            Selection::Nation(id, cell) if id == PLAYER => own(session, &mut w, cell),
            Selection::Nation(id, cell) => foreign(session, &mut w, id, cell),
            Selection::Building(id) => building(session, &mut w, id),
            Selection::Boat(id) => boat(session, &mut w, id),
            Selection::Unit(id) => unit(view, session, &mut w, id),
            Selection::Ground(cell) => ground(session, &mut w, cell),
        };
        if !shown || w.detail >= FOLDED || w.y + w.orders_height() + 8. <= foot {
            break shown;
        }
        w.c.rewind(&mark);
        w.detail += 1;
    };
    if !shown || world.nation(PLAYER).is_none() {
        w.c.pop(false);
        return;
    }
    // Should even the folded report run long, the orders still stay in sight.
    w.y = w.y.min(foot - 8. - w.orders_height());
    w.set_down_orders();
    // A long file may lie over the signals tape below it.
    let height = (w.y + 8. - area.y).clamp(90., bottom);
    let c = w.c;
    let r = Rect::new(area.x, area.y, area.w, height);
    // Heights are kept to steps so that the paper is not redrawn every tick.
    let r = Rect::new(r.x, r.y, r.w, ((r.h / 8.).ceil() * 8.).min(bottom));
    c.paper(r, Sheet::Manila, Edge::Cut, 81);
    let close = Rect::new(r.x + r.w - 24., r.y + 5., 18., 18.);
    c.place(
        close,
        Action::ClosePanel,
        Some("Put the file away (Esc)".into()),
        None,
    );
    c.frame(close, 1., rgba(INK, 180));
    c.line(
        [close.x + 4., close.y + 4.],
        [close.x + 14., close.y + 14.],
        2.,
        rgba(INK, 230),
    );
    c.line(
        [close.x + 14., close.y + 4.],
        [close.x + 4., close.y + 14.],
        2.,
        rgba(INK, 230),
    );
    c.pop(false);
}

fn own(session: &Session, w: &mut Writer, cell: u32) -> bool {
    let world = &session.world;
    let Some(s) = world.stats(PLAYER) else {
        return false;
    };
    let name = world.nation(PLAYER).map_or("", |n| n.name);
    w.title(name, "Our own establishment", Some(PLAYER));
    if world.pocket_at(cell).is_some_and(|p| p.owner == PLAYER) {
        w.note(field::UNDEFENDED, RED);
        w.y += 3.;
    }
    w.field("Committed", brief(f64::from(s.committed)));
    w.field("Held back", brief(f64::from(s.reserve)));
    if s.at_sea >= 1. {
        w.field("At sea", brief(f64::from(s.at_sea)));
    }
    if s.landed >= 1. {
        w.field("Ashore", brief(f64::from(s.landed)));
    }
    w.field("Land held", percent(s.land_share));
    if let Some(p) = world.population_breakdown(PLAYER) {
        w.y += 4.;
        w.c.stencil(
            "THE ARMY'S CAP",
            [w.x, w.y],
            14.,
            rgba(INK, 255),
            Align::Left,
        );
        w.y += 18.;
        let n = |v: f32| brief(f64::from(v));
        if w.detail >= 2 {
            w.field("Population", n(p.population));
            w.field("Army can hold", n(p.max_troops));
        } else {
            w.field("Land", n(p.base + p.land));
            w.field("Cities", n(p.cities));
            if p.city_clusters >= 1. {
                w.field("Metropolis", format!("+{}", n(p.city_clusters)));
            }
            if p.other_buildings >= 1. {
                w.field("Other works", n(p.other_buildings));
            }
            w.field("Population", n(p.population));
            w.field("Called up", percent(p.availability));
            if p.from_bases > 0. {
                w.field("of which bases", percent(p.from_bases));
            }
            w.field("Army can hold", n(p.max_troops));
        }
        w.y += 4.;
    }
    if s.surrounded_by.is_some() {
        w.note("We are surrounded.", RED);
    }
    w.y += 4.;
    let fronts: Vec<_> = world
        .attacks()
        .iter()
        .filter(|a| a.attacker == PLAYER)
        .filter_map(|a| match a.target {
            Target::Nation(t) => Some(t),
            Target::Waste => None,
        })
        .collect();
    for target in fronts.into_iter().take(4) {
        let name = world.nation(target).map_or("?", |n| n.name).to_uppercase();
        w.order(
            session,
            Style::Plain,
            &format!("HALT {name}"),
            "",
            Command::CancelAttack { target },
        );
    }
    if world.is_attacking(PLAYER, Target::Waste) {
        w.order(
            session,
            Style::Plain,
            "STOP CLEARING",
            "C",
            Command::CancelClearWaste,
        );
    } else {
        w.order(
            session,
            Style::Plain,
            "CLEAR WASTE",
            "C",
            Command::ClearWaste,
        );
    }
    true
}

fn foreign(session: &Session, w: &mut Writer, id: NationId, cell: u32) -> bool {
    let world = &session.world;
    let Some(them) = world.nation(id) else {
        return false;
    };
    let Some(s) = world.stats(id) else {
        return false;
    };
    let relation = world.relation(PLAYER, id);
    let border = world.border_length(PLAYER, id);
    let sub = if !them.alive {
        "Fallen"
    } else if world.at_war(PLAYER, id) {
        "At war with us"
    } else if relation.allied() {
        "Our ally"
    } else if border > 0 {
        "Neighbour"
    } else {
        "Foreign power"
    };
    w.title(them.name, sub, Some(id));
    let mut stamps = Vec::new();
    if relation.allied() {
        stamps.push(("ALLIED", GREEN));
    }
    if world.is_traitor(id) {
        stamps.push(("TRAITOR", RED));
    }
    if world.embargoed(PLAYER, id) {
        stamps.push(("EMBARGO", BLUE));
    }
    if !stamps.is_empty() {
        hud::stamp_row(w.c, [w.x, w.y + 9.], &stamps);
        w.y += 26.;
    }
    let ours = world.is_attacking(PLAYER, Target::Nation(id));
    let coming = world.is_attacking(id, Target::Nation(PLAYER));
    // At war, the front matters more than their estate.
    if !(ours || coming) && w.detail < 2 {
        w.field("Troops", brief(f64::from(s.troops)));
        w.field("Land held", percent(s.land_share));
        w.field("Gold", brief(s.gold));
        w.field(
            "Shared border",
            if border == 0 {
                "none".to_string()
            } else {
                grouped(f64::from(border))
            },
        );
    }
    if let Some(until) = relation.allied_until {
        let left = until.saturating_sub(world.tick());
        w.field("Alliance left", super::widgets::clock(left));
    }
    w.y += 4.;
    if !them.alive {
        return true;
    }
    if ours {
        w.front(session, PLAYER, id);
    }
    if coming {
        w.front(session, id, PLAYER);
    }
    if border > 0 && !ours && !coming && !relation.allied() {
        w.front(session, PLAYER, id);
    }
    if let Some(stand) = session.stand(id)
        && !relation.allied()
    {
        let (word, color) = if stand.accepts {
            ("Would sign", GREEN)
        } else {
            ("Would refuse", RED)
        };
        if w.detail < FOLDED {
            w.note(&format!("{word}: \"{}\"", stand.reason), color);
            w.y += 3.;
        }
    }
    // The cheap way in comes first.
    seize(session, w, id, cell);
    let attack = Command::Attack { target: id };
    let betrayal = world.would_betray(PLAYER, &attack).is_some();
    if betrayal {
        w.note(
            "Attacking breaks our alliance. We are branded TRAITOR for 90 \
             seconds and our trade earns half.",
            RED,
        );
        w.y += 3.;
    }
    if world.is_attacking(PLAYER, Target::Nation(id)) {
        w.order(
            session,
            Style::Primary,
            "CALL OFF",
            "X",
            Command::CancelAttack { target: id },
        );
    } else {
        w.order(
            session,
            Style::Danger,
            if betrayal {
                "BETRAY AND ATTACK"
            } else {
                "ATTACK"
            },
            "A",
            Command::Attack { target: id },
        );
    }
    expedition(session, w, cell);
    if relation.offer.is_some_and(|o| o.0 == id) {
        w.order(
            session,
            Style::Primary,
            "ACCEPT ALLIANCE",
            "F",
            Command::AcceptAlliance { from: id },
        );
    } else if relation.allied() {
        w.order(
            session,
            Style::Plain,
            "LEAVE ALLIANCE",
            "F",
            Command::LeaveAlliance { with: id },
        );
    } else {
        w.order(
            session,
            Style::Plain,
            "OFFER ALLIANCE",
            "F",
            Command::OfferAlliance { to: id },
        );
    }
    if relation.embargo_by(PLAYER, id) {
        w.order(
            session,
            Style::Plain,
            "LIFT TRADE BAN",
            "T",
            Command::LiftEmbargo { target: id },
        );
    } else {
        w.order(
            session,
            Style::Plain,
            "BAN TRADE",
            "T",
            Command::Embargo { target: id },
        );
    }
    w.strikes(session, cell);
    true
}

/// The order for one undefended pocket of theirs, when the file was opened
/// on one: what it is, and what taking it would cost.
fn seize(session: &Session, w: &mut Writer, id: NationId, cell: u32) {
    let world = &session.world;
    let Some(pocket) = world.pocket_at(cell).filter(|p| p.owner == id) else {
        return;
    };
    let command = Command::Seize { cell };
    let refusal = check(world, PLAYER, &command).err();
    let estimate = world.seize_estimate(PLAYER, cell);
    let terms = estimate.map_or(String::new(), |e| {
        format!(
            " About {:.0}s and {} troops.",
            e.seconds,
            brief(f64::from(e.troops))
        )
    });
    let words = format!("{} cells, undefended.{terms}", pocket.cells);
    w.orders
        .push(Order::Words(wrap(&words, (w.w / 7.1) as usize)));
    let under_way = refusal == Some(Refusal::AlreadyAttacking);
    w.act(
        Style::Danger,
        Label {
            text: if world.allied(PLAYER, id) {
                "BETRAY AND SEIZE"
            } else {
                "SEIZE POCKET"
            },
            key: "V",
            aside: match refusal {
                _ if under_way || session.pending(&command) => "ordered".into(),
                Some(r) => short(r).into(),
                None => estimate.map_or(String::new(), |e| format!("{:.0}s", e.seconds)),
            },
            refused: refusal.map(|r| r.to_string()),
            note: Some("Takes this pocket and stops at its edge. Still an act of war.".into()),
        },
        Action::Order(command),
    );
}

fn expedition(session: &Session, w: &mut Writer, cell: u32) {
    let world = &session.world;
    let shore = shore_near(world, cell);
    let command = Command::LaunchBoat {
        cell: shore,
        percent: None,
    };
    let refusal = check(world, PLAYER, &command).err();
    w.act(
        Style::Plain,
        Label {
            text: "EXPEDITION",
            key: "B",
            aside: refusal.map_or_else(
                || format!("{} men", brief(f64::from(world.boat_load(PLAYER, None)))),
                |r| short(r).into(),
            ),
            refused: refusal.map(|r| r.to_string()),
            note: Some("Send troops by sea to the nearest shore here".into()),
        },
        Action::Order(command),
    );
}

fn building(session: &Session, w: &mut Writer, id: u32) -> bool {
    let world = &session.world;
    let Some(b) = world.building(id).copied() else {
        return false;
    };
    let ours = b.owner == PLAYER;
    let owner = world.nation(b.owner).map_or("?", |n| n.name);
    let sub = if ours {
        "Ours".to_string()
    } else {
        format!("Belongs to {owner}")
    };
    w.title(b.kind.name(), &sub, Some(b.owner));
    icons::building(
        w.c,
        b.kind,
        [w.x + w.w - 16., w.y - 28.],
        28.,
        rgba(ink(b.owner), 255),
    );
    w.field("Level", b.level.to_string());
    if b.kind == BuildingKind::Silo && b.level > 0 {
        let left = b.reload_until.saturating_sub(world.tick());
        w.field(
            "Silo",
            if left == 0 {
                "loaded".to_string()
            } else {
                format!("reloading {}", super::widgets::clock(left))
            },
        );
        for (kind, label) in [
            (StrikeKind::Missile, "Missile reload"),
            (StrikeKind::Nuke, "Nuke reload"),
        ] {
            if let Some(seconds) = world.silo_reload(b.id, kind) {
                w.field(label, format!("{seconds:.0}s"));
            }
        }
        w.note("Silos close together reload faster.", [74, 56, 38]);
    }
    if let Some(ready) = b.ready_at {
        let left = ready.saturating_sub(world.tick());
        w.field("Work under way", format!("{}s", left.div_ceil(10)));
        let total = salient_sim::balance::build_seconds(b.kind) as f32 * 10.;
        gauge(
            w.c,
            Rect::new(w.x, w.y, w.w, 9.),
            1. - left as f32 / total,
            GREEN,
        );
        w.y += 16.;
    }
    if let Some((name, gives)) = field::cluster_words(b.kind) {
        let title = field::cluster_title(b.kind).unwrap_or(name);
        if b.clustered {
            w.note(&format!("Part of {name}: {gives}."), GREEN);
        } else if b.boosted {
            w.note(&format!("Beside the {title}, and lifted by it."), GREEN);
        } else if ours {
            let preview = world.cluster_preview(b.owner, b.kind, b.cell);
            w.note(
                &format!("{} of 3 toward {name}.", preview.count.min(2)),
                [74, 56, 38],
            );
        }
    }
    if let Some((now, next)) = world.outpost_stats(id) {
        outpost(w, now, next);
    }
    if b.kind == BuildingKind::FlakTower {
        flak(w, b.level);
    } else if field::cluster_words(b.kind).is_none() {
        w.note("No bonus for standing together.", [74, 56, 38]);
    }
    if ours
        && b.kind.upgradable()
        && let Some(line) = hud::gain_words(world.upgrade_gain(id))
    {
        w.note(&format!("Next level: {line}."), GREEN);
    }
    // A tower's own lines have said it already.
    if w.detail < 2 && b.kind != BuildingKind::FlakTower {
        w.note(hud::purpose(b.kind), [74, 56, 38]);
    }
    w.y += 4.;
    if !ours {
        w.act(
            Style::Plain,
            Label {
                text: "THEIR FILE",
                ..Label::default()
            },
            Action::Select(Selection::Nation(b.owner, b.cell)),
        );
        w.strikes(session, b.cell);
        return true;
    }
    if b.kind.upgradable() {
        let command = Command::Upgrade { id };
        let refusal = check(world, PLAYER, &command).err();
        let cost = world.upgrade_cost(id).unwrap_or(0.);
        w.act(
            Style::Primary,
            Label {
                text: "UPGRADE",
                key: "U",
                aside: match refusal {
                    Some(r) => short(r).into(),
                    None => format!("{} gold", brief(cost)),
                },
                refused: refusal.map(|r| format!("{r} It costs {} gold.", grouped(cost))),
                note: None,
            },
            Action::Order(command),
        );
    }
    let unit = match b.kind {
        BuildingKind::Outpost => Some((UnitKind::Tank, "BUY TANK")),
        BuildingKind::Port => Some((UnitKind::Warship, "BUY WARSHIP")),
        _ => None,
    };
    if let Some((kind, text)) = unit {
        let command = Command::BuyUnit { kind, at: id };
        let refusal = check(world, PLAYER, &command).err();
        w.act(
            Style::Plain,
            Label {
                text,
                key: "Y",
                aside: match refusal {
                    Some(r) => short(r).into(),
                    None => format!("{} gold", brief(kind.price())),
                },
                refused: refusal.map(|r| format!("{r} It costs {} gold.", grouped(kind.price()))),
                note: Some(format!(
                    "{} of {} in service",
                    world.unit_count(PLAYER, kind),
                    world.unit_limit(PLAYER, kind)
                )),
            },
            Action::Order(command),
        );
    }
    w.order(
        session,
        Style::Plain,
        "DEMOLISH",
        "DEL",
        Command::Demolish { id },
    );
    true
}

/// How well an outpost of this level holds, and the next one would.
fn outpost(w: &mut Writer, now: OutpostStats, next: Option<OutpostStats>) {
    w.field("Reach", format!("{:.0} cells", now.reach));
    w.field("Attacker's odds", format!("divided by {}", now.odds));
    w.field("Ground falls", format!("{} times slower", now.hold));
    w.field("Destroyed by", format!("{} tank hits", now.hits));
    if let Some(next) = next {
        w.note(
            &format!(
                "Level {}: reach {:.0}, odds by {}, {} times slower, {} tank hits.",
                next.level, next.reach, next.odds, next.hold, next.hits
            ),
            GREEN,
        );
    }
    w.note(
        "One missile or nuke destroys any level. A Flak Tower protects it.",
        [74, 56, 38],
    );
}

/// What a Flak Tower of this level stops, and the next one would.
fn flak(w: &mut Writer, level: u32) {
    // One still going up is described as it will first stand.
    let at = (level.max(1) as usize - 1).min(FLAK_MISSILE.len() - 1);
    let chance = |c: f32| {
        if c > 0. {
            format!("{:.0}%", c * 100.)
        } else {
            "never".to_string()
        }
    };
    w.field("Stops a missile", chance(FLAK_MISSILE[at]));
    w.field("Stops a nuke", chance(FLAK_NUKE[at]));
    if at + 1 < FLAK_MISSILE.len() {
        w.note(
            &format!(
                "Level {}: {} of missiles, {} of nukes.",
                at + 2,
                chance(FLAK_MISSILE[at + 1]),
                chance(FLAK_NUKE[at + 1])
            ),
            GREEN,
        );
    }
    w.note(
        "MIRVs cannot be stopped. Towers do not add up: the best in reach rolls \
         once. Their areas merge.",
        [74, 56, 38],
    );
}

fn boat(session: &Session, w: &mut Writer, id: u32) -> bool {
    let world = &session.world;
    let Some(boat) = world.boat(id) else {
        return false;
    };
    let ours = boat.owner == PLAYER;
    let owner = world.nation(boat.owner).map_or("?", |n| n.name);
    w.title("Expedition", owner, Some(boat.owner));
    w.field("Troops aboard", brief(f64::from(boat.troops)));
    w.field("Heading", if boat.returning { "home" } else { "outward" });
    w.y += 4.;
    if ours {
        w.order(
            session,
            Style::Plain,
            "RECALL",
            "R",
            Command::RecallBoat { id },
        );
    }
    true
}

fn unit(view: &View, session: &Session, w: &mut Writer, id: u32) -> bool {
    let world = &session.world;
    let Some(unit) = world.unit(id) else {
        return false;
    };
    let ours = unit.owner == PLAYER;
    let owner = world.nation(unit.owner).map_or("?", |n| n.name);
    let title = match unit.kind {
        _ if ours => view.state.hand.name(unit),
        UnitKind::Tank => "Tank column".into(),
        UnitKind::Warship => "Warship".into(),
    };
    w.title(&title, owner, Some(unit.owner));
    w.field("Strength", format!("{:.0}%", unit.health.max(0.)));
    gauge(w.c, Rect::new(w.x, w.y, w.w, 9.), unit.health / 100., GREEN);
    w.y += 16.;
    let report = world.unit_report(id);
    if let Some(r) = &report {
        w.field("Reach", format!("{:.0} cells", r.radius));
        w.y += 3.;
        let prey = world
            .unit(id)
            .and_then(|u| world.unit(u.chasing?))
            .and_then(|p| Some((world.nation(p.owner)?.name, p.kind)));
        match prey {
            Some((whose, kind)) if ours => {
                let what = match kind {
                    UnitKind::Tank => "tank",
                    UnitKind::Warship => "warship",
                };
                w.note(&format!("Chasing {whose}'s {what}."), INK);
            }
            _ => w.note(r.text, INK),
        }
    }
    w.y += 4.;
    if ours {
        w.note(
            match unit.kind {
                UnitKind::Tank => "Right click ground or an enemy to send it, or drag it.",
                UnitKind::Warship => "Right click water near a coast, or drag it there.",
            },
            [74, 56, 38],
        );
        w.y += 3.;
        w.act(
            Style::Primary,
            Label {
                text: "MOVE",
                key: "G",
                ..Label::default()
            },
            Action::Aim(Aim::March(id)),
        );
    } else {
        let [x, y] = unit.position;
        let cell = y as u32 * world.map().width + x as u32;
        w.strikes(session, cell);
    }
    true
}

fn ground(session: &Session, w: &mut Writer, cell: u32) -> bool {
    let world = &session.world;
    let Some(&waste) = world.waste().get(cell as usize) else {
        return false;
    };
    let water = world.map().terrain[cell as usize].is_water();
    let (title, sub) = match waste {
        _ if water => ("Open water", "Belongs to nobody"),
        Waste::None => ("Unclaimed land", "Taken by expansion, or by sea"),
        Waste::Wasteland => ("Wasteland", "Must be cleared by order"),
        Waste::Nuclear => ("Nuclear waste", "Slow and deadly to clear"),
    };
    w.title(title, sub, None);
    w.note(&format!("{:?}", world.map().terrain[cell as usize]), INK);
    w.y += 4.;
    if water {
        return true;
    }
    if waste != Waste::None {
        w.order(
            session,
            Style::Primary,
            "CLEAR WASTE",
            "C",
            Command::ClearWaste,
        );
    }
    expedition(session, w, cell);
    w.strikes(session, cell);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_limit_says_its_own_thing_from_either_side() {
        use CollapseLimit::*;
        let mut said = Vec::new();
        for limit in [TheirDefence, CommitMore, GoodOrder] {
            for attacking in [true, false] {
                said.push(limit_words(limit, attacking, false));
            }
        }
        // A second front already open is not suggested again.
        for attacking in [true, false] {
            said.push(limit_words(GoodOrder, attacking, true));
        }
        for (i, words) in said.iter().enumerate() {
            assert!(!said[..i].contains(words), "said twice: {words}");
        }
    }
}
