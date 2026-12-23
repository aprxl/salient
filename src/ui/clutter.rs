//! How much of a busy screen the interface covers. A measurement, not a test:
//! `cargo test --release -p salient --lib clutter -- --ignored --nocapture`

use super::{
    Screen,
    canvas::{Op, PANES, Pane},
    fonts,
};
use crate::{
    game::{Difficulty, PLAYER, Session},
    render::Options,
    script,
    shell::Shell,
};
use atomos::renderer::test_support::Scene;
use salient_sim::map::{Map, MapConfig};

const SIZE: [u32; 2] = [1920, 1080];
/// Side of a square of the tally, in window pixels.
const CELL: f32 = 3.;

/// The squares of the screen each pane's shapes and lettering touch.
fn cover(panes: &[Vec<Op>; PANES], scale: f32, which: &[Pane]) -> f32 {
    let [w, h] = SIZE.map(|n| (n as f32 / CELL) as usize);
    let mut hit = vec![false; w * h];
    let unit = scale / CELL;
    let mut mark = |a: [f32; 2], b: [f32; 2], inside: &dyn Fn([f32; 2]) -> bool| {
        let span = |lo: f32, hi: f32, n: usize| {
            (lo.floor().max(0.) as usize)..(hi.ceil().max(0.) as usize).min(n)
        };
        for y in span(a[1], b[1], h) {
            for x in span(a[0], b[0], w) {
                if inside([x as f32 + 0.5, y as f32 + 0.5]) {
                    hit[y * w + x] = true;
                }
            }
        }
    };
    for &pane in which {
        for op in &panes[pane as usize] {
            match op {
                // A wash over the whole screen is not a thing in the way.
                Op::Poly { points, color } if color[3] > 40 => {
                    let p: Vec<[f32; 2]> =
                        points.iter().map(|p| [p[0] * unit, p[1] * unit]).collect();
                    let low = p
                        .iter()
                        .fold([f32::MAX; 2], |m, p| [m[0].min(p[0]), m[1].min(p[1])]);
                    let high = p
                        .iter()
                        .fold([f32::MIN; 2], |m, p| [m[0].max(p[0]), m[1].max(p[1])]);
                    mark(low, high, &|q| {
                        let mut odd = false;
                        for i in 0..p.len() {
                            let (a, b) = (p[i], p[(i + 1) % p.len()]);
                            if (a[1] > q[1]) != (b[1] > q[1])
                                && q[0] < a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
                            {
                                odd = !odd;
                            }
                        }
                        odd
                    });
                }
                Op::Disc { at, radius, color } if color[3] > 40 => {
                    let (c, r) = ([at[0] * unit, at[1] * unit], radius * unit);
                    mark([c[0] - r, c[1] - r], [c[0] + r, c[1] + r], &|q| {
                        (q[0] - c[0]).hypot(q[1] - c[1]) <= r
                    });
                }
                Op::Text {
                    text,
                    at,
                    size,
                    face,
                    align,
                    ..
                } => {
                    let wide = fonts::width(text, *face, *size);
                    let left = at[0]
                        - match align {
                            super::canvas::Align::Left => 0.,
                            super::canvas::Align::Centre => wide * 0.5,
                            super::canvas::Align::Right => wide,
                        };
                    mark(
                        [left * unit, at[1] * unit],
                        [(left + wide) * unit, (at[1] + size) * unit],
                        &|_| true,
                    );
                }
                Op::Image { rect, .. } => mark(
                    [rect.x * unit, rect.y * unit],
                    [(rect.x + rect.w) * unit, (rect.y + rect.h) * unit],
                    &|_| true,
                ),
                _ => {}
            }
        }
    }
    hit.iter().filter(|&&h| h).count() as f32 / hit.len() as f32 * 100.
}

#[test]
#[ignore = "a measurement, and it needs a GPU"]
fn clutter_of_a_busy_screen() {
    let canvas = Scene::new((SIZE[0], SIZE[1])).unwrap();
    for (name, invaders, missile) in [
        ("peace", 0, false),
        ("one front", 1, false),
        ("busy", 3, true),
    ] {
        let mut shell = Shell::new(
            SIZE,
            1.,
            Options {
                samples: 4,
                scale: 1.,
            },
        );
        let map = Map::generate(&MapConfig {
            width: 1280,
            height: 800,
            seed: 1944,
            setting: super::Setup::default().setting,
            nations: 32,
        });
        let mut session = Session::with_start(map, Difficulty::Normal, 200_000.);
        script::play(&mut session, 120., true);
        if missile {
            script::incoming(&mut session).unwrap();
        }
        if invaders > 0 {
            script::invade(&mut session, invaders).unwrap();
        }
        let (device, queue) = canvas.gpu();
        let (device, queue) = (device.clone(), queue.clone());
        shell.lay_out(&device, &queue, session);
        shell.state.screen = Screen::Match;
        let at = shell.session.as_ref().unwrap().world.nation(PLAYER);
        let at = at.map(|n| n.centre);
        if let (Some(camera), Some(at)) = (shell.camera_mut(), at) {
            camera.set_zoom(0.4);
            camera.look_at(at);
        }
        // Long after it all began.
        shell.state.time = 100.;
        if let Some(s) = &mut shell.session {
            s.danger.stamp(-100.);
        }
        for _ in 0..3 {
            shell.update(&device, &queue, 0.);
            shell.interface();
        }
        let panes = shell.interface();
        let scale = shell.ui_scale();
        let panels = cover(&panes, scale, &[Pane::Base, Pane::Ink, Pane::Chart]);
        let signs = cover(&panes, scale, &[Pane::Labels, Pane::Signs]);
        let all = cover(
            &panes,
            scale,
            &[
                Pane::Labels,
                Pane::Signs,
                Pane::Base,
                Pane::Ink,
                Pane::Chart,
                Pane::PopBase,
                Pane::PopInk,
            ],
        );
        let ground = cover(&panes, scale, &[Pane::Danger, Pane::Darts]);
        println!(
            "{name:>10}: panels {panels:.1}%, signs and names {signs:.1}%, together {all:.1}%, \
             markings on the ground {ground:.1}%"
        );
    }
}
