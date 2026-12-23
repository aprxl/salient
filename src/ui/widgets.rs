//! Controls made of the materials, and how numbers are written.

use super::{
    Action,
    canvas::{Align, Canvas, Rect, rgba},
    fonts::{self, Face},
    kit::materials::{BRASS, INK, PAPER, RED},
};
use crate::sound::{Channel, STEPS, Volumes};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// The one thing to do next: a brass plate.
    Primary,
    /// An ordinary order: a ruled box on the paper.
    Plain,
    /// Harm: a red block.
    Danger,
}

/// What a button says.
#[derive(Default)]
pub struct Label<'a> {
    pub text: &'a str,
    /// The keyboard shortcut.
    pub key: &'a str,
    /// Set against the right edge: a price, or why it cannot be done.
    pub aside: String,
    pub note: Option<String>,
    pub refused: Option<String>,
}

pub fn button(c: &mut Canvas, r: Rect, style: Style, label: Label, action: Action) {
    let off = label.refused.is_some();
    let over = c.place(r, action, label.note, label.refused);
    let lift = if over && !off { 1. } else { 0. };
    let r = Rect::new(r.x, r.y - lift, r.w, r.h);
    let (ink, soft) = match style {
        Style::Primary if !off => {
            c.brass(r, false, 7);
            ([38, 24, 8], [70, 48, 18])
        }
        Style::Danger if !off => {
            c.fill(Rect::new(r.x + 2., r.y + 3., r.w, r.h), [20, 8, 4, 90]);
            c.fill(r, rgba(if over { [188, 52, 40] } else { RED }, 255));
            c.frame(r.inset(2.), 1., rgba(PAPER, 190));
            (PAPER, PAPER)
        }
        _ => {
            if over && !off {
                c.fill(Rect::new(r.x + 2., r.y + 3., r.w, r.h), [40, 24, 8, 60]);
                c.fill(r, [252, 242, 212, 235]);
            } else {
                c.fill(r, [255, 248, 222, if off { 30 } else { 90 }]);
            }
            let line = if off { 70 } else { 200 };
            c.frame(r, if off { 1. } else { 1.6 }, rgba(INK, line));
            if off {
                ([128, 108, 86], [150, 66, 50])
            } else {
                (INK, [96, 76, 54])
            }
        }
    };
    let size = (r.h * 0.5).clamp(11., 17.);
    let top = r.y + (r.h - size * 1.3) * 0.5;
    let cap_width = if label.key.is_empty() || off {
        0.
    } else {
        label.key.chars().count() as f32 * 6.6 + 8.
    };
    let text_width = fonts::width(label.text, Face::Stencil, size);
    // Alone, the words and their key sit in the middle of the button.
    let mut x = if label.aside.is_empty() {
        let group = text_width + if cap_width > 0. { cap_width + 7. } else { 0. };
        r.x + ((r.w - group) * 0.5).max(4.)
    } else {
        r.x + 9.
    };
    c.stencil(label.text, [x, top], size, rgba(ink, 255), Align::Left);
    x += text_width + 7.;
    if !label.key.is_empty() && !off {
        let w = cap_width;
        if x + w < r.x + r.w - 4. {
            let cap = Rect::new(x, r.y + r.h * 0.5 - 7.5, w, 15.);
            c.frame(cap, 1., rgba(soft, 170));
            c.figure(label.key, [x + w * 0.5, cap.y], 11., soft, Align::Centre);
        }
    }
    if !label.aside.is_empty() {
        let size = if off { 11. } else { 13. };
        c.figure(
            label.aside,
            [r.x + r.w - 8., r.y + (r.h - size * 1.3) * 0.5],
            size,
            soft,
            Align::Right,
        );
    }
}

/// A word to be chosen among others, ringed in wax pencil when it is.
pub fn choice(c: &mut Canvas, r: Rect, text: &str, chosen: bool, seed: u32, action: Action) {
    let over = c.hit(r, action);
    if over && !chosen {
        c.fill(r.inset(3.), [255, 250, 225, 150]);
    }
    c.text(
        text,
        [r.x + r.w * 0.5, r.y + r.h * 0.5 - 11.],
        Face::Worn,
        17.,
        rgba(INK, if chosen || over { 255 } else { 225 }),
        Align::Centre,
    );
    if chosen {
        c.circled(r.inset(1.), [176, 34, 28, 225], seed);
    }
}

/// A ruled gauge filled to `share`.
pub fn gauge(c: &mut Canvas, r: Rect, share: f32, ink: [u8; 3]) {
    c.fill(r, [88, 66, 40, 55]);
    let w = (r.w - 2.) * share.clamp(0., 1.);
    if w > 0.3 {
        c.fill(Rect::new(r.x + 1., r.y + 1., w, r.h - 2.), rgba(ink, 235));
    }
    for i in 1..10 {
        let x = r.x + r.w * i as f32 / 10.;
        c.fill(Rect::new(x, r.y + r.h - 3., 1., 3.), rgba(INK, 120));
    }
    c.frame(r, 1., rgba(INK, 200));
}

/// Height of [`volumes`] with its rows on one line each, and on two.
pub const VOLUMES: f32 = 126.;
pub const VOLUMES_NARROW: f32 = 178.;

/// The wireless set: a volume for each kind of sound, and mute. Wide, each
/// control is one line; narrow, its name sits over it.
pub fn volumes(c: &mut Canvas, r: Rect, set: &Volumes, wide: bool) {
    c.stencil(
        "WIRELESS SET",
        [r.x, r.y],
        if wide { 17. } else { 15. },
        rgba(INK, 255),
        Align::Left,
    );
    let mute = if wide {
        Rect::new(r.x + r.w - 92., r.y - 3., 92., 24.)
    } else {
        Rect::new(r.x, r.y + r.h - 26., r.w, 24.)
    };
    button(
        c,
        mute,
        if set.muted {
            Style::Danger
        } else {
            Style::Plain
        },
        Label {
            text: if set.muted { "MUTED" } else { "MUTE" },
            ..Label::default()
        },
        Action::Mute,
    );
    c.fill(Rect::new(r.x, r.y + 23., r.w, 1.5), rgba(INK, 180));
    let row = if wide { 33. } else { 40. };
    let rows = [
        (Channel::Ambience, "AMBIENCE"),
        (Channel::Events, "EVENTS"),
        (Channel::Alarms, "ALARMS"),
    ];
    for (i, (channel, name)) in rows.into_iter().enumerate() {
        let y = r.y + 30. + i as f32 * row;
        let level = set.level(channel);
        let (x, y) = if wide {
            c.stencil(name, [r.x, y + 6.], 14., rgba(INK, 255), Align::Left);
            (r.x + 106., y)
        } else {
            c.stencil(name, [r.x, y], 12., rgba(INK, 255), Align::Left);
            (r.x, y + 14.)
        };
        let side = if wide { 26. } else { 22. };
        for (text, by, at) in [("-", -1i8, x), ("+", 1, r.x + r.w - side)] {
            let b = Rect::new(at, y + 1., side, side);
            let over = c.hit(b, Action::Volume(channel, by));
            c.fill(b, [255, 248, 222, if over { 210 } else { 90 }]);
            c.frame(b, 1.4, rgba(INK, 210));
            c.figure(
                text,
                [b.x + b.w * 0.5, b.y + b.h * 0.5 - 11.],
                17.,
                INK,
                Align::Centre,
            );
        }
        let track = Rect::new(x + side + 8., y + 1. + side * 0.5 - 6., 0., 12.);
        let track = Rect::new(track.x, track.y, r.x + r.w - side - 8. - track.x, track.h);
        let share = f32::from(level) / f32::from(STEPS);
        let ink = if set.muted { [128, 108, 86] } else { RED };
        gauge(c, track, share, ink);
        // A brass pointer at the setting.
        let at = track.x + 1. + (track.w - 2.) * share;
        c.brass(Rect::new(at - 3., track.y - 3., 6., 18.), false, 5);
    }
}

/// A small brass key with a lamp, for the clock.
pub fn key(c: &mut Canvas, r: Rect, text: &str, lit: bool, note: &str, action: Action) {
    let over = c.place(r, action, Some(note.to_string()), None);
    let down = if lit { 2. } else { 0. };
    let face = Rect::new(r.x, r.y + down, r.w, r.h - 2.);
    c.brass(face, false, 3 + r.x as u32 % 5);
    if over && !lit {
        c.fill(face.inset(2.), [255, 236, 180, 45]);
    }
    c.disc([face.x + face.w * 0.5, face.y + 6.], 3.2, [40, 20, 6, 255]);
    c.disc(
        [face.x + face.w * 0.5, face.y + 6.],
        2.2,
        if lit {
            [255, 92, 52, 255]
        } else {
            rgba(BRASS, 140)
        },
    );
    c.text(
        text,
        [face.x + face.w * 0.5, face.y + 10.],
        Face::Figures,
        13.,
        [34, 20, 6, 255],
        Align::Centre,
    );
}

/// `12,345`.
pub fn grouped(n: f64) -> String {
    let digits = format!("{}", n.max(0.).floor() as u64);
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    out
}

/// A figure short enough for a column: `950`, `12.3k`, `140k`, `1.2M`.
pub fn brief(n: f64) -> String {
    let n = n.max(0.);
    if n < 1_000. {
        format!("{}", n.floor() as u64)
    } else if n < 99_950. {
        format!("{:.1}k", n / 1_000.)
    } else if n < 999_500. {
        format!("{:.0}k", n / 1_000.)
    } else {
        format!("{:.1}M", n / 1_000_000.)
    }
}

/// Match time as `12:05`.
pub fn clock(ticks: u64) -> String {
    let seconds = ticks / u64::from(salient_sim::balance::TICKS_PER_SECOND);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Share of all land, `4.2%`.
pub fn percent(share: f32) -> String {
    if share < 0.0995 {
        format!("{:.1}%", share * 100.)
    } else {
        format!("{:.0}%", share * 100.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_to_be_read() {
        assert_eq!(grouped(0.), "0");
        assert_eq!(grouped(1234567.9), "1,234,567");
        assert_eq!(brief(999.), "999");
        assert_eq!(brief(12_345.), "12.3k");
        assert_eq!(brief(140_200.), "140k");
        assert_eq!(brief(1_250_000.), "1.2M");
        assert_eq!(clock(7250), "12:05");
    }
}
