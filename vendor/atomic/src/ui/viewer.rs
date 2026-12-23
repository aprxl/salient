use super::*;
use crate::editor::viewer::{Command::*, Viewer};

impl Paint<'_> {
    pub(super) fn viewer(&mut self, e: &Editor, v: &Viewer) {
        let [w, h] = e.layout.size;
        let [left, _, width, _] = e.layout.studio();
        let l = self.l;
        let entry = v.entry();
        let model = &entry.asset;
        let action = Action::Browse;
        rect(l, [0., 0., w, 52.], BAR, 0.);
        rect(l, [0., 52., left, h - 82.], PANEL, 0.);
        rect(l, [left, h - 136., width, 106.], PANEL, 0.);
        rect(l, [left - 1., 52., 1., h - 82.], LINE, 0.);
        rect(l, [0., h - 30., w, 30.], BAR, 0.);
        l.draw_polygon(
            &[(17., 35.), (27., 15.), (34., 15.), (24., 35.)],
            color(AMBER),
        );
        l.draw_polygon(&[(29., 35.), (35., 24.), (41., 35.)], color(AMBER));
        text(l, 51., 14., "ATOMIC", INK, 16.);
        text(l, 135., 16., "/", HINT, 13.);
        text(l, 155., 16., "Model viewer", INK, 14.);
        self.button([w - 252., 11., 100., 30.], "Open GLB", action(Open));
        self.button([w - 142., 11., 126., 30.], "Scene     Esc", action(Back));
        text(l, 16., 70., "Models", INK, 16.);
        let rows = e.layout.list_rows();
        let scroll = v.scroll.min(v.entries.len().saturating_sub(rows));
        for (row, (index, item)) in v
            .entries
            .iter()
            .enumerate()
            .skip(scroll)
            .take(rows)
            .enumerate()
        {
            let y = 111. + row as f32 * 37.;
            let r = [12., y, left - 25., 33.];
            let active = v.index == index;
            if active {
                inset(l, r, WARM);
            } else if contains(r, self.mouse) {
                rect(l, r, BUTTON, 6.);
            }
            let label = short(&item.name, ((left - 68.) / 8.) as usize);
            text(
                l,
                24.,
                y + 7.,
                &format!("◇   {label}"),
                if active { AMBER } else { INK },
                14.,
            );
            self.hits.push((r, action(Select(index))));
        }
        if v.entries.len() > rows {
            let full = 37. * rows as f32;
            let grip = full * rows as f32 / v.entries.len() as f32;
            let offset = (full - grip) * scroll as f32 / (v.entries.len() - rows) as f32;
            rect(l, [left - 6., 111. + offset, 3., grip.max(10.)], HIGH, 1.);
        }
        rect(l, [15., h - 355., left - 31., 1.], LINE, 0.);
        text(l, 16., h - 338., "ASSET", AMBER, 11.);
        text(
            l,
            16.,
            h - 310.,
            &short(&entry.file, ((left - 30.) / 9.) as usize),
            INK,
            16.,
        );
        for (i, (name, n)) in [
            ("Triangles", model.indices.len() / 3),
            ("Joints", model.joint_count),
            ("Clips", model.clips.len()),
            ("Textures", model.images.len()),
        ]
        .into_iter()
        .enumerate()
        {
            let y = h - 270. + i as f32 * 29.;
            text(l, 16., y, name, HINT, 13.);
            text(l, left - 73., y, &n.to_string(), INK, 13.);
        }
        let bw = (left - 43.) * 0.5;
        self.button([17., h - 108., bw, 30.], "Reset   F", action(Fit));
        self.button(
            [26. + bw, h - 108., bw, 30.],
            if v.grid { "Grid   On" } else { "Grid   Off" },
            action(Grid),
        );
        text(l, left + 22., 78., &short(&entry.name, 38), INK, 20.);
        text(
            l,
            left + 23.,
            110.,
            if v.animated() {
                "Animated mesh"
            } else {
                "Static mesh"
            },
            HINT,
            13.,
        );
        let y = h - 121.;
        self.button(
            [left + 19., y, 82., 30.],
            if v.playing { "Pause" } else { "Play" },
            action(Play),
        );
        self.button([left + 113., y, 39., 30.], "‹", action(Clip(-1)));
        let name = model
            .clips
            .get(v.clip)
            .map_or("Turntable", |c| c.name.as_str());
        let clip = [left + 160., y, 180., 30.];
        inset(l, clip, BAR);
        center(l, clip, &short(name, 21), INK);
        self.button([left + 350., y, 39., 30.], "›", action(Clip(1)));
        self.button(
            [left + 403., y, 83., 30.],
            &format!("{}x", v.speed()),
            action(Speed),
        );
        self.button(
            [left + 500., y, 102., 30.],
            if v.looping {
                "Loop    On"
            } else {
                "Loop    Off"
            },
            action(Loop),
        );
        let duration = v.duration();
        center(
            l,
            [w - 145., y, 130., 30.],
            &format!("{:.2} / {:.2} s", v.time, duration),
            INK,
        );
        let (start, span) = e.layout.timeline();
        let played = span * (v.time / duration.max(0.001)).clamp(0., 1.);
        rect(l, [start, h - 64., span, 5.], SHADOW, 2.);
        if played > 0. {
            rect(l, [start, h - 64., played, 5.], AMBER, 2.);
        }
        l.draw_circle((start + played, h - 62.), 6., color(AMBER));
        self.hits
            .push(([start - 8., h - 77., span + 16., 30.], action(Seek)));
        text(l, 14., h - 24., "Viewer", AMBER, 13.);
        let tip = if v.animated() {
            "Left drag   Orbit      Right drag   Pan      Wheel   Zoom      Space   Play / pause      ← →   Step      ↑ ↓   Clip"
        } else {
            "Left drag   Orbit      Right drag   Pan      Wheel   Zoom      Space   Turntable      ← →   Step"
        };
        let label = if e.message.is_empty() {
            tip.into()
        } else {
            short(&e.message, ((width - 44.) / 7.8) as usize)
        };
        text(
            l,
            left + 22.,
            h - 24.,
            &label,
            if e.message.is_empty() { HINT } else { AMBER },
            13.,
        );
    }
}
