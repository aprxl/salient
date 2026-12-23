use super::*;
use atomic::controller::Setting::*;

type Control = (Setting, &'static str, &'static str);
const SECTIONS: &[(&str, &[Control])] = &[
    (
        "MOVEMENT",
        &[
            (WalkSpeed, "Walk speed", "m/s"),
            (SprintSpeed, "Sprint speed", "m/s"),
            (CrouchSpeed, "Crouch speed", "m/s"),
            (Acceleration, "Acceleration", "m/s²"),
            (Braking, "Braking", "m/s²"),
            (SprintRamp, "Sprint ramp", "s"),
            (CrouchTime, "Crouch time", "s"),
        ],
    ),
    (
        "JUMP",
        &[
            (JumpHeight, "Height", "m"),
            (Gravity, "Gravity", "m/s²"),
            (AirControl, "Air control", "m/s²"),
        ],
    ),
    (
        "LEAN",
        &[
            (LeanAngle, "Angle", "°"),
            (LeanReach, "Reach", "m"),
            (LeanTime, "Lean time", "s"),
        ],
    ),
    (
        "CAMERA",
        &[
            (BobStrength, "Bob strength", "%"),
            (BobCadence, "Bob cadence", "%"),
            (Sensitivity, "Sensitivity", "%"),
        ],
    ),
];

impl Paint<'_> {
    pub(super) fn tabs(&mut self, e: &Editor) {
        let x = e.layout.size[0] - PANEL_WIDTH;
        let l = self.l;
        rect(l, [x, 103., PANEL_WIDTH, 1.], LINE, 0.);
        for (player, label, left) in [(false, "Inspector", x + 16.), (true, "Player", x + 137.)] {
            let r = [left, 53., 116., 50.];
            let selected = e.player_tab == player;
            let tint = if selected {
                AMBER
            } else if contains(r, self.mouse) {
                INK
            } else {
                HINT
            };
            text(l, left + 8., 68., label, tint, 14.);
            if selected {
                rect(l, [left, 101., 116., 3.], AMBER, 1.);
            }
            self.hits.push((r, Action::ShowPlayer(player)));
        }
        let key = [x + 211., 67., 34., 22.];
        inset(l, key, BAR);
        center(l, key, "F4", HINT);
    }

    pub(super) fn player(&mut self, e: &Editor) {
        let [w, h] = e.layout.size;
        let x = w - PANEL_WIDTH;
        let l = self.l;
        let (top, bottom) = if e.play_panel {
            rect(l, [x, 0., PANEL_WIDTH, h], PANEL, 0.);
            rect(l, [x, 0., 1., h], LINE, 0.);
            rect(l, [x, 51., PANEL_WIDTH, 1.], LINE, 0.);
            text(l, x + 16., 16., "Player", AMBER, 15.);
            self.button(
                [x + 157., 11., 104., 30.],
                "Close    F4",
                Action::ShowPlayer(false),
            );
            (52., h)
        } else {
            (104., h - 30.)
        };
        let header = if bottom - top >= 620. { 25. } else { 20. };
        let row = ((bottom - top - 62. - header * SECTIONS.len() as f32)
            / Setting::ALL.len() as f32)
            .floor()
            .min(32.);
        let mut y = top + 6.;
        for &(name, params) in SECTIONS {
            text(l, x + 16., y + 2., name, AMBER, 11.);
            rect(l, [x + 116., y + 10., 145., 1.], LINE, 0.);
            y += header;
            for &(key, label, unit) in params {
                self.parameter(e, key, label, unit, y, row);
                y += row;
            }
        }
        rect(l, [x + 17., bottom - 53., 244., 1.], LINE, 0.);
        text(l, x + 17., bottom - 37., "Session only", HINT, 12.);
        self.button(
            [x + 127., bottom - 43., 134., 30.],
            "Restore defaults",
            Action::Defaults,
        );
    }

    fn parameter(&mut self, e: &Editor, key: Setting, label: &str, unit: &str, y: f32, row: f32) {
        let l = self.l;
        let x = e.layout.size[0] - PANEL_WIDTH;
        let (left, width) = e.layout.slider();
        let r = e.settings.range(key);
        let value = e.settings[key];
        let fraction = (value - r.min) / (r.max - r.min).max(f32::EPSILON);
        let mid = y + (row / 2.).floor();
        let hit = [left - 8., y, width + 16., row];
        let hot = contains(hit, self.mouse) || e.slider.is_some_and(|(active, _)| active == key);
        let tint = if hot { 0xffdeae } else { AMBER };
        text(
            l,
            x + 16.,
            mid - 9.,
            label,
            if hot { tint } else { INK },
            13.,
        );
        rect(l, [left, mid - 2., width, 4.], SHADOW, 2.);
        let filled = (width * fraction).round();
        if filled > 0. {
            rect(l, [left, mid - 2., filled, 4.], tint, 1.);
        }
        l.draw_circle((left + filled, mid), if hot { 6. } else { 5. }, color(tint));
        self.hits.push((hit, Action::Slide(key)));

        let number = e
            .number
            .as_ref()
            .filter(|n| n.field == Numeric::Player(key));
        let height = (row - 4.).min(24.);
        let field = [x + 186., mid - (height / 2.).floor(), 48., height];
        inset(l, field, if number.is_some() { WARM } else { BAR });
        let display = if let Some(n) = number {
            let start = n.text.len().saturating_sub(6);
            n.text[start..].to_string()
        } else if value.fract() == 0. && r.step >= 0.5 {
            format!("{value:.0}")
        } else {
            format!("{value:.2}")
        };
        center(
            l,
            field,
            &display,
            if number.is_some() || contains(field, self.mouse) {
                AMBER
            } else {
                INK
            },
        );
        text(l, x + 239., mid - 8., unit, HINT, 12.);
        self.hits.push((field, Action::Tune(key)));
    }
}
