use super::*;
use atomic::model::ModelRef;

impl Paint<'_> {
    pub(super) fn model_panel(&mut self, e: &Editor, m: &ModelRef, x: f32, solid: bool) {
        let Some(model) = &m.asset else {
            return;
        };
        let l = self.l;
        text(l, x, 454., "ANIMATION", HINT, 11.);
        text(
            l,
            x + 103.,
            454.,
            &short(m.file.trim_start_matches("models/"), 19),
            HINT,
            12.,
        );
        if let Some(clip) = model.clips.get(m.clip) {
            self.button([x, 481., 40., 30.], "‹", Action::Clip(-1));
            let field = [x + 48., 481., 145., 30.];
            inset(l, field, BAR);
            center(l, field, &short(&clip.name, 18), INK);
            self.button([x + 201., 481., 39., 30.], "›", Action::Clip(1));
            self.button(
                [x, 525., 72., 30.],
                if e.animation.paused { "Play" } else { "Pause" },
                Action::Pause,
            );
            let d = clip.duration;
            let t = e.animation.time.min(d);
            text(l, x + 87., 518., &format!("{t:.2} / {d:.2} s"), HINT, 12.);
            let left = x + 86.;
            let played = (t / d.max(0.001) * 150.).round();
            rect(l, [left, 547., 150., 5.], SHADOW, 2.);
            if played > 0. {
                rect(l, [left, 547., played, 4.], AMBER, 1.);
            }
            l.draw_circle((left + played, 549.), 6., color(AMBER));
            self.hits
                .push(([left - 6., 537., 162., 24.], Action::Scrub));
        } else {
            text(l, x, 487., "Static mesh", INK, 15.);
            text(
                l,
                x,
                522.,
                &format!("{} triangles", model.indices.len() / 3),
                HINT,
                12.,
            );
        }
        let status = if m.is_body() {
            "Feet anchored"
        } else if m.first_person {
            "Camera space"
        } else if solid {
            "Collision    Solid"
        } else {
            "Collision    Off"
        };
        text(l, x, 567., status, HINT, 12.);
        if !m.first_person {
            self.hits.push(([x, 562., 124., 26.], Action::Collision));
        }
        text(
            l,
            x + 167.,
            567.,
            &format!("{} clips", model.clips.len()),
            HINT,
            12.,
        );
        let (button, action) = if m.first_person {
            ("Restart", Action::Restart)
        } else {
            ("Duplicate", Action::Duplicate)
        };
        self.button([x, 608., 116., 30.], button, action);
        self.button([x + 124., 608., 116., 30.], "Delete", Action::Delete);
    }
}
