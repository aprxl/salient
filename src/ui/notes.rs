//! Staff notes: a word from the general staff when something first matters.
//! Each is shown until it is put away or acted on, and only once per run.

use super::{
    Action, View,
    canvas::{Align, Canvas, Rect, rgba, wrap},
    field,
    hud::Layout,
    kit::materials::{Edge, INK, RED, Sheet},
    widgets,
};
use crate::game::{PLAYER, Session, adapter::Selection};
use salient_sim::{BuildingKind, Command, check, map::Map};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    Expansion,
    Building,
    Lever,
    Border,
    Invasion,
    Island,
}

impl Note {
    pub fn title(self) -> &'static str {
        match self {
            Note::Expansion => "OPEN GROUND",
            Note::Building => "THE QUARTERMASTER",
            Note::Lever => "THE LEVER",
            Note::Border => "NEIGHBOURS",
            Note::Invasion => "THEY ARE OVER THE LINE",
            Note::Island => "ACROSS THE WATER",
        }
    }

    fn words(self, session: &Session) -> String {
        match self {
            Note::Expansion => "Unclaimed ground is taken for us without orders. More troops \
                                and a longer frontier take it faster. We need only watch, \
                                and spend the gold."
                .into(),
            Note::Building => "We can afford a work. Pick one on the tray, or press 1 to 9, \
                               then click our own ground. Factories and markets earn; banks \
                               let us hold more."
                .into(),
            Note::Lever => {
                let set = session.commitment().min(100);
                format!(
                    "{set}% of our troops may be spent attacking and defending. The other \
                     {}% stay home and are never lost.",
                    100 - set
                )
            }
            Note::Border => "We now share a frontier. Click their land to weigh their \
                             strength. From that file we may offer an alliance, or attack \
                             (A). Nothing is taken from them without our order."
                .into(),
            Note::Invasion => "Only the troops the lever allows will fight. Raise it to \
                               hold harder, build outposts near the front, and remember \
                               that ground near home is dear to take."
                .into(),
            Note::Island => "There is an island within reach of our port. Click its shore \
                             and press B to send an expedition. Others will want it too."
                .into(),
        }
    }

    fn bit(self) -> u8 {
        1 << self as u8
    }
}

#[derive(Debug, Default)]
pub struct Notes {
    /// Turned off on the opening order.
    pub off: bool,
    read: u8,
    pub current: Option<Note>,
    /// The folded note the player has asked to read.
    pub unfolded: Option<Note>,
}

/// What is true of the match, as far as the notes care.
#[derive(Clone, Copy, Default)]
pub struct Facts {
    pub seconds: f32,
    pub affordable: bool,
    pub has_work: bool,
    pub frontier: bool,
    pub invaded: bool,
    pub island: bool,
}

impl Notes {
    pub fn read(&self, note: Note) -> bool {
        self.read & note.bit() != 0
    }

    /// Put a note away for good.
    pub fn dismiss(&mut self, note: Note) {
        self.read |= note.bit();
        if self.current == Some(note) {
            self.current = None;
        }
    }

    /// Choose what to show, given what is true now.
    pub fn consider(&mut self, facts: Facts) {
        if self.off {
            self.current = None;
            return;
        }
        if facts.has_work {
            self.dismiss(Note::Building);
        }
        // A warning no longer true is withdrawn, to be given another time.
        if self.current == Some(Note::Invasion) && !facts.invaded {
            self.current = None;
        }
        if facts.invaded && !self.read(Note::Invasion) {
            self.current = Some(Note::Invasion);
            return;
        }
        // The first word is only for the opening; it does not hold up the rest.
        if self.current == Some(Note::Expansion) && facts.seconds > 20. {
            self.dismiss(Note::Expansion);
        }
        if self.current.is_some() {
            return;
        }
        let due = [
            (Note::Expansion, facts.seconds > 1.),
            (Note::Island, facts.island),
            (Note::Border, facts.frontier),
            (Note::Building, facts.affordable && facts.seconds > 8.),
            (Note::Lever, facts.seconds > 25.),
        ];
        self.current = due
            .into_iter()
            .find(|&(note, now)| now && !self.read(note))
            .map(|(note, _)| note);
    }
}

/// A shore cell on each island: the small bodies of land on `map`.
pub fn islands(map: &Map) -> Vec<u32> {
    let (w, h) = (map.width as usize, map.height as usize);
    let land: Vec<bool> = map.terrain.iter().map(|t| !t.is_water()).collect();
    let most = land.iter().filter(|&&l| l).count() / 25;
    let mut seen = vec![false; w * h];
    let mut found = Vec::new();
    let mut open = Vec::new();
    for start in 0..w * h {
        if !land[start] || seen[start] {
            continue;
        }
        let (mut size, mut shore) = (0usize, None);
        seen[start] = true;
        open.push(start);
        while let Some(i) = open.pop() {
            size += 1;
            let (x, y) = (i % w, i / w);
            let around = [
                (x > 0).then(|| i - 1),
                (x + 1 < w).then(|| i + 1),
                (y > 0).then(|| i - w),
                (y + 1 < h).then(|| i + w),
            ];
            for j in around.into_iter().flatten() {
                if !land[j] {
                    shore = Some(i as u32);
                } else if !seen[j] {
                    seen[j] = true;
                    open.push(j);
                }
            }
        }
        if (12..=most).contains(&size)
            && let Some(shore) = shore
        {
            found.push(shore);
        }
    }
    found
}

/// Whether one of `islands` is unclaimed and a boat of ours could sail there.
pub fn island_in_reach(session: &Session, islands: &[u32]) -> bool {
    let world = &session.world;
    let have_port = world
        .buildings()
        .iter()
        .any(|b| b.owner == PLAYER && b.kind == BuildingKind::Port);
    have_port
        && islands.iter().any(|&cell| {
            let order = Command::LaunchBoat {
                cell,
                percent: None,
            };
            world.owner()[cell as usize] == 0 && check(world, PLAYER, &order).is_ok()
        })
}

/// Where a note goes.
#[derive(Debug, PartialEq)]
enum Spot {
    Open(Rect),
    /// A tab carrying only its title.
    Folded(Rect),
}

const WIDE: f32 = 208.;

/// Beside the roster in a roomy window; otherwise, or where that would lie
/// over our buildings, at the left edge; folded if it would cover them there
/// too. A note the player unfolded is shown wherever there is least in the way.
fn place(
    window: [f32; 2],
    height: f32,
    anchor: Rect,
    tape: Rect,
    ours: &[Rect],
    unfolded: bool,
) -> Spot {
    let clear = |r: &Rect| !ours.iter().any(|s| s.overlaps(r));
    let beside = Rect::new(anchor.x - WIDE - 10., anchor.y + 16., WIDE, height);
    let aside = Rect::new(tape.x, tape.y - 14. - height, WIDE, height);
    let roomy = window[0] >= 1100. && window[1] >= 650.;
    if roomy && clear(&beside) {
        Spot::Open(beside)
    } else if unfolded || clear(&aside) {
        Spot::Open(aside)
    } else {
        Spot::Folded(Rect::new(tape.x, tape.y - 30., WIDE, 22.))
    }
}

/// Draw the current note where it hides nothing of ours.
pub fn draw(view: &View, session: &Session, layout: &Layout, anchor: Rect, c: &mut Canvas) {
    let Some(note) = view.state.notes.current else {
        return;
    };
    if view.state.aim.is_some() {
        return;
    }
    let lines = wrap(&note.words(session), 26);
    let height = 74. + lines.len() as f32 * 14.;
    let ours = field::own_signs(view, session, c.scale);
    let unfolded = view.state.notes.unfolded == Some(note);
    let mut spot = place(c.size, height, anchor, layout.tape, &ours, unfolded);
    // With danger about, a note waits as a tab unless it is asked for.
    let danger = !session.danger.invasions.is_empty() || !session.danger.incoming.is_empty();
    if danger && !unfolded {
        spot = Spot::Folded(Rect::new(layout.tape.x, layout.tape.y - 30., WIDE, 22.));
    }
    // At the left edge an open file has the room to itself.
    let (Spot::Open(at) | Spot::Folded(at)) = spot;
    if at.x == layout.tape.x && view.state.selection != Selection::None {
        return;
    }
    let r = match spot {
        Spot::Open(r) => r,
        Spot::Folded(r) => {
            c.paper(r, Sheet::Plain, Edge::Cut, 63);
            if c.place(r, Action::NoteOpen(note), None, None) {
                c.fill(r, [255, 250, 225, 70]);
            }
            c.stencil(
                &format!("+ {}", note.title()),
                [r.x + 10., r.y + 3.],
                12.,
                rgba(RED, 255),
                Align::Left,
            );
            return;
        }
    };
    c.paper(r, Sheet::Plain, Edge::Torn, 63);
    c.text(
        "STAFF NOTE",
        [r.x + 12., r.y + 6.],
        super::fonts::Face::Worn,
        11.,
        rgba([92, 70, 48], 255),
        Align::Left,
    );
    c.stencil(
        note.title(),
        [r.x + 12., r.y + 20.],
        15.,
        rgba(RED, 255),
        Align::Left,
    );
    for (i, line) in lines.into_iter().enumerate() {
        c.typed(line, [r.x + 12., r.y + 43. + i as f32 * 14.], 11., INK);
    }
    widgets::button(
        c,
        Rect::new(r.x + r.w - 92., r.y + r.h - 28., 80., 22.),
        widgets::Style::Plain,
        widgets::Label {
            text: "GOT IT",
            ..widgets::Label::default()
        },
        Action::NoteDone(note),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_moves_aside_or_folds_rather_than_cover_our_buildings() {
        // A window at 150% scaling, and the base in the middle of it.
        let window = [907., 533.];
        let layout = Layout::new(window, 12);
        let place = |ours: &[Rect], unfolded| {
            place(window, 150., layout.lever, layout.tape, ours, unfolded)
        };
        let middle = Rect::new(430., 240., 120., 100.);
        let Spot::Open(r) = place(&[middle], false) else {
            panic!("there is room at the side");
        };
        assert!(!r.overlaps(&middle));
        assert!(r.y > layout.ledger.y + layout.ledger.h);
        let left = Rect::new(40., 260., 44., 62.);
        let Spot::Folded(tab) = place(&[middle, left], false) else {
            panic!("it should fold");
        };
        assert!(tab.h < 30. && !tab.overlaps(&left));
        assert!(matches!(place(&[middle, left], true), Spot::Open(_)));
    }

    #[test]
    fn each_note_is_given_once_and_invasion_jumps_the_queue() {
        let mut notes = Notes::default();
        let mut facts = Facts {
            seconds: 2.,
            ..Facts::default()
        };
        notes.consider(facts);
        assert_eq!(notes.current, Some(Note::Expansion));
        facts.invaded = true;
        notes.consider(facts);
        assert_eq!(notes.current, Some(Note::Invasion));
        notes.dismiss(Note::Invasion);
        notes.consider(facts);
        assert_eq!(notes.current, Some(Note::Expansion));
        facts.seconds = 30.;
        notes.consider(facts);
        assert_eq!(notes.current, Some(Note::Lever));
        notes.dismiss(Note::Lever);
        notes.consider(facts);
        assert_eq!(notes.current, None);
        notes.off = true;
        facts.frontier = true;
        notes.consider(facts);
        assert_eq!(notes.current, None);
    }
}
